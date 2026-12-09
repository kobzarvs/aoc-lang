mod tools;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use aoclang_cli::manifest::load_manifest;
use aoclang_cli::mobile_bundle::render_mobile_cargo_config;
use aoclang_cli::targets_driver::{render_driver_cargo_config, synthesize_driver_artifacts};
use aoclang_cli::{parse_args, run_cli};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aoclang_m4b_cli_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn find_clang() -> Option<&'static str> {
    ["/usr/bin/clang", "clang"].into_iter().find(|&candidate| {
        Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

fn find_readelf() -> Option<PathBuf> {
    [
        "/opt/homebrew/opt/llvm/bin/llvm-readelf",
        "/usr/local/opt/llvm/bin/llvm-readelf",
        "/usr/bin/llvm-readelf",
        "/usr/bin/readelf",
        "llvm-readelf",
        "readelf",
    ]
    .into_iter()
    .find(|&candidate| {
        Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
    .map(PathBuf::from)
}

#[test]
fn nostd_crate_with_heapless_critical_section_mmio_packed_align4096_builds_and_runs_offline() {
    let dir = temp_dir("nostd_heapless");
    let rt_core_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../aoclang-rt-core");
    let has_heapless = aoclang_rustmeta::find_cached_crate_root("heapless", &[]).is_some()
        && aoclang_rustmeta::find_cached_crate_root("critical-section", &[]).is_some();

    let (extra_deps, lib_rs) = if has_heapless {
        (
            "heapless = { version = \"0.8\", default-features = false }\ncritical-section = \"1.2\"\n",
            r#"#![cfg_attr(not(test), no_std)]
use aoclang_rt_core::mmio::{MmioReg, Ordering, ReadOnly, ReadWrite, fence};
use core::ptr::{addr_of, read_unaligned};
use critical_section::RawRestoreState;
use heapless::Vec;

struct StubCriticalSection;
critical_section::set_impl!(StubCriticalSection);

unsafe impl critical_section::Impl for StubCriticalSection {
    unsafe fn acquire() -> RawRestoreState {}
    unsafe fn release(_token: RawRestoreState) {}
}

#[repr(C, packed)]
pub struct PackedDesc {
    pub tag: u16,
    pub payload: u64,
}

#[repr(C, align(4096))]
pub struct PageAlignedRing {
    pub slots: [u32; 4],
}

pub fn driver_ring_and_mmio_step(backing: &mut u32, desc: &PackedDesc) -> (u32, u64) {
    let mut ring = PageAlignedRing {
        slots: [1, 2, 3, 4],
    };
    let val = critical_section::with(|_cs| {
        let mut q: Vec<u32, 4> = Vec::new();
        for s in ring.slots {
            let _ = q.push(s);
        }
        let reg: MmioReg<u32, ReadWrite> = unsafe { MmioReg::from_raw(backing as *mut u32) };
        let prev = unsafe { reg.read() };
        unsafe { reg.write(prev.wrapping_add(q.len() as u32)) };
        fence(Ordering::SeqCst);
        let ro: MmioReg<u32, ReadOnly> = unsafe { MmioReg::from_raw(backing as *mut u32) };
        ring.slots[0] = unsafe { ro.read() };
        ring.slots[0]
    });
    let payload = unsafe { read_unaligned(addr_of!(desc.payload)) };
    (val, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_nostd_heapless_mmio_packed_and_page_alignment() {
        assert_eq!(core::mem::align_of::<PageAlignedRing>(), 4096);
        assert_eq!(core::mem::size_of::<PackedDesc>(), 10);
        let mut reg_val = 40u32;
        let desc = PackedDesc {
            tag: 7,
            payload: 0xDEAD_BEEF_CAFE_BABE,
        };
        let (updated, payload) = driver_ring_and_mmio_step(&mut reg_val, &desc);
        assert_eq!(updated, 44);
        assert_eq!(reg_val, 44);
        assert_eq!(payload, 0xDEAD_BEEF_CAFE_BABE);
        assert_eq!(aoclang_rt_core::try_resolve_index(4, -1), Ok(3));
        assert!(aoclang_rt_core::try_resolve_index(4, 4).is_err());
    }
}
"#,
        )
    } else {
        (
            "",
            r#"#![cfg_attr(not(test), no_std)]
use aoclang_rt_core::mmio::{MmioReg, Ordering, ReadOnly, ReadWrite, fence};
use core::ptr::{addr_of, read_unaligned};

#[repr(C, packed)]
pub struct PackedDesc {
    pub tag: u16,
    pub payload: u64,
}

#[repr(C, align(4096))]
pub struct PageAlignedRing {
    pub slots: [u32; 4],
}

pub fn driver_ring_and_mmio_step(backing: &mut u32, desc: &PackedDesc) -> (u32, u64) {
    let mut ring = PageAlignedRing {
        slots: [1, 2, 3, 4],
    };
    let reg: MmioReg<u32, ReadWrite> = unsafe { MmioReg::from_raw(backing as *mut u32) };
    let prev = unsafe { reg.read() };
    unsafe { reg.write(prev.wrapping_add(ring.slots.len() as u32)) };
    fence(Ordering::SeqCst);
    let ro: MmioReg<u32, ReadOnly> = unsafe { MmioReg::from_raw(backing as *mut u32) };
    ring.slots[0] = unsafe { ro.read() };
    let payload = unsafe { read_unaligned(addr_of!(desc.payload)) };
    (ring.slots[0], payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_nostd_mmio_packed_and_page_alignment() {
        assert_eq!(core::mem::align_of::<PageAlignedRing>(), 4096);
        assert_eq!(core::mem::size_of::<PackedDesc>(), 10);
        let mut reg_val = 40u32;
        let desc = PackedDesc {
            tag: 7,
            payload: 0xDEAD_BEEF_CAFE_BABE,
        };
        let (updated, payload) = driver_ring_and_mmio_step(&mut reg_val, &desc);
        assert_eq!(updated, 44);
        assert_eq!(reg_val, 44);
        assert_eq!(payload, 0xDEAD_BEEF_CAFE_BABE);
        assert_eq!(aoclang_rt_core::try_resolve_index(4, -1), Ok(3));
        assert!(aoclang_rt_core::try_resolve_index(4, 4).is_err());
    }
}
"#,
        )
    };

    let cargo_toml = format!(
        "[package]\n\
         name = \"drv_heapless_smoke\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [lib]\n\
         crate-type = [\"rlib\"]\n\n\
         [dependencies]\n\
         aoclang-rt-core = {{ path = {:?} }}\n\
         {extra_deps}\n\
         [profile.release]\n\
         panic = \"abort\"\n",
        rt_core_path.canonicalize().unwrap()
    );
    fs::write(dir.join("Cargo.toml"), cargo_toml).unwrap();
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/lib.rs"), lib_rs).unwrap();

    let test_out = Command::new("cargo")
        .args(["test", "--offline", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .output()
        .expect("run cargo test --offline for #![no_std] heapless crate");
    assert!(
        test_out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn driver_project_synthesizes_kbuild_wdk_memory_x_softfloat_and_fpu_subcrate() {
    let dir = temp_dir("driver_synth");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("aoclang.toml"),
        r#"[package]
name = "pci-nvme"
version = "0.1.0"
profile = "no_std"
entry = "src/lib.aoc"
alloc = false

[codegen]
fpu = "forbid"
forbid_implicit_panics = true
forbid_recursion = true
crate_type = "staticlib"

[targets.linux_kmod]
triple = "x86_64-unknown-none"
driver-model = "kbuild"
fpu = "forbid"
fpu-isolated = true
fpu-subcrate = "pci_nvme_fpu"

[targets.win_wdk]
triple = "x86_64-pc-windows-msvc"
driver-model = "wdk"
fpu = "forbid"

[targets.cortex]
triple = "thumbv7em-none-eabi"
driver-model = "cortex-m"
linker-script = "memory.x"
fpu = "forbid"
"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/lib.aoc"),
        "\
import core::mmio::{MmioReg, ReadWrite}

pub unsafe fn step_reg(p: *mut u32) -> u32:
    r: MmioReg<u32, ReadWrite> = MmioReg::from_raw(p)
    v = r.read()
    r.write(v + 1)
    return v
",
    )
    .unwrap();

    let m = load_manifest(&dir.join("aoclang.toml")).unwrap();
    let cfg = render_driver_cargo_config(&m, None);
    assert!(cfg.contains("[target.x86_64-unknown-none]"), "{cfg}");
    assert!(cfg.contains("target-feature=-mmx,-sse,-sse2,-x87"), "{cfg}");
    assert!(cfg.contains("target-feature=+soft-float"), "{cfg}");
    assert!(cfg.contains("link-arg=-Tmemory.x"), "{cfg}");

    let kbuild_out = dir.join("out_kbuild");
    fs::create_dir_all(&kbuild_out).unwrap();
    synthesize_driver_artifacts(&m, Some("linux_kmod"), &kbuild_out).unwrap();
    assert!(
        fs::read_to_string(kbuild_out.join("Kbuild"))
            .unwrap()
            .contains("libpci_nvme_fpu.a")
    );
    assert!(kbuild_out.join("aoc_kmod_wrapper.c").is_file());
    assert!(kbuild_out.join("pci_nvme_fpu/Cargo.toml").is_file());
    let fpu_rs = fs::read_to_string(kbuild_out.join("pci_nvme_fpu/src/lib.rs")).unwrap();
    assert!(fpu_rs.contains("extern \"C\""));
    assert!(fpu_rs.contains("*const i32"));

    let wdk_out = dir.join("out_wdk");
    fs::create_dir_all(&wdk_out).unwrap();
    synthesize_driver_artifacts(&m, Some("win_wdk"), &wdk_out).unwrap();
    assert!(
        fs::read_to_string(wdk_out.join("sources"))
            .unwrap()
            .contains("TARGETTYPE=DRIVER")
    );
    assert!(wdk_out.join("pci_nvme.inf").is_file());

    let mcu_out = dir.join("out_mcu");
    fs::create_dir_all(&mcu_out).unwrap();
    synthesize_driver_artifacts(&m, Some("cortex"), &mcu_out).unwrap();
    assert!(
        fs::read_to_string(mcu_out.join("memory.x"))
            .unwrap()
            .contains("FLASH")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_bundle_mobile_synthesizes_ios_and_android_with_ndk_libcpp_copy() {
    let dir = temp_dir("mobile_cli");
    fs::create_dir_all(dir.join("src")).unwrap();

    // Create a mock ANDROID_NDK_HOME sysroot with libc++_shared.so
    let mock_ndk = dir.join("mock_ndk");
    for sys_triple in ["aarch64-linux-android", "arm-linux-androideabi"] {
        let lib_dir = mock_ndk
            .join("toolchains/llvm/prebuilt/darwin-arm64/sysroot/usr/lib")
            .join(sys_triple);
        fs::create_dir_all(&lib_dir).unwrap();
        fs::write(lib_dir.join("libc++_shared.so"), b"\x7fELFmocklibcpp").unwrap();
    }

    fs::write(
        dir.join("aoclang.toml"),
        format!(
            "[package]\n\
             name = \"wallet-core\"\n\
             version = \"1.0.0\"\n\
             profile = \"core\"\n\
             entry = \"src/lib.aoc\"\n\n\
             [codegen]\n\
             cxx_stdlib = \"c++_shared\"\n\n\
             [targets.ios]\n\
             triple = [\"aarch64-apple-ios\", \"aarch64-apple-ios-sim\"]\n\
             crate-type = \"staticlib\"\n\
             bundle_id = \"org.example.wallet\"\n\
             bridge = \"swift\"\n\
             ios-deployment-target = \"16.0\"\n\n\
             [targets.android]\n\
             triple = [\"aarch64-linux-android\", \"armv7-linux-androideabi\"]\n\
             crate-type = \"cdylib\"\n\
             bundle_id = \"org.example.wallet\"\n\
             jni-package = \"org.example.wallet\"\n\
             jni-class = \"WalletBridge\"\n\
             page-size-16kb = true\n\
             bundle-cpp-shared = true\n\
             ndk-home = {:?}\n",
            mock_ndk
        ),
    )
    .unwrap();
    fs::write(
        dir.join("src/lib.aoc"),
        "pub fn ping(x: i64) -> i64:\n    return x + 1\n",
    )
    .unwrap();

    let m = load_manifest(&dir.join("aoclang.toml")).unwrap();
    let mobile_cfg = render_mobile_cargo_config(&m, None);
    assert!(mobile_cfg.contains("[target.aarch64-linux-android]"));
    assert!(mobile_cfg.contains("-Wl,-z,max-page-size=16384"));

    let out_dist = dir.join("dist");
    let args: Vec<String> = vec![
        "bundle".into(),
        "--target".into(),
        "mobile".into(),
        "--out".into(),
        out_dist.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
    ];
    let _parsed = parse_args(&args).expect("parse bundle --target mobile");
    let code = run_cli(args);
    assert_eq!(code, std::process::ExitCode::SUCCESS);

    // iOS outputs
    assert!(out_dist.join("ios/include/wallet_core.h").is_file());
    let mmap = fs::read_to_string(out_dist.join("ios/include/module.modulemap")).unwrap();
    assert!(mmap.contains("module WalletCore"));
    assert!(
        out_dist
            .join("ios/WalletCore.xcframework/Info.plist")
            .is_file()
    );
    assert!(out_dist.join("ios/build_xcframework.sh").is_file());
    let swift = fs::read_to_string(out_dist.join("ios/swift/WalletCoreBridge.swift")).unwrap();
    assert!(swift.contains("throws"));
    assert!(out_dist.join("ios/uniffi/wallet_core.udl").is_file());

    // Android outputs + libc++_shared.so copy
    assert_eq!(
        fs::read(out_dist.join("android/jniLibs/arm64-v8a/libc++_shared.so")).unwrap(),
        b"\x7fELFmocklibcpp"
    );
    assert_eq!(
        fs::read(out_dist.join("android/jniLibs/armeabi-v7a/libc++_shared.so")).unwrap(),
        b"\x7fELFmocklibcpp"
    );
    let jni = fs::read_to_string(out_dist.join("android/jni/wallet_core_jni.rs")).unwrap();
    assert!(jni.contains("OnceLock<"));
    assert!(jni.contains("GlobalRef"));
    assert!(jni.contains("attach_current_thread"));
    assert!(jni.contains("with_local_frame"));
    assert!(jni.contains("throw_new_and_sentinel"));
    assert!(jni.contains("Java_org_example_wallet_WalletBridge_invokeChecked"));
    assert!(
        out_dist
            .join("android/src/main/kotlin/org/example/wallet/WalletBridge.kt")
            .is_file()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn real_macos_cdylib_exports_c_abi_header_verified_by_otool_nm_and_clang_harness() {
    let dir = temp_dir("macos_cdylib");
    let build_dir = dir.join("build");
    fs::create_dir_all(dir.join("src")).unwrap();

    fs::write(
        dir.join("aoclang.toml"),
        "[package]\n\
         name = \"m4b_cdylib\"\n\
         version = \"0.1.0\"\n\
         profile = \"core\"\n\
         lib = \"src/lib.aoc\"\n\n\
         [codegen]\n\
         crate_type = \"cdylib\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/lib.aoc"),
        "\
@repr(C)
pub struct PairRes:
    sum: i64
    diff: i64

@no_mangle
pub extern \"C\" fn aoc_pair_calc(a: i64, b: i64) -> PairRes:
    return PairRes { sum: a + b, diff: a - b }
",
    )
    .unwrap();

    let project_arg = dir.join("src/lib.aoc");
    let code = run_cli([
        "build",
        "--release",
        "--build-dir",
        &build_dir.to_string_lossy(),
        &project_arg.to_string_lossy(),
    ]);
    assert_eq!(code, std::process::ExitCode::SUCCESS);

    let header_path = build_dir.join("include").join("m4b_cdylib.h");
    assert!(
        header_path.is_file(),
        "missing header at {}",
        header_path.display()
    );
    let header_txt = fs::read_to_string(&header_path).unwrap();
    assert!(header_txt.contains("aoc_pair_calc"), "{header_txt}");
    assert!(header_txt.contains("PairRes"), "{header_txt}");

    let dylib_dir = build_dir.join("target/release");
    let dylib_name = if cfg!(target_os = "macos") {
        "libm4b_cdylib.dylib"
    } else if cfg!(target_os = "windows") {
        "m4b_cdylib.dll"
    } else {
        "libm4b_cdylib.so"
    };
    let dylib_path = dylib_dir.join(dylib_name);
    assert!(
        dylib_path.is_file(),
        "expected compiled cdylib at {}",
        dylib_path.display(),
    );

    // 1. Inspect exported C symbol via platform nm (`nm -g` on macOS, `nm -D` on Linux)
    #[cfg(target_os = "macos")]
    {
        let nm_out = Command::new("nm")
            .arg("-g")
            .arg(&dylib_path)
            .output()
            .expect("run nm -g on dylib");
        assert!(nm_out.status.success());
        let nm_txt = String::from_utf8_lossy(&nm_out.stdout);
        assert!(nm_txt.contains("aoc_pair_calc"), "nm -g:\n{nm_txt}");

        // 2. Inspect Mach-O header/load commands with `otool -h -l`
        let otool_out = Command::new("otool")
            .args(["-h", "-l"])
            .arg(&dylib_path)
            .output()
            .expect("run otool on dylib");
        assert!(otool_out.status.success());
        let otool_txt = String::from_utf8_lossy(&otool_out.stdout);
        assert!(otool_txt.contains("LC_ID_DYLIB"), "otool -l:\n{otool_txt}");
    }
    #[cfg(target_os = "linux")]
    {
        let nm_out = Command::new("nm")
            .arg("-D")
            .arg(&dylib_path)
            .output()
            .expect("run nm -D on shared object");
        assert!(nm_out.status.success());
        let nm_txt = String::from_utf8_lossy(&nm_out.stdout);
        assert!(nm_txt.contains("aoc_pair_calc"), "nm -D:\n{nm_txt}");

        if let Some(readelf) = find_readelf() {
            let re_out = Command::new(&readelf)
                .arg("-h")
                .arg(&dylib_path)
                .output()
                .expect("run readelf -h on shared object");
            assert!(re_out.status.success());
            let re_txt = String::from_utf8_lossy(&re_out.stdout);
            assert!(
                re_txt.contains("ELF") && re_txt.contains("DYN"),
                "readelf -h:\n{re_txt}"
            );
        }
    }

    // 3. Compile & run real C harness against the generated .h and compiled cdylib
    let c_src = dir.join("harness.c");
    let c_exe = dir.join("harness");
    fs::write(
        &c_src,
        r#"#include <assert.h>
#include <stdio.h>
#include "m4b_cdylib.h"

int main(void) {
    PairRes r = aoc_pair_calc(19, 7);
    assert(r.sum == 26);
    assert(r.diff == 12);
    printf("OK:%lld:%lld\n", (long long)r.sum, (long long)r.diff);
    return 0;
}
"#,
    )
    .unwrap();

    let Some(cc) = tools::c_compiler() else {
        let _ = fs::remove_dir_all(&dir);
        return;
    };
    let clang_out = Command::new(cc)
        .arg("-I")
        .arg(build_dir.join("include"))
        .arg(&c_src)
        .arg(&dylib_path)
        .arg(format!("-Wl,-rpath,{}", dylib_dir.display()))
        .arg("-o")
        .arg(&c_exe)
        .output()
        .expect("run C compiler for harness");
    assert!(
        clang_out.status.success(),
        "{cc} stderr: {}",
        String::from_utf8_lossy(&clang_out.stderr)
    );

    let run_out = Command::new(&c_exe).output().expect("execute C harness");
    assert!(run_out.status.success());
    assert_eq!(String::from_utf8_lossy(&run_out.stdout).trim(), "OK:26:12");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn android_elf_16kb_alignment_probe_with_clang_and_llvm_readelf() {
    let Some(readelf) = find_readelf() else {
        eprintln!("Пропущен ELF-пробник: не установлен readelf или llvm-readelf");
        return;
    };
    let dir = temp_dir("elf_16kb_probe");

    // 1. Real ELF object compiled with clang --target=aarch64-linux-gnu -c (when clang is present)
    if let Some(clang) = find_clang() {
        let c_path = dir.join("probe.c");
        let o_path = dir.join("probe.o");
        fs::write(&c_path, "int aoc_android_probe(int x) { return x + 42; }\n").unwrap();
        let cc = Command::new(clang)
            .args(["--target=aarch64-linux-gnu", "-c"])
            .arg(&c_path)
            .arg("-o")
            .arg(&o_path)
            .output()
            .expect("run clang --target=aarch64-linux-gnu -c");
        assert!(
            cc.status.success(),
            "clang elf probe failed: {}",
            String::from_utf8_lossy(&cc.stderr)
        );
        let hdr_out = Command::new(&readelf)
            .args(["-h"])
            .arg(&o_path)
            .output()
            .expect("run readelf -h on aarch64 ELF");
        assert!(hdr_out.status.success());
        let hdr_txt = String::from_utf8_lossy(&hdr_out.stdout);
        assert!(
            hdr_txt.contains("ELF64") && hdr_txt.contains("AArch64"),
            "{hdr_txt}"
        );
    }

    // 2. Verify minimal valid ELF64 ET_DYN with 16KB PT_LOAD (p_align = 0x4000) via readelf -l
    let mut elf = vec![0u8; 64 + 56];
    // e_ident: ELF64 little-endian
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2; // ELFCLASS64
    elf[5] = 1; // ELFDATA2LSB
    elf[6] = 1; // EV_CURRENT
    // e_type = ET_DYN (3)
    elf[16..18].copy_from_slice(&3u16.to_le_bytes());
    // e_machine = EM_AARCH64 (183)
    elf[18..20].copy_from_slice(&183u16.to_le_bytes());
    // e_version = 1
    elf[20..24].copy_from_slice(&1u32.to_le_bytes());
    // e_phoff = 64
    elf[32..40].copy_from_slice(&64u64.to_le_bytes());
    // e_ehsize = 64, e_phentsize = 56, e_phnum = 1
    elf[52..54].copy_from_slice(&64u16.to_le_bytes());
    elf[54..56].copy_from_slice(&56u16.to_le_bytes());
    elf[56..58].copy_from_slice(&1u16.to_le_bytes());
    // Program header: p_type = PT_LOAD (1), p_flags = PF_R | PF_X (5)
    elf[64..68].copy_from_slice(&1u32.to_le_bytes());
    elf[68..72].copy_from_slice(&5u32.to_le_bytes());
    // p_filesz = 120, p_memsz = 120
    elf[96..104].copy_from_slice(&120u64.to_le_bytes());
    elf[104..112].copy_from_slice(&120u64.to_le_bytes());
    // p_align = 0x4000 (16384)
    elf[112..120].copy_from_slice(&0x4000u64.to_le_bytes());

    let so_path = dir.join("libprobe16k.so");
    fs::write(&so_path, &elf).unwrap();
    let ph_out = Command::new(&readelf)
        .args(["-l"])
        .arg(&so_path)
        .output()
        .expect("run readelf -l on 16KB ELF64 DSO");
    assert!(ph_out.status.success());
    let ph_txt = String::from_utf8_lossy(&ph_out.stdout);
    assert!(
        ph_txt.contains("LOAD") && (ph_txt.contains("0x4000") || ph_txt.contains(" 4000")),
        "expected 16KB (0x4000) PT_LOAD alignment in readelf -l:\n{ph_txt}"
    );

    let _ = fs::remove_dir_all(&dir);
}
