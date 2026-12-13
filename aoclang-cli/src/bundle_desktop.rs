//! Генерация десктопных бандлов и манифестов упаковки ОС (4B):
//! - macOS: `<App>.app/Contents/Info.plist`, `Contents/MacOS/`, `Contents/Resources/`, `package_dmg.sh` + `dmg_manifest.json`
//! - Windows: `<app>.rc`, `<app>.exe.manifest` (PerMonitorV2 DPI), `<app>.wxs` (WiX MSI)
//! - Linux: `<app>.AppDir/<app>.desktop`, `AppRun`, `usr/bin/`, `usr/lib/`, `appimage.json`

use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::AocManifest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopTarget {
    Macos,
    Windows,
    Linux,
    All,
}

impl DesktopTarget {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "macos" | "darwin" | "mac" => Ok(Self::Macos),
            "windows" | "win" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            "all" => Ok(Self::All),
            other => Err(format!(
                "неизвестный таргет для bundle: «{other}» (ожидается macos, windows, linux или all)"
            )),
        }
    }

    pub fn host_default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleOpts {
    pub project: String,
    pub target: DesktopTarget,
    pub out: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleReport {
    pub app_name: String,
    pub version: String,
    pub out_dir: PathBuf,
    pub generated_files: Vec<PathBuf>,
}

pub fn synthesize_desktop_bundles(
    project_root: &Path,
    manifest: Option<&AocManifest>,
    target: DesktopTarget,
    out_dir: &Path,
) -> Result<BundleReport, String> {
    let raw_name = manifest
        .and_then(AocManifest::package_name)
        .map(str::to_string)
        .unwrap_or_else(|| {
            project_root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("AocApp")
                .to_string()
        });
    let version = manifest
        .map(AocManifest::package_version)
        .unwrap_or("0.1.0")
        .to_string();
    let bin_name = sanitize_bin_name(&raw_name);
    let display_name = crate::manifest::validate_safe_path_component("package.name", &raw_name)?;

    fs::create_dir_all(out_dir)
        .map_err(|e| format!("не удалось создать {}: {e}", out_dir.display()))?;

    let mut generated = Vec::new();

    if matches!(target, DesktopTarget::Macos | DesktopTarget::All) {
        synthesize_macos(
            out_dir,
            &display_name,
            &bin_name,
            &version,
            manifest,
            &mut generated,
        )?;
    }
    if matches!(target, DesktopTarget::Windows | DesktopTarget::All) {
        synthesize_windows(
            out_dir,
            &display_name,
            &bin_name,
            &version,
            manifest,
            &mut generated,
        )?;
    }
    if matches!(target, DesktopTarget::Linux | DesktopTarget::All) {
        synthesize_linux(
            out_dir,
            &display_name,
            &bin_name,
            &version,
            manifest,
            &mut generated,
        )?;
    }

    Ok(BundleReport {
        app_name: display_name,
        version,
        out_dir: out_dir.to_path_buf(),
        generated_files: generated,
    })
}

fn sanitize_bin_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "aoc_app".to_string()
    } else {
        s
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn shell_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn parse_windows_version_triplet(version: &str) -> Result<(u16, u16, u16), String> {
    let core = version.split(['-', '+']).next().unwrap_or("").trim();
    let mut parts = core.split('.');
    let maj = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("некорректная версия «{version}»"))?
        .parse::<u16>()
        .map_err(|_| format!("некорректный компонент major в версии «{version}»"))?;
    let min = parts
        .next()
        .unwrap_or("0")
        .parse::<u16>()
        .map_err(|_| format!("некорректный компонент minor в версии «{version}»"))?;
    let pat = parts
        .next()
        .unwrap_or("0")
        .parse::<u16>()
        .map_err(|_| format!("некорректный компонент patch в версии «{version}»"))?;
    if parts.next().is_some() {
        return Err(format!("некорректная версия «{version}»"));
    }
    Ok((maj, min, pat))
}

fn rc_escape(s: &str) -> Result<String, String> {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\0' => return Err("строка ресурса .rc не может содержать NUL".to_string()),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                return Err(
                    "строка ресурса .rc содержит недопустимый управляющий символ".to_string(),
                );
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

fn validate_desktop_field(label: &str, value: &str) -> Result<(), String> {
    if value.chars().any(char::is_control) {
        return Err(format!(
            "поле {label} для .desktop содержит недопустимые переводы строк или управляющие символы"
        ));
    }
    Ok(())
}

fn synthesize_macos(
    out_dir: &Path,
    display_name: &str,
    bin_name: &str,
    version: &str,
    manifest: Option<&AocManifest>,
    generated: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let mac_cfg = manifest.and_then(|m| {
        m.target_config("macos")
            .or_else(|| m.target_config("aarch64-apple-darwin"))
            .or_else(|| m.target_config("x86_64-apple-darwin"))
    });
    let bundle_id = mac_cfg
        .as_ref()
        .and_then(|c| c.bundle_id.clone())
        .unwrap_or_else(|| format!("dev.aoclang.{}", bin_name.replace('-', "")));
    let high_dpi = mac_cfg.as_ref().and_then(|c| c.high_dpi).unwrap_or(true);
    let icon_name = mac_cfg
        .as_ref()
        .and_then(|c| c.icon.clone())
        .unwrap_or_else(|| format!("{bin_name}.icns"));

    let mac_root = out_dir.join("macos");
    let app_dir = mac_root.join(format!("{display_name}.app"));
    let contents_dir = app_dir.join("Contents");
    let macos_bin_dir = contents_dir.join("MacOS");
    let res_dir = contents_dir.join("Resources");
    fs::create_dir_all(&macos_bin_dir)
        .map_err(|e| format!("не удалось создать {}: {e}", macos_bin_dir.display()))?;
    fs::create_dir_all(&res_dir)
        .map_err(|e| format!("не удалось создать {}: {e}", res_dir.display()))?;

    let plist_path = contents_dir.join("Info.plist");
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>CFBundleDevelopmentRegion</key>\n\
           <string>en</string>\n\
           <key>CFBundleExecutable</key>\n\
           <string>{}</string>\n\
           <key>CFBundleIconFile</key>\n\
           <string>{}</string>\n\
           <key>CFBundleIdentifier</key>\n\
           <string>{}</string>\n\
           <key>CFBundleInfoDictionaryVersion</key>\n\
           <string>6.0</string>\n\
           <key>CFBundleName</key>\n\
           <string>{}</string>\n\
           <key>CFBundleDisplayName</key>\n\
           <string>{}</string>\n\
           <key>CFBundlePackageType</key>\n\
           <string>APPL</string>\n\
           <key>CFBundleShortVersionString</key>\n\
           <string>{}</string>\n\
           <key>CFBundleVersion</key>\n\
           <string>{}</string>\n\
           <key>LSMinimumSystemVersion</key>\n\
           <string>12.0</string>\n\
           <key>NSHighResolutionCapable</key>\n\
           <{}/>\n\
         </dict>\n\
         </plist>\n",
        xml_escape(bin_name),
        xml_escape(&icon_name),
        xml_escape(&bundle_id),
        xml_escape(display_name),
        xml_escape(display_name),
        xml_escape(version),
        xml_escape(version),
        if high_dpi { "true" } else { "false" }
    );
    fs::write(&plist_path, plist)
        .map_err(|e| format!("не удалось записать {}: {e}", plist_path.display()))?;
    generated.push(plist_path);

    let dmg_script_path = mac_root.join("package_dmg.sh");
    let app_bundle = format!("{display_name}.app");
    let dmg_name = format!("{bin_name}-{version}.dmg");
    let dmg_script = format!(
        "#!/usr/bin/env bash\n\
         set -euo pipefail\n\
         # AUTO-GENERATED BY aoclangc bundle\n\
         APP_BUNDLE={}\n\
         DMG_NAME={}\n\
         if command -v codesign >/dev/null 2>&1 && [[ -n \"${{APPLE_SIGN_IDENTITY:-}}\" ]]; then\n\
           codesign --force --deep --options runtime --sign \"$APPLE_SIGN_IDENTITY\" \"$APP_BUNDLE\"\n\
         fi\n\
         hdiutil create -volname {} -srcfolder \"$APP_BUNDLE\" -ov -format UDZO \"$DMG_NAME\"\n",
        shell_literal(&app_bundle),
        shell_literal(&dmg_name),
        shell_literal(display_name),
    );
    fs::write(&dmg_script_path, dmg_script)
        .map_err(|e| format!("не удалось записать {}: {e}", dmg_script_path.display()))?;
    set_executable_if_unix(&dmg_script_path);
    generated.push(dmg_script_path);

    let dmg_manifest_path = mac_root.join("dmg_manifest.json");
    let dmg_manifest_json = serde_json::json!({
        "app_bundle": app_bundle,
        "bundle_id": bundle_id,
        "executable": bin_name,
        "version": version,
        "dmg_file": dmg_name,
        "high_dpi": high_dpi,
    });
    let dmg_manifest = format!(
        "{}\n",
        serde_json::to_string_pretty(&dmg_manifest_json)
            .map_err(|e| format!("не удалось сериализовать dmg_manifest.json: {e}"))?
    );
    fs::write(&dmg_manifest_path, dmg_manifest)
        .map_err(|e| format!("не удалось записать {}: {e}", dmg_manifest_path.display()))?;
    generated.push(dmg_manifest_path);

    Ok(())
}

// Custom UUIDv8 from the stable product identity. Do not include version or build path.
fn upgrade_code(identity: &str) -> String {
    let mut hash = 0x6c62272e07bb014262b821756295c58du128;
    for byte in identity.bytes() {
        hash = (hash ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013b);
    }
    let id = format!(
        "{:032X}",
        (hash & !0xf000_c000_0000_0000_0000u128) | 0x8000_8000_0000_0000_0000u128
    );
    format!(
        "{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    )
}

fn synthesize_windows(
    out_dir: &Path,
    display_name: &str,
    bin_name: &str,
    version: &str,
    manifest: Option<&AocManifest>,
    generated: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let win_cfg = manifest.and_then(|m| {
        m.target_config("x86_64-pc-windows-msvc")
            .or_else(|| m.target_config("aarch64-pc-windows-msvc"))
            .or_else(|| m.target_config("windows"))
    });
    let publisher = win_cfg
        .as_ref()
        .and_then(|c| c.publisher.clone())
        .unwrap_or_else(|| "aoclang".to_string());
    let icon_path = win_cfg
        .as_ref()
        .and_then(|c| c.icon.clone())
        .unwrap_or_else(|| format!("{bin_name}.ico"));
    let subsystem = win_cfg
        .as_ref()
        .and_then(|c| c.subsystem.clone())
        .or_else(|| manifest.and_then(AocManifest::windows_subsystem_policy))
        .unwrap_or_else(|| "windows".to_string());

    let win_root = out_dir.join("windows");
    let (v_maj, v_min, v_pat) = parse_windows_version_triplet(version)?;
    let rc_bin = rc_escape(bin_name)?;
    let rc_icon = rc_escape(&icon_path)?;
    let rc_publisher = rc_escape(&publisher)?;
    let rc_display = rc_escape(display_name)?;
    let rc_version = rc_escape(version)?;
    let rc_subsystem = rc_escape(&subsystem)?;

    fs::create_dir_all(&win_root)
        .map_err(|e| format!("не удалось создать {}: {e}", win_root.display()))?;

    let rc_path = win_root.join(format!("{bin_name}.rc"));
    let rc = format!(
        "// AUTO-GENERATED BY aoclangc bundle\n\
         #define RT_MANIFEST 24\n\
         1 RT_MANIFEST \"{rc_bin}.exe.manifest\"\n\
         IDI_ICON1 ICON \"{rc_icon}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {v_maj},{v_min},{v_pat},0\n\
         PRODUCTVERSION {v_maj},{v_min},{v_pat},0\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"{rc_publisher}\"\n\
               VALUE \"FileDescription\", \"{rc_display}\"\n\
               VALUE \"FileVersion\", \"{rc_version}\"\n\
               VALUE \"OriginalFilename\", \"{rc_bin}.exe\"\n\
               VALUE \"ProductName\", \"{rc_display}\"\n\
               VALUE \"ProductVersion\", \"{rc_version}\"\n\
               VALUE \"Subsystem\", \"{rc_subsystem}\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x0409, 1200\n\
           END\n\
         END\n"
    );
    fs::write(&rc_path, rc)
        .map_err(|e| format!("не удалось записать {}: {e}", rc_path.display()))?;
    generated.push(rc_path);

    let exe_manifest_path = win_root.join(format!("{bin_name}.exe.manifest"));
    let exe_manifest = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\n\
           <assemblyIdentity version=\"{v_maj}.{v_min}.{v_pat}.0\" processorArchitecture=\"*\" name=\"{}\" type=\"win32\"/>\n\
           <application xmlns=\"urn:schemas-microsoft-com:asm.v3\">\n\
             <windowsSettings>\n\
               <dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2</dpiAwareness>\n\
             </windowsSettings>\n\
           </application>\n\
         </assembly>\n",
        xml_escape(bin_name)
    );
    fs::write(&exe_manifest_path, exe_manifest)
        .map_err(|e| format!("не удалось записать {}: {e}", exe_manifest_path.display()))?;
    generated.push(exe_manifest_path);

    let wxs_path = win_root.join(format!("{bin_name}.wxs"));
    let fallback = format!(
        "{publisher}/{}",
        manifest
            .and_then(AocManifest::package_name)
            .unwrap_or(bin_name)
    );
    let identity = win_cfg
        .as_ref()
        .and_then(|cfg| cfg.bundle_id.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&fallback);
    let upgrade = upgrade_code(identity);
    let wxs = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Wix xmlns=\"http://schemas.microsoft.com/wix/2006/wi\">\n\
           <Product Id=\"*\" Name=\"{}\" Language=\"1033\" Version=\"{v_maj}.{v_min}.{v_pat}.0\" Manufacturer=\"{}\" UpgradeCode=\"{upgrade}\">\n\
             <Package InstallerVersion=\"500\" Compressed=\"yes\" InstallScope=\"perMachine\"/>\n\
             <MajorUpgrade DowngradeErrorMessage=\"A newer version of [ProductName] is already installed.\"/>\n\
             <MediaTemplate EmbedCab=\"yes\"/>\n\
             <Directory Id=\"TARGETDIR\" Name=\"SourceDir\">\n\
               <Directory Id=\"ProgramFiles64Folder\">\n\
                 <Directory Id=\"INSTALLFOLDER\" Name=\"{}\"/>\n\
               </Directory>\n\
             </Directory>\n\
             <DirectoryRef Id=\"INSTALLFOLDER\">\n\
               <Component Id=\"MainExecutable\" Guid=\"*\">\n\
                 <File Id=\"AppExe\" Source=\"{}.exe\" KeyPath=\"yes\"/>\n\
               </Component>\n\
             </DirectoryRef>\n\
             <Feature Id=\"MainFeature\" Title=\"{}\" Level=\"1\">\n\
               <ComponentRef Id=\"MainExecutable\"/>\n\
             </Feature>\n\
           </Product>\n\
         </Wix>\n",
        xml_escape(display_name),
        xml_escape(&publisher),
        xml_escape(display_name),
        xml_escape(bin_name),
        xml_escape(display_name),
    );
    fs::write(&wxs_path, wxs)
        .map_err(|e| format!("не удалось записать {}: {e}", wxs_path.display()))?;
    generated.push(wxs_path);

    Ok(())
}

fn synthesize_linux(
    out_dir: &Path,
    display_name: &str,
    bin_name: &str,
    version: &str,
    manifest: Option<&AocManifest>,
    generated: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let linux_cfg = manifest.and_then(|m| {
        m.target_config("linux")
            .or_else(|| m.target_config("x86_64-unknown-linux-gnu"))
    });
    let categories = linux_cfg
        .as_ref()
        .and_then(|c| c.categories.clone())
        .unwrap_or_else(|| "Utility;".to_string());
    let comment = linux_cfg
        .as_ref()
        .and_then(|c| c.comment.clone())
        .unwrap_or_else(|| format!("{display_name} application"));

    validate_desktop_field("Name", display_name)?;
    validate_desktop_field("Comment", &comment)?;
    validate_desktop_field("Categories", &categories)?;
    validate_desktop_field("X-AppImage-Version", version)?;

    let linux_root = out_dir.join("linux");
    let app_dir = linux_root.join(format!("{display_name}.AppDir"));
    let usr_bin = app_dir.join("usr").join("bin");
    let usr_lib = app_dir.join("usr").join("lib");
    fs::create_dir_all(&usr_bin)
        .map_err(|e| format!("не удалось создать {}: {e}", usr_bin.display()))?;
    fs::create_dir_all(&usr_lib)
        .map_err(|e| format!("не удалось создать {}: {e}", usr_lib.display()))?;

    let desktop_path = app_dir.join(format!("{bin_name}.desktop"));
    let desktop = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={display_name}\n\
         Comment={comment}\n\
         Exec={bin_name}\n\
         Icon={bin_name}\n\
         Categories={categories}\n\
         Terminal=false\n\
         X-AppImage-Version={version}\n"
    );
    fs::write(&desktop_path, desktop)
        .map_err(|e| format!("не удалось записать {}: {e}", desktop_path.display()))?;
    generated.push(desktop_path);

    let apprun_path = app_dir.join("AppRun");
    let apprun = format!(
        "#!/bin/sh\n\
         set -eu\n\
         HERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\n\
         export LD_LIBRARY_PATH=\"${{HERE}}/usr/lib:${{LD_LIBRARY_PATH:-}}\"\n\
         exec \"${{HERE}}/usr/bin/{bin_name}\" \"$@\"\n"
    );
    fs::write(&apprun_path, apprun)
        .map_err(|e| format!("не удалось записать {}: {e}", apprun_path.display()))?;
    set_executable_if_unix(&apprun_path);
    generated.push(apprun_path);

    let appimage_manifest_path = linux_root.join("appimage.json");
    let appimage_json = serde_json::json!({
        "app_dir": format!("{display_name}.AppDir"),
        "desktop_entry": format!("{bin_name}.desktop"),
        "executable": format!("usr/bin/{bin_name}"),
        "version": version,
        "output": format!("{bin_name}-{version}.AppImage"),
    });
    let appimage_manifest = format!(
        "{}\n",
        serde_json::to_string_pretty(&appimage_json)
            .map_err(|e| format!("не удалось сериализовать appimage.json: {e}"))?
    );
    fs::write(&appimage_manifest_path, appimage_manifest).map_err(|e| {
        format!(
            "не удалось записать {}: {e}",
            appimage_manifest_path.display()
        )
    })?;
    generated.push(appimage_manifest_path);

    Ok(())
}

#[cfg(unix)]
fn set_executable_if_unix(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o755);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn set_executable_if_unix(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_all_desktop_bundle_manifests() {
        let dir = std::env::temp_dir().join(format!(
            "aoclang_bundle_desktop_unit_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mf: AocManifest = toml::from_str(
            "\
[package]
name = \"TraceViewer\"
version = \"1.2.3\"
profile = \"core\"

[targets.macos]
bundle_id = \"dev.aoclang.traceviewer\"
high_dpi = true

[targets.x86_64-pc-windows-msvc]
subsystem = \"windows\"
publisher = \"AocLang Team\"
",
        )
        .unwrap();

        let out = dir.join("dist");
        let report = synthesize_desktop_bundles(&dir, Some(&mf), DesktopTarget::All, &out).unwrap();
        assert_eq!(report.app_name, "TraceViewer");

        let plist =
            fs::read_to_string(out.join("macos/TraceViewer.app/Contents/Info.plist")).unwrap();
        assert!(plist.contains("dev.aoclang.traceviewer"), "{plist}");
        assert!(plist.contains("NSHighResolutionCapable"), "{plist}");
        assert!(out.join("macos/package_dmg.sh").is_file());

        let rc = fs::read_to_string(out.join("windows/TraceViewer.rc")).unwrap();
        assert!(rc.contains("FILEVERSION 1,2,3,0"), "{rc}");
        assert!(rc.contains("AocLang Team"), "{rc}");
        let wxs = fs::read_to_string(out.join("windows/TraceViewer.wxs")).unwrap();
        assert!(wxs.contains("<Wix"), "{wxs}");
        assert!(out.join("windows/TraceViewer.exe.manifest").is_file());

        let desktop =
            fs::read_to_string(out.join("linux/TraceViewer.AppDir/TraceViewer.desktop")).unwrap();
        assert!(desktop.contains("[Desktop Entry]"), "{desktop}");
        let apprun = fs::read_to_string(out.join("linux/TraceViewer.AppDir/AppRun")).unwrap();
        assert!(apprun.contains("usr/bin/TraceViewer"), "{apprun}");

        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn product_upgrade_identity() {
    let dir = std::env::temp_dir().join(format!("aoc-wix-{}", std::process::id()));
    let code = |name: &str, version: &str| {
        synthesize_windows(&dir, name, name, version, None, &mut Vec::new()).unwrap();
        let xml = fs::read_to_string(dir.join(format!("windows/{name}.wxs"))).unwrap();
        xml.split("UpgradeCode=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string()
    };
    assert_eq!(code("first", "1.0.0"), code("first", "2.0.0"));
    assert_ne!(code("first", "1.0.0"), code("second", "1.0.0"));
    fs::remove_dir_all(&dir).unwrap();
}
