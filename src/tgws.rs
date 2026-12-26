use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::extras::shared_apps_dir;
use crate::process::SystemSnapshot;

#[derive(Debug, Clone)]
pub struct TgWsConfig {
    pub host: String,
    pub port: u16,
    pub secret: String,
    pub cfproxy: bool,
    pub autostart: bool,
}

#[derive(Debug, Clone)]
pub struct TgWsStatus {
    pub exe_path: Option<PathBuf>,
    pub is_running: bool,
    pub pid: Option<u32>,
    pub port_open: bool,
    pub config: Option<TgWsConfig>,
}

pub fn find_tgws_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(shared) = shared_apps_dir() {
        candidates.push(shared.join("TgWsProxy").join("TgWsProxy_windows.exe"));
    }
    candidates.push(PathBuf::from(r"C:\Games\TgWsProxy_windows.exe"));
    if let Ok(profile) = std::env::var("USERPROFILE") {
        candidates.push(
            PathBuf::from(profile)
                .join("Downloads")
                .join("TgWsProxy_windows.exe"),
        );
    }

    if let Some(p) = crate::extras_cfg::quick_find_tgws() {
        return Some(p);
    }
    candidates.into_iter().find(|p| p.exists())
}

pub fn config_dir() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    Some(PathBuf::from(appdata).join("TgWsProxy"))
}

pub fn query_tgws_status(snap: &SystemSnapshot) -> TgWsStatus {
    let exe_path = find_tgws_exe();
    let mut pid = None;

    for (p, proc_) in snap.sys.processes() {
        let name = proc_.name().to_string_lossy().to_ascii_lowercase();
        if name == "tgwsproxy_windows.exe" || name == "tgwsproxy.exe" {
            pid = Some(p.as_u32());
            break;
        }
    }

    let config = load_tgws_config();
    let (host, port) = config
        .as_ref()
        .map(|c| (c.host.as_str(), c.port))
        .unwrap_or(("127.0.0.1", 1443));

    let port_open = if pid.is_some() {
        check_tcp_local(host, port)
    } else {
        false
    };

    TgWsStatus {
        exe_path,
        is_running: pid.is_some(),
        pid,
        port_open,
        config,
    }
}

fn load_tgws_config() -> Option<TgWsConfig> {
    let path = config_dir()?.join("config.json");
    let raw = fs::read_to_string(path).ok()?;

    let host = extract_json_str(&raw, "host").unwrap_or_else(|| "127.0.0.1".to_string());
    let port = extract_json_u16(&raw, "port").unwrap_or(1443);
    let secret = extract_json_str(&raw, "secret").unwrap_or_default();
    let cfproxy = extract_json_bool(&raw, "cfproxy").unwrap_or(false);
    let autostart = extract_json_bool(&raw, "autostart").unwrap_or(false);

    Some(TgWsConfig {
        host,
        port,
        secret,
        cfproxy,
        autostart,
    })
}

fn extract_json_str(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = raw.find(&needle)?;
    let rest = &raw[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    let stripped = after_colon.strip_prefix('"')?;
    let end = stripped.find('"')?;
    Some(stripped[..end].to_string())
}

fn extract_json_u16(raw: &str, key: &str) -> Option<u16> {
    let needle = format!("\"{}\"", key);
    let idx = raw.find(&needle)?;
    let rest = &raw[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    let digits: String = after_colon
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn extract_json_bool(raw: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{}\"", key);
    let idx = raw.find(&needle)?;
    let rest = &raw[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    if after_colon.starts_with("true") {
        Some(true)
    } else if after_colon.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn check_tcp_local(host: &str, port: u16) -> bool {
    let Ok(addr) = format!("{}:{}", host, port).parse::<SocketAddr>() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

pub fn start_tgws(exe_path: &std::path::Path) -> Result<String, String> {
    Command::new(exe_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Не удалось запустить TgWsProxy: {}", e))?;
    Ok("TgWsProxy запущен.".to_string())
}

pub fn stop_tgws() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    for target in ["TgWsProxy_windows.exe", "TgWsProxy.exe"] {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/IM", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x08000000);
        let _ = cmd.status();
    }
    Ok("TgWsProxy остановлен.".to_string())
}

pub fn build_tg_proxy_link(cfg: &TgWsConfig) -> Option<String> {
    if cfg.secret.is_empty() {
        return None;
    }
    Some(format!(
        "tg://proxy?server={}&port={}&secret={}",
        cfg.host, cfg.port, cfg.secret
    ))
}

/// Find the real Telegram / AyuGram executable currently installed or running on the PC.
pub fn find_telegram_exe(snap: &SystemSnapshot) -> Option<PathBuf> {
    for proc_ in snap.sys.processes().values() {
        let name = proc_.name().to_string_lossy().to_ascii_lowercase();
        if name == "telegram.exe" || name == "ayugram.exe" {
            if let Some(exe) = proc_.exe() {
                if exe.exists() {
                    return Some(exe.to_path_buf());
                }
            }
        }
    }

    // Query Windows `tg://` protocol handler from registry
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("reg");
        cmd.args(["query", r"HKCR\tg\shell\open\command", "/ve"])
            .stdin(Stdio::null())
            .creation_flags(0x08000000);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(first_q) = text.find('"') {
                    if let Some(second_q) = text[first_q + 1..].find('"') {
                        let p = PathBuf::from(&text[first_q + 1..first_q + 1 + second_q]);
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }

    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata)
            .join("Telegram Desktop")
            .join("Telegram.exe");
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        for sub in ["Telegram Desktop\\Telegram.exe", "AyuGram Desktop\\AyuGram.exe"] {
            let p = PathBuf::from(&local).join(sub);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

pub fn open_proxy_in_telegram(snap: &SystemSnapshot, link: &str) -> Result<String, String> {
    let exe = find_telegram_exe(snap).ok_or_else(|| {
        "Telegram не найден на ПК (проверь установку Telegram Desktop).".to_string()
    })?;
    Command::new(&exe)
        .args(["--", link])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Не удалось открыть Telegram: {}", e))?;
    Ok(format!("Прокси передан в {}.", exe.file_name().and_then(|n| n.to_str()).unwrap_or("Telegram")))
}
