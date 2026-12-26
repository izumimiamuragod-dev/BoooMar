use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};

use crate::extras_cfg::{quick_find_zapret, save_zapret_quick_bat, ExtrasConfig};
use crate::process::SystemSnapshot;

#[derive(Debug, Clone)]
pub struct ZapretStatus {
    pub root_dir: Option<PathBuf>,
    pub is_running: bool,
    pub pid: Option<u32>,
    pub service_running: bool,
    pub active_preset: Option<String>,
    pub saved_preset: Option<String>,
    pub presets: Vec<String>,
}

pub fn find_zapret_dir() -> Option<PathBuf> {
    if let Some(shared) = crate::extras::shared_apps_dir() {
        let shared_zapret = shared.join("zapret2-next");
        if shared_zapret.exists() {
            return Some(shared_zapret);
        }
    }
    let candidates = [
        r"C:\Games\My\zapret2-next-v0.4.6",
        r"C:\Games\My\zapret-discord-youtube-1.10.4",
        r"C:\Games\My\zapret-discord-youtube-1.10.3",
    ];
    for p in candidates {
        let path = PathBuf::from(p);
        if path.exists() {
            return Some(path);
        }
    }
    quick_find_zapret()
}

pub fn query_zapret_status(snap: &SystemSnapshot) -> ZapretStatus {
    let root_dir = find_zapret_dir();
    let mut pid = None;

    for (p, proc_) in snap.sys.processes() {
        let name = proc_.name().to_string_lossy().to_ascii_lowercase();
        if name == "winws2.exe" || name == "winws.exe" || name == "goodbyedpi.exe" {
            pid = Some(p.as_u32());
            break;
        }
    }

    let service_running = if pid.is_some() {
        is_service_running("winws2") || is_service_running("zapret")
    } else {
        false
    };
    let presets = root_dir
        .as_deref()
        .map(list_presets_and_bats)
        .unwrap_or_default();
    let active_preset = if pid.is_some() || service_running {
        root_dir.as_deref().and_then(detect_active_preset)
    } else {
        None
    };

    let cfg = ExtrasConfig::load();
    let saved_preset = cfg
        .zapret_last_preset
        .or(cfg.zapret_saved_bat)
        .or_else(|| presets.first().cloned());

    ZapretStatus {
        root_dir,
        is_running: pid.is_some() || service_running,
        pid,
        service_running,
        active_preset,
        saved_preset,
        presets,
    }
}

/// Supports BOTH `zapret2-next` (`presets/*.txt.in`) AND classic `zapret-discord-youtube` (`*.bat`).
fn list_presets_and_bats(root: &Path) -> Vec<String> {
    let mut list = Vec::new();
    let presets_dir = root.join("presets");
    if let Ok(entries) = fs::read_dir(presets_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if let Some(stem) = name.strip_suffix(".txt.in") {
                    if !stem.starts_with('_') {
                        list.push(stem.to_string());
                    }
                }
            }
        }
    }

    // Classic .bat presets (general.bat, general (ALT).bat, etc.)
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".bat")
                    && !lower.starts_with("service")
                    && !lower.contains("uninstall")
                    && !lower.contains("update")
                {
                    list.push(name.to_string());
                }
            }
        }
    }

    list.sort_by(|a, b| {
        let score = |s: &str| match s {
            "general" => 0,
            "NEXT BALANCED" => 1,
            "NEXT SAFE" => 2,
            s if s.to_ascii_lowercase().starts_with("general") => 3,
            _ => 4,
        };
        score(a).cmp(&score(b)).then_with(|| a.cmp(b))
    });
    list
}

fn detect_active_preset(root: &Path) -> Option<String> {
    let runtime_dir = root.join("runtime");
    let mut latest: Option<(std::time::SystemTime, String)> = None;
    if let Ok(entries) = fs::read_dir(runtime_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                if let Some(rest) = fname
                    .strip_prefix("manual-")
                    .and_then(|s| s.strip_suffix(".txt"))
                {
                    if let Ok(meta) = entry.metadata() {
                        if let Ok(mtime) = meta.modified() {
                            let preset = rest.replace('_', " ");
                            if latest.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
                                latest = Some((mtime, preset));
                            }
                        }
                    }
                }
            }
        }
    }
    latest.map(|(_, name)| name)
}

/// Start Zapret (preset OR `.bat`) in a detached background thread, saving it for quick-toggle & hotkey.
pub fn spawn_start_zapret(root: PathBuf, preset: String) -> Receiver<Result<String, String>> {
    let mut cfg = ExtrasConfig::load();
    if preset.to_ascii_lowercase().ends_with(".bat") {
        cfg.zapret_saved_bat = Some(preset.clone());
    } else {
        cfg.zapret_last_preset = Some(preset.clone());
    }
    cfg.zapret_dir = Some(root.display().to_string());
    let _ = cfg.save();
    let _ = save_zapret_quick_bat(&root, &preset);

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = start_zapret_sync(&root, &preset);
        let _ = tx.send(res);
    });
    rx
}

pub fn spawn_stop_zapret(root: Option<PathBuf>) -> Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = stop_zapret_sync(root.as_deref());
        let _ = tx.send(res);
    });
    rx
}

pub fn start_zapret_sync(root: &Path, preset: &str) -> Result<String, String> {
    for p in ["winws2.exe", "winws.exe"] {
        let _ = hidden_cmd("taskkill")
            .args(["/F", "/IM", p])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    if preset.to_ascii_lowercase().ends_with(".bat") {
        let bat = root.join(preset);
        if !bat.exists() {
            return Err(format!("Не найден батник {}", bat.display()));
        }
        let _ = hidden_cmd("cmd.exe")
            .args(["/C", "call"])
            .arg(&bat)
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Ошибка запуска .bat: {}", e))?;
        return Ok(format!("Zapret запущен ({}) — батник сохранён.", preset));
    }

    let script = root.join("utils").join("run-preset.ps1");
    if !script.exists() {
        return Err("Не найден utils\\run-preset.ps1 (выбери .bat файл из списка)".to_string());
    }

    let status = hidden_powershell()
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(&script)
        .arg("-Preset")
        .arg(preset)
        .arg("-CloseDelaySeconds")
        .arg("0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Ошибка запуска: {}", e))?;

    if status.success() {
        Ok(format!("Zapret запущен ({}) — сохранён для быстрого старта.", preset))
    } else {
        Err(format!("Не удалось запустить Zapret ({}).", preset))
    }
}

pub fn stop_zapret_sync(root: Option<&Path>) -> Result<String, String> {
    for svc in ["winws2", "zapret"] {
        let _ = hidden_cmd("sc")
            .args(["stop", svc])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    for proc_name in ["winws2.exe", "winws.exe", "goodbyedpi.exe"] {
        let _ = hidden_cmd("taskkill")
            .args(["/F", "/IM", proc_name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    if let Some(r) = root {
        let svc_ctrl = r.join("utils").join("service-control.ps1");
        if svc_ctrl.exists() {
            let ps = format!(
                ". '{}'; Stop-ZapretOwnedDriver -Root '{}'",
                svc_ctrl.display(),
                r.display()
            );
            let _ = hidden_powershell()
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    Ok("Zapret остановлен.".to_string())
}

fn is_service_running(name: &str) -> bool {
    let Ok(out) = hidden_cmd("sc")
        .args(["query", name])
        .stdin(Stdio::null())
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.contains("RUNNING")
}

fn hidden_cmd(prog: &str) -> Command {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut c = Command::new(prog);
    #[cfg(target_os = "windows")]
    c.creation_flags(0x08000000);
    c
}

fn hidden_powershell() -> Command {
    hidden_cmd("powershell.exe")
}
