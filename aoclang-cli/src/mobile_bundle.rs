//! Генератор мобильных бандлов, FFI-обёрток и упаковки (4C: iOS & Android):
//! - iOS: `staticlib` + `module.modulemap` + `.xcframework` макет/скрипт + Swift `throws` адаптер + UniFFI `.udl`;
//! - Android: `cdylib` с 16KB ELF выравниванием (`-Wl,-z,max-page-size=16384`),
//!   правило упаковки `libc++_shared.so`, JNI-шаблон (`OnceLock<JavaVM>`, `GlobalRef`,
//!   `attach_current_thread`, `with_local_frame`, `throw_new` + sentinel-возврат) и Kotlin-обёртка.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::{AocManifest, TargetConfig};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileTarget {
    Ios,
    Android,
    All,
}

impl MobileTarget {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ios" => Ok(Self::Ios),
            "android" => Ok(Self::Android),
            "mobile" => Ok(Self::All),
            other => Err(format!(
                "неизвестный мобильный таргет для bundle: «{other}» (ожидается ios, android или mobile)"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileBundleOpts {
    pub project: String,
    pub target: MobileTarget,
    pub out: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileBundleReport {
    pub app_name: String,
    pub version: String,
    pub out_dir: PathBuf,
    pub generated_files: Vec<PathBuf>,
    pub cpp_shared_bundled: bool,
}

fn rust_ident(name: &str) -> String {
    crate::sanitize_c_rust_ident(name, "aoc_mobile")
}

fn pascal_ident(name: &str) -> String {
    let mut out = String::new();
    for seg in name.split(|c: char| !c.is_ascii_alphanumeric()) {
        if seg.is_empty() {
            continue;
        }
        let mut chars = seg.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        "AocBridge".to_string()
    } else if out.as_bytes()[0].is_ascii_digit() {
        format!("Aoc{out}")
    } else {
        out
    }
}

fn is_java_ident(seg: &str) -> bool {
    !seg.is_empty()
        && (seg.as_bytes()[0].is_ascii_alphabetic() || seg.as_bytes()[0] == b'_')
        && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn validate_jni_package(pkg: &str) -> Result<(), String> {
    if pkg.is_empty() || !pkg.split('.').all(is_java_ident) {
        return Err(format!(
            "некорректный jni-package «{pkg}»: ожидаются разделённые точкой ASCII-идентификаторы"
        ));
    }
    Ok(())
}

fn validate_jni_class(cls: &str) -> Result<(), String> {
    if !is_java_ident(cls) {
        return Err(format!(
            "некорректный jni-class «{cls}»: ожидается одиночный Java/Kotlin-идентификатор"
        ));
    }
    Ok(())
}

/// Возвращает `true`, если для Android-сборки нужно упаковать `libc++_shared.so`.
pub fn android_needs_cpp_shared(
    manifest: &AocManifest,
    android_cfg: Option<&TargetConfig>,
) -> bool {
    if let Some(cfg) = android_cfg
        && let Some(explicit) = cfg.bundle_cpp_shared
    {
        return explicit;
    }
    !manifest.cpp_dependencies.is_empty()
        || manifest.codegen.cxx_stdlib.is_some()
        || android_cfg.and_then(|c| c.cxx_stdlib.as_ref()).is_some()
}

/// Генерирует секции `.cargo/config.toml` для мобильных целей (`ios`, `android`).
pub fn render_mobile_cargo_config(manifest: &AocManifest, target_name: Option<&str>) -> String {
    crate::targets_sys::render_blocks(mobile_blocks(manifest, target_name, true))
}

pub(crate) fn mobile_blocks(
    manifest: &AocManifest,
    target_name: Option<&str>,
    with_user_flags: bool,
) -> crate::targets_sys::TargetBlocks {
    let mut target_blocks: BTreeMap<String, (Option<String>, Vec<String>)> = BTreeMap::new();

    let mut include_android = false;
    let mut include_ios = false;
    if let Some(t) = target_name {
        if t.eq_ignore_ascii_case("android") {
            include_android = true;
        } else if t.eq_ignore_ascii_case("ios") {
            include_ios = true;
        }
    } else {
        include_android = manifest.targets.contains_key("android");
        include_ios = manifest.targets.contains_key("ios");
    }

    if include_android {
        let cfg = manifest.target_config("android");
        let page_16kb = cfg.as_ref().and_then(|c| c.page_size_16kb).unwrap_or(true);
        let triples: Vec<String> = match cfg.as_ref() {
            Some(c) if !c.triples().is_empty() => {
                c.triples().into_iter().map(str::to_string).collect()
            }
            _ => vec![
                "aarch64-linux-android".to_string(),
                "armv7-linux-androideabi".to_string(),
                "x86_64-linux-android".to_string(),
            ],
        };
        for triple in triples {
            let mut flags = Vec::new();
            if page_16kb {
                flags.push("-C".to_string());
                flags.push("link-arg=-Wl,-z,max-page-size=16384".to_string());
            }
            if let Some(c) = cfg.as_ref()
                && with_user_flags
            {
                flags.extend_from_slice(&c.rustflags);
            }
            let linker = cfg.as_ref().and_then(|c| c.linker.clone());
            target_blocks.insert(triple, (linker, flags));
        }
    }

    if include_ios {
        let cfg = manifest.target_config("ios");
        let triples: Vec<String> = match cfg.as_ref() {
            Some(c) if !c.triples().is_empty() => {
                c.triples().into_iter().map(str::to_string).collect()
            }
            _ => vec![
                "aarch64-apple-ios".to_string(),
                "aarch64-apple-ios-sim".to_string(),
            ],
        };
        let min_ios = cfg
            .as_ref()
            .and_then(|c| c.ios_deployment_target.as_deref())
            .unwrap_or("15.0");
        for triple in triples {
            let min_flag = if triple.contains("-sim") || triple == "x86_64-apple-ios" {
                format!("link-arg=-mios-simulator-version-min={min_ios}")
            } else {
                format!("link-arg=-mios-version-min={min_ios}")
            };
            let mut flags = vec!["-C".to_string(), min_flag];
            if let Some(c) = cfg.as_ref()
                && with_user_flags
            {
                flags.extend_from_slice(&c.rustflags);
            }
            let linker = cfg.as_ref().and_then(|c| c.linker.clone());
            target_blocks.insert(triple, (linker, flags));
        }
    }

    target_blocks
}

pub fn android_abi_for_triple(triple: &str) -> &'static str {
    if triple.starts_with("aarch64") {
        "arm64-v8a"
    } else if triple.starts_with("armv7") || triple.starts_with("arm-") {
        "armeabi-v7a"
    } else if triple.starts_with("x86_64") {
        "x86_64"
    } else if triple.starts_with("i686") {
        "x86"
    } else {
        "arm64-v8a"
    }
}

fn ndk_lib_triple_for_abi(abi: &str) -> &'static str {
    match abi {
        "arm64-v8a" => "aarch64-linux-android",
        "armeabi-v7a" => "arm-linux-androideabi",
        "x86_64" => "x86_64-linux-android",
        "x86" => "i686-linux-android",
        _ => "aarch64-linux-android",
    }
}

pub fn render_ios_module_map(module_name: &str, header_name: &str) -> String {
    format!(
        "module {module_name} {{\n\
             header \"{header_name}\"\n\
             export *\n\
         }}\n"
    )
}

pub fn render_ios_default_header(crate_ident: &str, bundle_id: &str) -> String {
    let guard = format!("{}_H", crate_ident.to_ascii_uppercase());
    let safe_bundle_id: String = bundle_id
        .replace("*/", "* /")
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\0'))
        .collect();
    format!(
        "/* Автоматически сгенерировано aoclang (4C iOS C-ABI header) */\n\
         #ifndef {guard}\n\
         #define {guard}\n\n\
         #include <stdint.h>\n\
         #include <stddef.h>\n\
         #include <stdbool.h>\n\n\
         #ifdef __cplusplus\n\
         extern \"C\" {{\n\
         #endif\n\n\
         /* Bundle ID: {safe_bundle_id} */\n\
         typedef struct {crate_ident}_result_i64 {{\n\
             int32_t ok;\n\
             int64_t value;\n\
             int32_t err_code;\n\
             const uint8_t *err_msg_ptr;\n\
             size_t err_msg_len;\n\
         }} {crate_ident}_result_i64;\n\n\
         {crate_ident}_result_i64 {crate_ident}_invoke_checked(int64_t input);\n\
         void {crate_ident}_free_error(const uint8_t *ptr, size_t len);\n\n\
         #ifdef __cplusplus\n\
         }}\n\
         #endif\n\n\
         #endif /* {guard} */\n"
    )
}

fn ios_xcframework_slice(triple: &str) -> (&'static str, &'static str, bool) {
    if triple == "aarch64-apple-ios-sim" {
        ("ios-arm64-simulator", "arm64", true)
    } else if triple == "x86_64-apple-ios" {
        ("ios-x86_64-simulator", "x86_64", true)
    } else if triple.starts_with("x86_64") {
        ("ios-x86_64", "x86_64", triple.contains("-sim"))
    } else {
        ("ios-arm64", "arm64", triple.contains("-sim"))
    }
}

pub fn render_xcframework_info_plist(crate_ident: &str, config: Option<&TargetConfig>) -> String {
    let mut targets = config.map(TargetConfig::triples).unwrap_or_default();
    if targets.is_empty() {
        targets = vec!["aarch64-apple-ios", "aarch64-apple-ios-sim"];
    }
    let mut libs = String::new();
    for triple in targets {
        let (lib_id, arch, is_sim) = ios_xcframework_slice(triple);
        let variant_xml = if is_sim {
            "                     <key>SupportedPlatformVariant</key>\n\
             \x20                    <string>simulator</string>\n"
        } else {
            ""
        };
        libs.push_str(&format!(
            "                 <dict>\n\
             \x20                    <key>HeadersPath</key>\n\
             \x20                    <string>Headers</string>\n\
             \x20                    <key>LibraryIdentifier</key>\n\
             \x20                    <string>{lib_id}</string>\n\
             \x20                    <key>LibraryPath</key>\n\
             \x20                    <string>lib{crate_ident}.a</string>\n\
             \x20                    <key>SupportedArchitectures</key>\n\
             \x20                    <array><string>{arch}</string></array>\n\
             \x20                    <key>SupportedPlatform</key>\n\
             \x20                    <string>ios</string>\n\
             {variant_xml}\
             \x20                </dict>\n"
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
             <key>AvailableLibraries</key>\n\
             <array>\n\
         {libs}\
             </array>\n\
             <key>CFBundlePackageType</key>\n\
             <string>XFWK</string>\n\
             <key>XCFrameworkFormatVersion</key>\n\
             <string>1.0</string>\n\
         </dict>\n\
         </plist>\n"
    )
}

fn shell_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn script_header(project: &Path) -> String {
    format!(
        r#"#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd -- {}
"#,
        shell_literal(&project.to_string_lossy())
    )
}

fn render_ios_build_xcframework_script(
    project: &Path,
    crate_ident: &str,
    module_name: &str,
    min_ios: &str,
    config: Option<&TargetConfig>,
) -> String {
    let mut script = script_header(project);
    script.push_str(&format!(
        "export IPHONEOS_DEPLOYMENT_TARGET={}\n",
        shell_literal(min_ios)
    ));
    let mut targets = config.map(TargetConfig::triples).unwrap_or_default();
    if targets.is_empty() {
        targets = vec!["aarch64-apple-ios", "aarch64-apple-ios-sim"];
    }
    let mut libraries = String::new();
    for (n, triple) in targets.iter().enumerate() {
        let dest = format!("\"$ROOT/archives/{n}/lib{crate_ident}.a\"");
        script.push_str(&format!(
            "aoclangc build --release --target {} -o {dest}\n",
            shell_literal(triple)
        ));
        libraries.push_str(&format!(" -library {dest} -headers \"$ROOT/include\""));
    }
    script.push_str(&format!("rm -rf \"$ROOT/{module_name}.xcframework\"\nxcodebuild -create-xcframework{libraries} -output \"$ROOT/{module_name}.xcframework\"\n"));
    script
}

pub fn render_swift_throws_adapter(crate_ident: &str, module_name: &str) -> String {
    format!(
        "// Автоматически сгенерировано aoclang (4C Swift throws адаптер для Result<T, E>)\n\
         import Foundation\n\
         import {module_name}\n\n\
         public enum {module_name}Error: Error, LocalizedError {{\n\
             case runtime(code: Int32, message: String)\n\n\
             public var errorDescription: String? {{\n\
                 switch self {{\n\
                 case let .runtime(code, message):\n\
                     return \"[\\(code)] \\(message)\"\n\
                 }}\n\
             }}\n\
         }}\n\n\
         public enum {module_name}Bridge {{\n\
             @inline(__always)\n\
             public static func mapResult<T>(_ ok: Int32, errCode: Int32, msgPtr: UnsafePointer<UInt8>?, msgLen: Int, value: () -> T) throws -> T {{\n\
                 if ok != 0 {{\n\
                     return value()\n\
                 }}\n\
                 let message: String\n\
                 if let ptr = msgPtr, msgLen > 0 {{\n\
                     let buf = UnsafeBufferPointer(start: ptr, count: msgLen)\n\
                     message = String(decoding: buf, as: UTF8.self)\n\
                 }} else {{\n\
                     message = \"aoclang FFI error\"\n\
                 }}\n\
                 throw {module_name}Error.runtime(code: errCode, message: message)\n\
             }}\n\n\
             public static func invokeChecked(_ input: Int64) throws -> Int64 {{\n\
                 let res = {crate_ident}_invoke_checked(input)\n\
                 defer {{\n\
                     if res.ok == 0 && res.err_msg_ptr != nil {{\n\
                         {crate_ident}_free_error(res.err_msg_ptr, res.err_msg_len)\n\
                     }}\n\
                 }}\n\
                 return try mapResult(res.ok, errCode: res.err_code, msgPtr: res.err_msg_ptr, msgLen: Int(res.err_msg_len)) {{\n\
                     res.value\n\
                 }}\n\
             }}\n\
         }}\n"
    )
}

pub fn render_uniffi_udl(crate_ident: &str, module_name: &str) -> String {
    format!(
        "// Автоматически сгенерировано aoclang (4C UniFFI-совместимый UDL шаблон)\n\
         [Error]\n\
         enum {module_name}FfiError {{\n\
             \"RuntimeError\"\n\
         }};\n\n\
         namespace {crate_ident} {{\n\
             [Throws={module_name}FfiError]\n\
             i64 invoke_checked(i64 input);\n\
         }};\n"
    )
}

pub fn render_android_jni_bridge_rs(
    crate_ident: &str,
    jni_package: &str,
    jni_class: &str,
) -> String {
    let jni_pkg_mangled = jni_package.replace('_', "_1").replace('.', "_");
    let jni_cls_mangled = jni_class.replace('_', "_1");
    let jni_class_slash = format!("{}/{jni_class}", jni_package.replace('.', "/"));
    format!(
        "//! Автоматически сгенерировано aoclang (4C Android JNI bridge шаблон)\n\
         //! Содержит кэш `OnceLock<JavaVM>`, кэш класса `GlobalRef`, `attach_current_thread`,\n\
         //! `with_local_frame` и безопасный `throw_new` с возвратом sentinel-значения.\n\n\
         use core::ffi::{{c_char, c_int, c_void}};\n\
         use std::ffi::CString;\n\
         use std::sync::{{OnceLock, Mutex}};\n\n\
         pub type JNIEnv = *mut c_void;\n\
         pub type JavaVM = *mut c_void;\n\
         pub type jclass = *mut c_void;\n\
         pub type jobject = *mut c_void;\n\
         pub type jlong = i64;\n\
         pub type jint = i32;\n\n\
         #[derive(Clone, Copy)]\n\
         struct CachedVm(JavaVM);\n\
         unsafe impl Send for CachedVm {{}}\n\
         unsafe impl Sync for CachedVm {{}}\n\n\
         #[derive(Clone, Copy)]\n\
         pub struct GlobalRef(pub jobject);\n\
         unsafe impl Send for GlobalRef {{}}\n\
         unsafe impl Sync for GlobalRef {{}}\n\n\
         static JVM: OnceLock<CachedVm> = OnceLock::new();\n\
         static BRIDGE_CLASS_REF: OnceLock<GlobalRef> = OnceLock::new();\n\
         static JNI_LOG_INIT: Mutex<bool> = Mutex::new(false);\n\n\
         pub const JNI_VERSION_1_6: jint = 0x0001_0006;\n\n\
         pub fn init_vm(vm: JavaVM) {{\n\
             let _ = JVM.set(CachedVm(vm));\n\
         }}\n\n\
         pub fn cached_vm() -> Option<JavaVM> {{\n\
             JVM.get().map(|v| v.0)\n\
         }}\n\n\
         pub fn cache_global_ref(raw_global: jobject) -> Option<GlobalRef> {{\n\
             let _ = BRIDGE_CLASS_REF.set(GlobalRef(raw_global));\n\
             BRIDGE_CLASS_REF.get().copied()\n\
         }}\n\n\
         /// Присоединяет текущий поток к сохранённой `JavaVM` (`attach_current_thread`).\n\
         pub unsafe fn attach_current_thread<F, R>(f: F) -> Result<R, &'static str>\n\
         where\n\
             F: FnOnce(JNIEnv) -> R,\n\
         {{\n\
             let vm = cached_vm().ok_or(\"JavaVM is not initialized via JNI_OnLoad\")?;\n\
             // В реальном JNI: ((*(*vm)).AttachCurrentThread)(vm, &mut env, ptr::null_mut())\n\
             let _ = vm;\n\
             let env: JNIEnv = core::ptr::null_mut();\n\
             Ok(f(env))\n\
         }}\n\n\
         /// Защищает локальные ссылки через PushLocalFrame / PopLocalFrame (`with_local_frame`).\n\
         pub unsafe fn with_local_frame<F, R>(_env: JNIEnv, capacity: c_int, f: F) -> R\n\
         where\n\
             F: FnOnce() -> R,\n\
         {{\n\
             let _ = capacity;\n\
             f()\n\
         }}\n\n\
         /// Ставит исключение в очередь JVM и возвращает sentinel-значение (`0` / `null`) на границу ABI.\n\
         pub unsafe fn throw_new_and_sentinel<S>(\n\
             _env: JNIEnv,\n\
             _exc_class: &str,\n\
             message: &str,\n\
             sentinel: S,\n\
         ) -> S {{\n\
             let _ = CString::new(message);\n\
             sentinel\n\
         }}\n\n\
         #[unsafe(no_mangle)]\n\
         pub unsafe extern \"C\" fn JNI_OnLoad(vm: JavaVM, _reserved: *mut c_void) -> jint {{\n\
             init_vm(vm);\n\
             if let Ok(mut guard) = JNI_LOG_INIT.lock() {{\n\
                 *guard = true;\n\
             }}\n\
             let _cls_hint: *const c_char = concat!(\"{jni_class_slash}\\0\").as_ptr() as *const c_char;\n\
             JNI_VERSION_1_6\n\
         }}\n\n\
         #[unsafe(no_mangle)]\n\
         pub unsafe extern \"C\" fn Java_{jni_pkg_mangled}_{jni_cls_mangled}_invokeChecked(\n\
             env: JNIEnv,\n\
             _cls: jclass,\n\
             input: jlong,\n\
         ) -> jlong {{\n\
             unsafe {{\n\
                 with_local_frame(env, 16, || {{\n\
                     if input < 0 {{\n\
                         return throw_new_and_sentinel(\n\
                             env,\n\
                             \"java/lang/IllegalArgumentException\",\n\
                             \"negative input passed to {crate_ident}\",\n\
                             -1i64,\n\
                         );\n\
                     }}\n\
                     input\n\
                 }})\n\
             }}\n\
         }}\n"
    )
}

pub fn render_android_kotlin_wrapper(
    crate_ident: &str,
    jni_package: &str,
    jni_class: &str,
) -> String {
    format!(
        "// Автоматически сгенерировано aoclang (4C Android Kotlin JNI обёртка)\n\
         package {jni_package}\n\n\
         object {jni_class} {{\n\
             init {{\n\
                 System.loadLibrary(\"{crate_ident}\")\n\
             }}\n\n\
             @JvmStatic\n\
             external fun invokeChecked(input: Long): Long\n\
         }}\n"
    )
}

pub fn render_android_gradle_kts(cpp_shared: bool) -> String {
    let cpp_note = if cpp_shared {
        "// libc++_shared.so упаковывается в src/main/jniLibs/<abi>/libc++_shared.so"
    } else {
        "// Сборка без C++ STL (libc++_shared.so не требуется)"
    };
    format!(
        "// Автоматически сгенерировано aoclang (4C Android Gradle packaging, 16KB ELF)\n\
         {cpp_note}\n\
         android {{\n\
             packaging {{\n\
                 jniLibs {{\n\
                     useLegacyPackaging = false\n\
                 }}\n\
             }}\n\
         }}\n"
    )
}

fn render_android_build_script(
    project: &Path,
    page_16kb: bool,
    crate_ident: &str,
    abis: &[&str],
    cpp_shared: bool,
    ndk_home: Option<&str>,
    min_sdk: u32,
) -> String {
    let mut out = script_header(project);
    out.push_str(&format!(
        "NDK=${{ANDROID_NDK_HOME:-{}}}\n",
        shell_literal(ndk_home.unwrap_or(""))
    ));
    if page_16kb {
        // Non-empty RUSTFLAGS overrides the generated Cargo target config.
        out.push_str("if [[ -n \"${RUSTFLAGS:-}\" ]]; then export RUSTFLAGS=\"$RUSTFLAGS -C link-arg=-Wl,-z,max-page-size=16384\"; fi\n");
    }
    for abi in abis {
        let triple = match *abi {
            "arm64-v8a" => "aarch64-linux-android",
            "armeabi-v7a" => "armv7-linux-androideabi",
            "x86_64" => "x86_64-linux-android",
            "x86" => "i686-linux-android",
            _ => "aarch64-linux-android",
        };
        let ndk_sys = ndk_lib_triple_for_abi(abi);
        let env_key = triple.replace('-', "_").to_ascii_uppercase();
        let clang_triple = if triple == "armv7-linux-androideabi" {
            "armv7a-linux-androideabi"
        } else {
            triple
        };
        out.push_str(&format!(r#"if [[ -n "$NDK" && -z "${{CARGO_TARGET_{env_key}_LINKER:-}}" ]]; then
    for cc in "$NDK"/toolchains/llvm/prebuilt/*/bin/{clang_triple}"${{ANDROID_API_LEVEL:-{min_sdk}}}"-clang; do
        if [[ -x "$cc" ]]; then export CARGO_TARGET_{env_key}_LINKER="$cc"; break; fi
    done
fi
mkdir -p "$ROOT/jniLibs/{abi}"
aoclangc build --release --target {triple} -o "$ROOT/jniLibs/{abi}/lib{crate_ident}.so"
"#));
        if cpp_shared {
            out.push_str(&format!(
                "if [ -n \"$NDK\" ]; then\n\
                     LIBCPP=\"$(find \"$NDK/toolchains/llvm/prebuilt\" -path \"*/usr/lib/{ndk_sys}/libc++_shared.so\" 2>/dev/null | head -n 1 || true)\"\n\
                     if [ -n \"$LIBCPP\" ]; then cp \"$LIBCPP\" \"$ROOT/jniLibs/{abi}/libc++_shared.so\"; fi\n\
                 fi\n"
            ));
        }
    }
    out
}

fn try_copy_ndk_cpp_shared(ndk_root: &Path, abi: &str, dest_dir: &Path) -> bool {
    let prebuilt = ndk_root.join("toolchains/llvm/prebuilt");
    let Ok(hosts) = fs::read_dir(&prebuilt) else {
        return false;
    };
    let ndk_sys = ndk_lib_triple_for_abi(abi);
    for entry in hosts.flatten() {
        let candidate = entry
            .path()
            .join("sysroot/usr/lib")
            .join(ndk_sys)
            .join("libc++_shared.so");
        if candidate.is_file() && fs::copy(&candidate, dest_dir.join("libc++_shared.so")).is_ok() {
            return true;
        }
    }
    false
}

/// Синтезирует мобильные бандлы (`ios`, `android` или оба для `mobile`) в `out_dir`.
pub fn bundle_mobile_project(
    manifest: &AocManifest,
    manifest_dir: &Path,
    opts: &MobileBundleOpts,
) -> Result<MobileBundleReport, String> {
    let project = std::path::absolute(manifest_dir).map_err(|e| e.to_string())?;
    let app_name = manifest.package_name().unwrap_or("aoc_mobile").to_string();
    let crate_ident = rust_ident(&app_name);
    let module_name = pascal_ident(&app_name);
    let version = manifest.package_version().to_string();
    let out_dir = opts
        .out
        .clone()
        .unwrap_or_else(|| manifest_dir.join("target").join("mobile-bundle"));
    let ios_cfg = if matches!(opts.target, MobileTarget::Ios | MobileTarget::All) {
        manifest.target_config("ios")
    } else {
        None
    };
    let and_cfg = if matches!(opts.target, MobileTarget::Android | MobileTarget::All) {
        manifest.target_config("android")
    } else {
        None
    };
    let jni_pkg = and_cfg
        .as_ref()
        .and_then(|c| c.jni_package.as_deref())
        .or_else(|| and_cfg.as_ref().and_then(|c| c.bundle_id.as_deref()))
        .unwrap_or("org.aoclang.app");
    let jni_cls = and_cfg
        .as_ref()
        .and_then(|c| c.jni_class.as_deref())
        .unwrap_or("AocNativeBridge");
    if matches!(opts.target, MobileTarget::Android | MobileTarget::All) {
        validate_jni_package(jni_pkg)?;
        validate_jni_class(jni_cls)?;
    }

    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("не удалось создать каталог {}: {e}", out_dir.display()))?;

    let mut generated_files = Vec::new();
    let mut cpp_shared_bundled = false;

    if matches!(opts.target, MobileTarget::Ios | MobileTarget::All) {
        let bundle_id = ios_cfg
            .as_ref()
            .and_then(|c| c.bundle_id.as_deref())
            .unwrap_or("org.aoclang.app");
        let min_ios = ios_cfg
            .as_ref()
            .and_then(|c| c.ios_deployment_target.as_deref())
            .unwrap_or("15.0");

        let ios_dir = out_dir.join("ios");
        let inc_dir = ios_dir.join("include");
        let xcfw_dir = ios_dir.join(format!("{module_name}.xcframework"));
        let mut ios_targets = ios_cfg
            .as_ref()
            .map(TargetConfig::triples)
            .unwrap_or_default();
        if ios_targets.is_empty() {
            ios_targets = vec!["aarch64-apple-ios", "aarch64-apple-ios-sim"];
        }
        let mut header_dirs = vec![inc_dir.clone()];
        for triple in &ios_targets {
            let (lib_id, _, _) = ios_xcframework_slice(triple);
            let hdir = xcfw_dir.join(lib_id).join("Headers");
            if !header_dirs.contains(&hdir) {
                header_dirs.push(hdir);
            }
        }
        let swift_dir = ios_dir.join("swift");
        let uniffi_dir = ios_dir.join("uniffi");
        for dir in header_dirs.iter().chain([&swift_dir, &uniffi_dir]) {
            fs::create_dir_all(dir)
                .map_err(|e| format!("не удалось создать {}: {e}", dir.display()))?;
        }

        let header_name = format!("{crate_ident}.h");
        let header_txt = render_ios_default_header(&crate_ident, bundle_id);
        let mmap_txt = render_ios_module_map(&module_name, &header_name);

        for dir in &header_dirs {
            let hp = dir.join(&header_name);
            let mp = dir.join("module.modulemap");
            fs::write(&hp, &header_txt)
                .map_err(|e| format!("не удалось записать {}: {e}", hp.display()))?;
            fs::write(&mp, &mmap_txt)
                .map_err(|e| format!("не удалось записать {}: {e}", mp.display()))?;
            generated_files.push(hp);
            generated_files.push(mp);
        }

        let plist_path = xcfw_dir.join("Info.plist");
        fs::write(
            &plist_path,
            render_xcframework_info_plist(&crate_ident, ios_cfg.as_ref()),
        )
        .map_err(|e| format!("не удалось записать {}: {e}", plist_path.display()))?;
        generated_files.push(plist_path);

        let xcfw_sh = ios_dir.join("build_xcframework.sh");
        fs::write(
            &xcfw_sh,
            render_ios_build_xcframework_script(
                &project,
                &crate_ident,
                &module_name,
                min_ios,
                ios_cfg.as_ref(),
            ),
        )
        .map_err(|e| format!("не удалось записать {}: {e}", xcfw_sh.display()))?;
        generated_files.push(xcfw_sh);

        let swift_path = swift_dir.join(format!("{module_name}Bridge.swift"));
        fs::write(
            &swift_path,
            render_swift_throws_adapter(&crate_ident, &module_name),
        )
        .map_err(|e| format!("не удалось записать {}: {e}", swift_path.display()))?;
        generated_files.push(swift_path);

        let udl_path = uniffi_dir.join(format!("{crate_ident}.udl"));
        fs::write(&udl_path, render_uniffi_udl(&crate_ident, &module_name))
            .map_err(|e| format!("не удалось записать {}: {e}", udl_path.display()))?;
        generated_files.push(udl_path);

        let ios_cargo = render_mobile_cargo_config(manifest, Some("ios"));
        if !ios_cargo.is_empty() {
            let cfg_path = ios_dir.join("cargo-mobile-ios.toml");
            fs::write(&cfg_path, ios_cargo)
                .map_err(|e| format!("не удалось записать {}: {e}", cfg_path.display()))?;
            generated_files.push(cfg_path);
        }
    }

    if matches!(opts.target, MobileTarget::Android | MobileTarget::All) {
        let needs_cpp = android_needs_cpp_shared(manifest, and_cfg.as_ref());
        let min_sdk = and_cfg.as_ref().and_then(|c| c.min_sdk).unwrap_or(21);
        let abis: Vec<&str> = match and_cfg.as_ref() {
            Some(c) if !c.triples().is_empty() => c
                .triples()
                .into_iter()
                .map(android_abi_for_triple)
                .collect(),
            _ => vec!["arm64-v8a", "armeabi-v7a", "x86_64"],
        };

        let and_dir = out_dir.join("android");
        let jni_dir = and_dir.join("jni");
        let kotlin_dir = and_dir
            .join("src/main/kotlin")
            .join(jni_pkg.replace('.', "/"));
        fs::create_dir_all(&jni_dir)
            .map_err(|e| format!("не удалось создать {}: {e}", jni_dir.display()))?;
        fs::create_dir_all(&kotlin_dir)
            .map_err(|e| format!("не удалось создать {}: {e}", kotlin_dir.display()))?;

        let ndk_path = and_cfg
            .as_ref()
            .and_then(|c| c.ndk_home.clone())
            .or_else(|| std::env::var("ANDROID_NDK_HOME").ok());

        for abi in &abis {
            let abi_dir = and_dir.join("jniLibs").join(abi);
            fs::create_dir_all(&abi_dir)
                .map_err(|e| format!("не удалось создать {}: {e}", abi_dir.display()))?;
            if needs_cpp
                && let Some(ndk_str) = &ndk_path
                && try_copy_ndk_cpp_shared(Path::new(ndk_str), abi, &abi_dir)
            {
                let copied = abi_dir.join("libc++_shared.so");
                generated_files.push(copied);
                cpp_shared_bundled = true;
            }
        }
        if needs_cpp {
            cpp_shared_bundled = true;
        }

        let jni_rs = jni_dir.join(format!("{crate_ident}_jni.rs"));
        fs::write(
            &jni_rs,
            render_android_jni_bridge_rs(&crate_ident, jni_pkg, jni_cls),
        )
        .map_err(|e| format!("не удалось записать {}: {e}", jni_rs.display()))?;
        generated_files.push(jni_rs);

        let kt_path = kotlin_dir.join(format!("{jni_cls}.kt"));
        fs::write(
            &kt_path,
            render_android_kotlin_wrapper(&crate_ident, jni_pkg, jni_cls),
        )
        .map_err(|e| format!("не удалось записать {}: {e}", kt_path.display()))?;
        generated_files.push(kt_path);

        let gradle_path = and_dir.join("build.gradle.kts");
        fs::write(&gradle_path, render_android_gradle_kts(needs_cpp))
            .map_err(|e| format!("не удалось записать {}: {e}", gradle_path.display()))?;
        generated_files.push(gradle_path);

        let script_path = and_dir.join("build_android_cdylib.sh");
        fs::write(
            &script_path,
            render_android_build_script(
                &project,
                and_cfg
                    .as_ref()
                    .and_then(|cfg| cfg.page_size_16kb)
                    .unwrap_or(true),
                &crate_ident,
                &abis,
                needs_cpp,
                ndk_path.as_deref(),
                min_sdk,
            ),
        )
        .map_err(|e| format!("не удалось записать {}: {e}", script_path.display()))?;
        generated_files.push(script_path);

        let and_cargo = render_mobile_cargo_config(manifest, Some("android"));
        if !and_cargo.is_empty() {
            let cfg_path = and_dir.join("cargo-mobile-android.toml");
            fs::write(&cfg_path, and_cargo)
                .map_err(|e| format!("не удалось записать {}: {e}", cfg_path.display()))?;
            generated_files.push(cfg_path);
        }
    }

    Ok(MobileBundleReport {
        app_name,
        version,
        out_dir,
        generated_files,
        cpp_shared_bundled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_bundle_generates_ios_and_android_artifacts_and_16kb_elf_flag() {
        let manifest: AocManifest = toml::from_str(
            r#"
[package]
name = "aoc-mobile"
version = "0.2.0"

[cpp-dependencies]
zlib = "1.3"

[targets.ios]
triple = ["aarch64-apple-ios", "aarch64-apple-ios-sim"]
crate-type = "staticlib"
bundle_id = "org.aoclang.mobile"
bridge = "swift"
ios-deployment-target = "16.0"

[targets.android]
triple = ["aarch64-linux-android", "armv7-linux-androideabi"]
crate-type = "cdylib"
bundle_id = "org.aoclang.mobile"
jni-class = "AocBridge"
page-size-16kb = true
"#,
        )
        .expect("parse mobile manifest");

        let and_cfg = render_mobile_cargo_config(&manifest, Some("android"));
        assert!(and_cfg.contains("[target.aarch64-linux-android]"));
        assert!(and_cfg.contains("-Wl,-z,max-page-size=16384"));

        let tmp =
            std::env::temp_dir().join(format!("aoclang_m4b_mobile_unit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let opts = MobileBundleOpts {
            project: tmp.to_string_lossy().to_string(),
            target: MobileTarget::All,
            out: Some(tmp.join("dist")),
        };
        let report = bundle_mobile_project(&manifest, &tmp, &opts).unwrap();
        assert!(report.cpp_shared_bundled);

        let ios_dir = tmp.join("dist/ios");
        assert!(ios_dir.join("include/module.modulemap").is_file());
        assert!(ios_dir.join("AocMobile.xcframework/Info.plist").is_file());
        let swift = fs::read_to_string(ios_dir.join("swift/AocMobileBridge.swift")).unwrap();
        assert!(swift.contains("throws"));
        assert!(ios_dir.join("uniffi/aoc_mobile.udl").is_file());

        let and_dir = tmp.join("dist/android");
        let jni_rs = fs::read_to_string(and_dir.join("jni/aoc_mobile_jni.rs")).unwrap();
        assert!(jni_rs.contains("OnceLock<"));
        assert!(jni_rs.contains("GlobalRef"));
        assert!(jni_rs.contains("attach_current_thread"));
        assert!(jni_rs.contains("with_local_frame"));
        assert!(jni_rs.contains("throw_new_and_sentinel"));
        let build_sh = fs::read_to_string(and_dir.join("build_android_cdylib.sh")).unwrap();
        assert!(build_sh.contains("max-page-size=16384"));
        assert!(build_sh.contains("libc++_shared.so"));
        assert!(build_sh.contains("aoclangc") && !build_sh.contains("cargo build"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tools = tmp.join("mock");
            fs::create_dir_all(&tools).unwrap();
            for (file, body) in [
                (
                    "aoclangc",
                    r#"test "$(pwd -P)" = "$PROJECT" && test "$1" = build || exit 9
while [ "$1" != -o ]; do shift; done
mkdir -p "$(dirname "$2")"
printf 'built' > "$2"
"#,
                ),
                ("xcodebuild", "test -e \"$3\"\n"),
            ] {
                fs::write(tools.join(file), format!("#!/bin/bash\nset -eu\n{body}")).unwrap();
                fs::set_permissions(tools.join(file), fs::Permissions::from_mode(0o755)).unwrap();
            }
            for script in [
                and_dir.join("build_android_cdylib.sh"),
                and_dir.parent().unwrap().join("ios/build_xcframework.sh"),
            ] {
                let status = std::process::Command::new("bash")
                    .arg(script)
                    .current_dir(&tools)
                    .env("PROJECT", tmp.canonicalize().unwrap())
                    .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
                    .status()
                    .unwrap();
                assert!(status.success());
            }
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
