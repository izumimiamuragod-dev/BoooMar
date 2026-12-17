use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::process::SystemSnapshot;

#[derive(Debug, Clone)]
pub struct ZapretStatus {
    pub root_dir: Option<PathBuf>,
    pub is_running: bool,
    pub pid: Option<u32>,
    pub service_running: bool,
    pub active_preset: Option<String>,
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
    // Fallback: scan C:\Games\My for any folder starting with "zapret"
    if let Ok(entries) = fs::read_dir(r"C:\Games\My") {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.to_ascii_lowercase().starts_with("zapret"))
                        .unwrap_or(false)
            })
            .collect();
        dirs.sort();
        if let Some(last) = dirs.pop() {
            return Some(last);
        }
    }
    None
}

pub fn query_zapret_status(snap: &SystemSnapshot) -> ZapretStatus {
    let root_dir = find_zapret_dir();
    let mut pid = None;

    for (p, proc_) in snap.sys.processes() {
        let name = proc_.name().to_string_lossy().to_ascii_lowercase();
        if name == "winws2.exe" || name == "winws.exe" {
            pid = Some(p.as_u32());
            break;
        }
    }

    let service_running = is_service_running("winws2");
    let presets = root_dir
        .as_deref()
        .map(list_presets)
        .unwrap_or_default();
    let active_preset = if pid.is_some() {
        root_dir.as_deref().and_then(detect_active_preset)
    } else {
        None
    };

    ZapretStatus {
        root_dir,
        is_running: pid.is_some() || service_running,
        pid,
        service_running,
        active_preset,
        presets,
    }
}

fn list_presets(root: &Path) -> Vec<String> {
    let presets_dir = root.join("presets");
    let mut list = Vec::new();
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
    list.sort_by(|a, b| {
        // Put general & NEXT presets near the top
        let score = |s: &str| match s {
            "general" => 0,
            "NEXT BALANCED" => 1,
            "NEXT SAFE" => 2,
            _ => 3,
        };
        score(a).cmp(&score(b)).then_with(|| a.cmp(b))
    });
    list
}

fn detect_active_preset(root: &Path) -> Option<String> {
    // Check most recently modified runtime\manual-*.txt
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

pub fn start_zapret_preset(root: &Path, preset: &str) -> Result<String, String> {
    let script = root.join("utils").join("run-preset.ps1");
    if !script.exists() {
        return Err("Не найден utils\\run-preset.ps1".to_string());
    }

    let mut cmd = hidden_powershell();
    cmd.arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(&script)
        .arg("-Preset")
        .arg(preset)
        .arg("-CloseDelaySeconds")
        .arg("0");

    let output = cmd.output().map_err(|e| format!("Ошибка запуска: {}", e))?;
    if output.status.success() {
        Ok(format!("Zapret запущен ({})", preset))
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        let msg = if !err.trim().is_empty() {
            err.trim().to_string()
        } else {
            out.lines().last().unwrap_or("Неизвестная ошибка").to_string()
        };
        Err(format!("Не удалось запустить Zapret: {}", msg))
    }
}

pub fn stop_zapret(root: Option<&Path>) -> Result<String, String> {
    // 1. Stop winws2 service if present
    let _ = hidden_cmd("sc").args(["stop", "winws2"]).output();

    // 2. Kill winws2.exe and winws.exe
    let _ = hidden_cmd("taskkill")
        .args(["/F", "/IM", "winws2.exe"])
        .output();
    let _ = hidden_cmd("taskkill")
        .args(["/F", "/IM", "winws.exe"])
        .output();

    // 3. Stop WinDivert driver cleanly if Zapret root is known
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
                .output();
        }
    }

    Ok("Zapret остановлен.".to_string())
}

fn is_service_running(name: &str) -> bool {
    let Ok(out) = hidden_cmd("sc").args(["query", name]).output() else {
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
