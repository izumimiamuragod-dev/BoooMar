use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::process::hidden_command;

#[derive(Debug, Clone)]
pub struct ExtrasConfig {
    pub hotkey_enabled: bool,
    pub hotkey: String,
    pub notifications_enabled: bool,
    pub daemon_autostart: bool,
    pub cooldown_ms: u64,
    pub zapret_last_preset: Option<String>,
    pub zapret_saved_bat: Option<String>,
    pub zapret_dir: Option<String>,
    pub incy_exe: Option<String>,
    pub tgws_exe: Option<String>,
    path: PathBuf,
    last_mtime: Option<SystemTime>,
}

impl Default for ExtrasConfig {
    fn default() -> Self {
        Self {
            hotkey_enabled: true,
            hotkey: "Ctrl+N".to_string(),
            notifications_enabled: true,
            daemon_autostart: true,
            cooldown_ms: 2000,
            zapret_last_preset: None,
            zapret_saved_bat: None,
            zapret_dir: None,
            incy_exe: None,
            tgws_exe: None,
            path: config_path(),
            last_mtime: None,
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("BoooMar")
    } else {
        PathBuf::from(".")
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("extras_config.json")
}

impl ExtrasConfig {
    pub fn load() -> Self {
        let path = config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            let mut cfg = Self::parse(&raw, path.clone());
            cfg.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
            cfg
        } else {
            let mut cfg = Self::default();
            let _ = cfg.save();
            cfg
        }
    }

    pub fn reload_if_changed(&mut self) -> bool {
        let mtime = fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if mtime.is_some() && mtime != self.last_mtime {
            if let Ok(raw) = fs::read_to_string(&self.path) {
                let mut fresh = Self::parse(&raw, self.path.clone());
                fresh.last_mtime = mtime;
                *self = fresh;
                return true;
            }
        }
        false
    }

    fn parse(raw: &str, path: PathBuf) -> Self {
        let mut cfg = Self::default();
        cfg.path = path;
        if let Some(b) = json_bool(raw, "hotkey_enabled") {
            cfg.hotkey_enabled = b;
        }
        if let Some(s) = json_str(raw, "hotkey") {
            if !s.trim().is_empty() {
                cfg.hotkey = s.trim().to_string();
            }
        }
        if let Some(b) = json_bool(raw, "notifications_enabled") {
            cfg.notifications_enabled = b;
        }
        if let Some(b) = json_bool(raw, "daemon_autostart") {
            cfg.daemon_autostart = b;
        }
        if let Some(n) = json_u64(raw, "cooldown_ms") {
            cfg.cooldown_ms = n.clamp(500, 15000);
        }
        cfg.zapret_last_preset = json_str(raw, "zapret_last_preset").filter(|s| !s.is_empty());
        cfg.zapret_saved_bat = json_str(raw, "zapret_saved_bat").filter(|s| !s.is_empty());
        cfg.zapret_dir = json_str(raw, "zapret_dir").filter(|s| !s.is_empty());
        cfg.incy_exe = json_str(raw, "incy_exe").filter(|s| !s.is_empty());
        cfg.tgws_exe = json_str(raw, "tgws_exe").filter(|s| !s.is_empty());
        cfg
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let opt_s = |o: &Option<String>| match o {
            Some(s) => format!("\"{}\"", escape_json(s)),
            None => "null".to_string(),
        };
        let body = format!(
            "{{\n  \"hotkey_enabled\": {},\n  \"hotkey\": \"{}\",\n  \"notifications_enabled\": {},\n  \"daemon_autostart\": {},\n  \"cooldown_ms\": {},\n  \"zapret_last_preset\": {},\n  \"zapret_saved_bat\": {},\n  \"zapret_dir\": {},\n  \"incy_exe\": {},\n  \"tgws_exe\": {}\n}}\n",
            self.hotkey_enabled,
            escape_json(&self.hotkey),
            self.notifications_enabled,
            self.daemon_autostart,
            self.cooldown_ms,
            opt_s(&self.zapret_last_preset),
            opt_s(&self.zapret_saved_bat),
            opt_s(&self.zapret_dir),
            opt_s(&self.incy_exe),
            opt_s(&self.tgws_exe),
        );
        fs::write(&self.path, body)?;
        self.last_mtime = fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        Ok(())
    }

    pub fn open_in_editor(&mut self) {
        let _ = self.save();
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("notepad.exe").arg(&self.path).spawn();
        }
    }
}

fn escape_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn json_str(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = raw.find(&needle)?;
    let rest = &raw[idx + needle.len()..];
    let after = rest[rest.find(':')? + 1..].trim_start();
    if after.starts_with("null") {
        return None;
    }
    let stripped = after.strip_prefix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for ch in stripped.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn json_bool(raw: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{}\"", key);
    let idx = raw.find(&needle)?;
    let rest = &raw[idx + needle.len()..];
    let after = rest[rest.find(':')? + 1..].trim_start();
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn json_u64(raw: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{}\"", key);
    let idx = raw.find(&needle)?;
    let rest = &raw[idx + needle.len()..];
    let after = rest[rest.find(':')? + 1..].trim_start();
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

// ── Background Global Hotkey Listener & Daemon Autostart ────────────────────

pub struct SharedHotkeyState {
    pub enabled: AtomicBool,
    pub spec: Mutex<String>,
}

impl SharedHotkeyState {
    pub fn from_config(cfg: &ExtrasConfig) -> Arc<Self> {
        Arc::new(Self {
            enabled: AtomicBool::new(cfg.hotkey_enabled),
            spec: Mutex::new(cfg.hotkey.clone()),
        })
    }

    pub fn update(&self, cfg: &ExtrasConfig) {
        self.enabled.store(cfg.hotkey_enabled, Ordering::Relaxed);
        if let Ok(mut s) = self.spec.lock() {
            *s = cfg.hotkey.clone();
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct HotkeyCombo {
    ctrl: bool,
    alt: bool,
    shift: bool,
    vk: i32,
}

fn parse_hotkey(spec: &str) -> Option<HotkeyCombo> {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut vk: Option<i32> = None;

    for part in spec.split('+').map(|s| s.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            s if s.len() == 1 => {
                let b = s.as_bytes()[0];
                if b.is_ascii_alphabetic() {
                    vk = Some(b.to_ascii_uppercase() as i32);
                } else if b.is_ascii_digit() {
                    vk = Some(b as i32);
                }
            }
            s if s.starts_with('f') => {
                if let Ok(n) = s[1..].parse::<i32>() {
                    if (1..=12).contains(&n) {
                        vk = Some(0x70 + n - 1);
                    }
                }
            }
            _ => {}
        }
    }
    vk.map(|v| HotkeyCombo {
        ctrl,
        alt,
        shift,
        vk: v,
    })
}

pub fn spawn_hotkey_listener(shared: Arc<SharedHotkeyState>) -> Receiver<()> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        #[cfg(target_os = "windows")]
        {
            #[link(name = "user32")]
            extern "system" {
                fn GetAsyncKeyState(v_key: i32) -> i16;
            }
            const VK_CONTROL: i32 = 0x11;
            const VK_MENU: i32 = 0x12;
            const VK_SHIFT: i32 = 0x10;

            let mut was_down = false;
            loop {
                std::thread::sleep(Duration::from_millis(35));
                if !shared.enabled.load(Ordering::Relaxed) {
                    was_down = false;
                    continue;
                }
                let spec = shared
                    .spec
                    .lock()
                    .map(|s| s.clone())
                    .unwrap_or_else(|_| "Ctrl+N".to_string());
                let Some(combo) = parse_hotkey(&spec) else {
                    continue;
                };

                let down = unsafe {
                    let key_ok = (GetAsyncKeyState(combo.vk) as u16 & 0x8000) != 0;
                    let c_ok = !combo.ctrl || (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                    let a_ok = !combo.alt || (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0;
                    let s_ok = !combo.shift || (GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000) != 0;
                    key_ok && c_ok && a_ok && s_ok
                };

                if down && !was_down && tx.send(()).is_err() {
                    break;
                }
                was_down = down;
            }
        }
    });
    rx
}

#[cfg(target_os = "windows")]
pub fn is_daemon_running() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenMutexW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> isize;
        fn CloseHandle(h: isize) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x00100000;
    let name: Vec<u16> = "Local\\BoooMarHotkeyDaemon\0".encode_utf16().collect();
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if h != 0 {
            CloseHandle(h);
            true
        } else {
            false
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_daemon_running() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn acquire_daemon_mutex() -> Option<isize> {
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *mut std::ffi::c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h: isize) -> i32;
    }
    const ERROR_ALREADY_EXISTS: u32 = 183;
    let name: Vec<u16> = "Local\\BoooMarHotkeyDaemon\0".encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr());
        if h == 0 {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return None;
        }
        Some(h)
    }
}

#[cfg(not(target_os = "windows"))]
pub fn acquire_daemon_mutex() -> Option<isize> {
    Some(1)
}

pub fn ensure_daemon_autostart(enabled: bool) -> Result<String, String> {
    let Ok(exe) = std::env::current_exe() else {
        return Err("Не удалось определить путь к BoooMar.exe".to_string());
    };
    let startup_vbs = std::env::var("APPDATA").ok().map(|a| {
        PathBuf::from(a)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("booomar_hotkey_daemon.vbs")
    });

    if !enabled {
        let _ = hidden_command("schtasks")
            .args(["/Delete", "/TN", "BoooMarHotkeyDaemon", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Some(p) = startup_vbs {
            let _ = fs::remove_file(p);
        }
        return Ok("Автозапуск службы хоткея отключён.".to_string());
    }

    let tr = format!("\"{}\" --hotkey-daemon", exe.display());
    let schtasks_ok = hidden_command("schtasks")
        .args([
            "/Create",
            "/TN",
            "BoooMarHotkeyDaemon",
            "/TR",
            &tr,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !schtasks_ok {
        if let Some(vbs_path) = startup_vbs {
            let vbs = format!(
                "Set WshShell = CreateObject(\"WScript.Shell\")\r\nWshShell.Run \"\"\"{}\"\" --hotkey-daemon\", 0, False\r\n",
                exe.display()
            );
            let _ = fs::write(&vbs_path, vbs.as_bytes());
        }
    }

    if !is_daemon_running() {
        spawn_daemon_detached(&exe);
    }

    if schtasks_ok {
        Ok("Служба хоткея добавлена в автозагрузку (Планировщик задач) и запущена.".to_string())
    } else {
        Ok("Служба хоткея добавлена в автозагрузку (Startup VBS) и запущена.".to_string())
    }
}

pub fn spawn_daemon_detached(exe: &Path) {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new(exe);
    cmd.arg("--hotkey-daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000 | 0x00000008);
    let _ = cmd.spawn();
}

pub fn show_windows_toast(title: &str, body: &str) {
    let t = title.replace('\'', "''").replace('<', "").replace('>', "");
    let b = body.replace('\'', "''").replace('<', "").replace('>', "");
    let ps = format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
         $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
         $text = $xml.GetElementsByTagName('text'); \
         $text.Item(0).AppendChild($xml.CreateTextNode('{t}')) > $null; \
         $text.Item(1).AppendChild($xml.CreateTextNode('{b}')) > $null; \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe').Show($toast)"
    );
    std::thread::spawn(move || {
        let _ = hidden_command("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveredExtras {
    pub zapret_dirs: Vec<PathBuf>,
    pub vpn_exes: Vec<(String, PathBuf)>,
    pub tgws_exes: Vec<PathBuf>,
}

fn candidate_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(shared) = crate::extras::shared_apps_dir() {
        roots.push(shared);
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(&profile);
        roots.push(p.join("Desktop"));
        roots.push(p.join("Downloads"));
        roots.push(p.join("Documents"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs"));
    }
    for letter in b'C'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        let rp = PathBuf::from(&root);
        if rp.exists() {
            for sub in [
                "Games",
                "Games\\My",
                "Program Files",
                "Program Files (x86)",
                "Tools",
                "Soft",
                "Apps",
                "VPN",
                "Zapret",
                "Proxy",
                "Bypass",
            ] {
                let sp = rp.join(sub);
                if sp.exists() {
                    roots.push(sp);
                }
            }
        }
    }
    roots
}

fn should_skip_dir(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "windows"
            | "node_modules"
            | ".git"
            | "target"
            | "$recycle.bin"
            | "system volume information"
            | "winsxs"
            | "temp"
            | "cache"
            | "packages"
            | "vendor"
            | "steamapps"
    )
}

pub fn run_full_pc_scan() -> DiscoveredExtras {
    let mut found = DiscoveredExtras::default();
    let roots = candidate_search_roots();
    for root in roots {
        scan_dir_recursive(&root, 0, 3, &mut found);
    }
    found.zapret_dirs.sort();
    found.zapret_dirs.dedup();
    found.tgws_exes.sort();
    found.tgws_exes.dedup();
    found.vpn_exes.sort_by(|a, b| a.1.cmp(&b.1));
    found.vpn_exes.dedup_by(|a, b| a.1 == b.1);
    found
}

fn scan_dir_recursive(dir: &Path, depth: usize, max_depth: usize, found: &mut DiscoveredExtras) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    let dir_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let is_zapret_dir = dir_name.contains("zapret")
        || dir_name.contains("goodbyedpi")
        || dir.join("winws2.exe").exists()
        || dir.join("winws.exe").exists()
        || dir.join("bin").join("winws2.exe").exists()
        || dir.join("bin").join("winws.exe").exists();

    if is_zapret_dir
        && (dir.join("presets").exists()
            || dir.join("utils").join("run-preset.ps1").exists()
            || dir.join("service.bat").exists()
            || has_bat_file(dir))
    {
        found.zapret_dirs.push(dir.to_path_buf());
    }

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name_l = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !should_skip_dir(&name_l) {
                scan_dir_recursive(&path, depth + 1, max_depth, found);
            }
        } else if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
            let fl = fname.to_ascii_lowercase();
            if !fl.ends_with(".exe") {
                continue;
            }
            if fl.contains("tgwsproxy") || fl == "tgwsmar.exe" {
                found.tgws_exes.push(path);
            } else if fl == "incy.exe" {
                found.vpn_exes.push(("INCY VPN".to_string(), path));
            } else if fl == "amneziavpn.exe" {
                found.vpn_exes.push(("AmneziaVPN".to_string(), path));
            } else if fl == "v2rayn.exe" {
                found.vpn_exes.push(("v2rayN".to_string(), path));
            } else if fl == "nekoray.exe" || fl == "nekobox.exe" {
                found.vpn_exes.push(("NekoRay".to_string(), path));
            } else if fl == "hiddify.exe" {
                found.vpn_exes.push(("Hiddify".to_string(), path));
            } else if fl == "happ.exe" {
                found.vpn_exes.push(("Happ".to_string(), path));
            } else if fl == "clash-verge.exe" || fl == "clash for windows.exe" {
                found.vpn_exes.push(("Clash".to_string(), path));
            } else if fl == "wireguard.exe" {
                found.vpn_exes.push(("WireGuard".to_string(), path));
            }
        }
    }
}

fn has_bat_file(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.path()
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("bat"))
            .unwrap_or(false)
    })
}

pub fn quick_find_zapret() -> Option<PathBuf> {
    let cfg = ExtrasConfig::load();
    if let Some(cached) = cfg.zapret_dir {
        let p = PathBuf::from(cached);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn quick_find_incy() -> Option<PathBuf> {
    let cfg = ExtrasConfig::load();
    if let Some(cached) = cfg.incy_exe {
        let p = PathBuf::from(cached);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn quick_find_tgws() -> Option<PathBuf> {
    let cfg = ExtrasConfig::load();
    if let Some(cached) = cfg.tgws_exe {
        let p = PathBuf::from(cached);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn save_zapret_quick_bat(root: &Path, preset_or_bat: &str) -> Option<PathBuf> {
    let quick_path = config_dir().join("booomar_zapret_quick.bat");
    let _ = fs::create_dir_all(config_dir());
    let content = if preset_or_bat.to_ascii_lowercase().ends_with(".bat") {
        format!(
            "@echo off\r\ncd /d \"{}\"\r\ncall \"{}\"\r\n",
            root.display(),
            root.join(preset_or_bat).display()
        )
    } else {
        format!(
            "@echo off\r\ncd /d \"{}\"\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\" -Preset \"{}\" -CloseDelaySeconds 0\r\n",
            root.display(),
            root.join("utils").join("run-preset.ps1").display(),
            preset_or_bat
        )
    };
    fs::write(&quick_path, content).ok()?;
    Some(quick_path)
}
