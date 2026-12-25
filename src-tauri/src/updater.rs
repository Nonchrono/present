use semver::Version;
use serde::Deserialize;
use std::fs;
use std::io::Write;
#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter, Manager};

const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Nonchrono/present/releases/latest";

#[derive(Debug, Deserialize)]
struct ReleaseInfo {
    tag_name: String,
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

fn notify_ui(app: &AppHandle, message: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.emit("tray-notify", message.to_string());
    }
}

pub fn check_and_apply_update(app: AppHandle, silent_if_latest: bool) {
    std::thread::spawn(move || {
        let current_str = env!("CARGO_PKG_VERSION");
        let Ok(current_ver) = Version::parse(current_str) else {
            return;
        };

        if !silent_if_latest {
            notify_ui(&app, "업데이트 확인 중...");
        }

        let client = match reqwest::blocking::Client::builder()
            .user_agent(format!("present-widget/{}", current_str))
            .timeout(std::time::Duration::from_secs(20))
            .build()
        {
            Ok(c) => c,
            Err(_) => {
                if !silent_if_latest {
                    notify_ui(&app, "업데이트 확인 실패 :(");
                }
                return;
            }
        };

        let release: ReleaseInfo = match client
            .get(GITHUB_LATEST_RELEASE_API)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json())
        {
            Ok(info) => info,
            Err(_) => {
                if !silent_if_latest {
                    notify_ui(&app, "업데이트를 확인할 수 없어요");
                }
                return;
            }
        };

        let latest_str = release.tag_name.trim_start_matches('v');
        let Ok(latest_ver) = Version::parse(latest_str) else {
            return;
        };

        if latest_ver <= current_ver {
            if !silent_if_latest {
                notify_ui(&app, &format!("최신 버전이에요! (v{})", current_str));
            }
            return;
        }

        // Find platform-specific portable asset
        #[cfg(target_os = "windows")]
        let target_asset_name = "present.exe";
        #[cfg(target_os = "macos")]
        let target_asset_name = "present-macos-universal.zip";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let target_asset_name = "";

        let Some(asset) = release.assets.iter().find(|a| a.name == target_asset_name) else {
            if !silent_if_latest {
                notify_ui(&app, "이 OS용 업데이트 파일이 없어요");
            }
            return;
        };

        #[cfg(target_os = "macos")]
        {
            match check_macos_update_target() {
                Ok(_) => {}
                Err(MacosUpdateBlock::Translocated) => {
                    notify_ui(
                        &app,
                        &format!(
                            "v{} 업데이트가 있어요! 앱을 응용 프로그램 폴더로 옮긴 뒤 실행해 주세요",
                            latest_ver
                        ),
                    );
                    return;
                }
                Err(MacosUpdateBlock::NotWritable) => {
                    notify_ui(
                        &app,
                        &format!(
                            "v{} 업데이트가 있어요! 쓰기 가능한 폴더로 옮긴 뒤 업데이트해 주세요",
                            latest_ver
                        ),
                    );
                    return;
                }
                Err(MacosUpdateBlock::NotInAppBundle) => {
                    if !silent_if_latest {
                        notify_ui(&app, "앱 번들(.app)에서 실행 중일 때만 자동 업데이트돼요");
                    }
                    return;
                }
            }
        }

        notify_ui(&app, &format!("v{} 업데이트 다운로드 중!", latest_ver));

        let bytes = match client
            .get(&asset.browser_download_url)
            .timeout(std::time::Duration::from_secs(120))
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
        {
            Ok(b) => b,
            Err(_) => {
                notify_ui(&app, "업데이트 다운로드 실패 :(");
                return;
            }
        };

        if let Err(err) = apply_downloaded_update(&app, &bytes) {
            eprintln!("Update apply failed: {err}");
            notify_ui(&app, "업데이트 적용 실패 :(");
        }
    });
}

#[cfg(target_os = "windows")]
fn apply_downloaded_update(app: &AppHandle, bytes: &[u8]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = current_exe
        .parent()
        .ok_or_else(|| "Missing parent dir".to_string())?;
    let new_exe = parent.join("present.new.exe");

    let mut file = fs::File::create(&new_exe).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    drop(file);

    notify_ui(app, "업데이트 완료! 재시작할게요~");
    std::thread::sleep(std::time::Duration::from_millis(700));

    let script_path = std::env::temp_dir().join("present_self_update.bat");
    let script = format!(
        "@echo off\r\n\
        timeout /t 1 /nobreak >nul\r\n\
        :retry\r\n\
        move /y \"{new}\" \"{cur}\" >nul 2>&1\r\n\
        if errorlevel 1 (\r\n\
            timeout /t 1 /nobreak >nul\r\n\
            goto retry\r\n\
        )\r\n\
        start \"\" \"{cur}\"\r\n\
        del \"%~f0\"\r\n",
        new = new_exe.display(),
        cur = current_exe.display()
    );
    fs::write(&script_path, script).map_err(|e| e.to_string())?;

    Command::new("cmd")
        .args(["/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    app.exit(0);
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn is_macos_app_translocated(exe: &Path) -> bool {
    exe.to_string_lossy().contains("/AppTranslocation/")
}

#[cfg(target_os = "macos")]
enum MacosUpdateBlock {
    Translocated,
    NotInAppBundle,
    NotWritable,
}

#[cfg(target_os = "macos")]
fn find_macos_app_bundle(exe: &Path) -> Option<PathBuf> {
    let mut cur = exe;
    while let Some(parent) = cur.parent() {
        if parent.extension().and_then(|s| s.to_str()) == Some("app") {
            return Some(parent.to_path_buf());
        }
        cur = parent;
    }
    None
}

#[cfg(target_os = "macos")]
fn check_macos_update_target() -> Result<PathBuf, MacosUpdateBlock> {
    let current_exe = std::env::current_exe().map_err(|_| MacosUpdateBlock::NotInAppBundle)?;
    if is_macos_app_translocated(&current_exe) {
        return Err(MacosUpdateBlock::Translocated);
    }
    let app_bundle =
        find_macos_app_bundle(&current_exe).ok_or(MacosUpdateBlock::NotInAppBundle)?;
    let parent_dir = app_bundle.parent().ok_or(MacosUpdateBlock::NotWritable)?;

    let probe = parent_dir.join(format!(".present_update_probe_{}", std::process::id()));
    match fs::File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(app_bundle)
        }
        Err(_) => Err(MacosUpdateBlock::NotWritable),
    }
}

#[cfg(target_os = "macos")]
fn apply_downloaded_update(app: &AppHandle, bytes: &[u8]) -> Result<(), String> {
    let app_bundle = check_macos_update_target().map_err(|reason| match reason {
        MacosUpdateBlock::Translocated => {
            "App is running under macOS App Translocation (read-only)".to_string()
        }
        MacosUpdateBlock::NotInAppBundle => "Not running inside a .app bundle".to_string(),
        MacosUpdateBlock::NotWritable => {
            "Target directory for .app bundle is not writable".to_string()
        }
    })?;

    let tmp_dir = std::env::temp_dir().join("present_update_stage");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

    let zip_path = tmp_dir.join("present-macos-universal.zip");
    let mut file = fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    drop(file);

    let unpacked_dir = tmp_dir.join("unpacked");
    let status = Command::new("/usr/bin/ditto")
        .args([
            "-x",
            "-k",
            &zip_path.to_string_lossy(),
            &unpacked_dir.to_string_lossy(),
        ])
        .status()
        .map_err(|e| e.to_string())?;

    if !status.success() {
        return Err("ditto extraction failed".to_string());
    }

    let new_app = unpacked_dir.join("present.app");
    if !new_app.exists() {
        return Err("Extracted present.app not found".to_string());
    }

    notify_ui(app, "업데이트 완료! 재시작할게요~");
    std::thread::sleep(std::time::Duration::from_millis(700));

    let pid = std::process::id().to_string();
    let script = r#"
PID="$1"
CUR="$2"
NEW="$3"
TMP="$4"
BACKUP="${CUR}.old_backup"

i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 50 ]; do
    sleep 0.2
    i=$((i + 1))
done
sleep 0.3

rm -rf "$BACKUP" 2>/dev/null || true
if mv "$CUR" "$BACKUP"; then
    if /usr/bin/ditto "$NEW" "$CUR"; then
        xattr -cr "$CUR" 2>/dev/null || true
        rm -rf "$BACKUP" 2>/dev/null || true
    else
        rm -rf "$CUR" 2>/dev/null || true
        mv "$BACKUP" "$CUR" 2>/dev/null || true
    fi
fi

open -n "$CUR"
rm -rf "$TMP" 2>/dev/null || true
"#;

    Command::new("/bin/sh")
        .args([
            "-c",
            script,
            "present-updater",
            &pid,
            &app_bundle.to_string_lossy(),
            &new_app.to_string_lossy(),
            &tmp_dir.to_string_lossy(),
        ])
        .spawn()
        .map_err(|e| e.to_string())?;

    app.exit(0);
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn apply_downloaded_update(_app: &AppHandle, _bytes: &[u8]) -> Result<(), String> {
    Err("Unsupported platform".to_string())
}
