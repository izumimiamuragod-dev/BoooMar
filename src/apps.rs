use std::path::Path;

/// High-level category for grouping and preset filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AppCategory {
    Discord,
    Steam,
    Browser,
    Launcher,
    Media,
    Chat,
    Overlay,
    Wallpaper,
    Dev,
    Network,
    Other,
}

impl AppCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Discord => "Discord",
            Self::Steam => "Steam",
            Self::Browser => "Браузер",
            Self::Launcher => "Лаунчер",
            Self::Media => "Медиа",
            Self::Chat => "Мессенджер",
            Self::Overlay => "Оверлей/Запись",
            Self::Wallpaper => "Обои/Виджет",
            Self::Dev => "Разработка",
            Self::Network => "VPN/Прокси",
            Self::Other => "Прочее",
        }
    }
}

/// Metadata resolved for a raw Windows process name.
#[derive(Debug, Clone)]
pub struct AppIdentity {
    pub group_key: String,
    pub display_name: String,
    pub category: AppCategory,
}

/// Processes that must NEVER be terminated or shown in the killable list.
const PROTECTED_SYSTEM_EXACT: &[&str] = &[
    "system",
    "registry",
    "idle",
    "memory compression",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "svchost",
    "dwm",
    "explorer",
    "taskmgr",
    "conhost",
    "cmd",
    "powershell",
    "pwsh",
    "windowsterminal",
    "openconsole",
    "fontdrvhost",
    "sihost",
    "ctfmon",
    "taskhostw",
    "runtimebroker",
    "searchhost",
    "searchindexer",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "textinputhost",
    "applicationframehost",
    "systemsettings",
    "securityhealthservice",
    "securityhealthsystray",
    "msmpeng",
    "nissrv",
    "audiodg",
    "spoolsv",
    "wmiprvse",
    "dllhost",
    "rundll32",
    "msiexec",
    "smartscreen",
    "widgetservice",
    "widgets",
    "lockapp",
    "useroobebroker",
    "aggregatorhost",
    "wudfhost",
    "dashost",
    "wlanext",
    "unsecapp",
    "booomar",
    "tiworker",
    "trustedinstaller",
    "mousocoreworker",
    "sppsvc",
    "uhssvc",
    "backgroundtaskhost",
    "compattelrunner",
    "phoneexperiencehost",
    "gamebar",
    "gamebarpresencewriter",
    // GPU / Audio / Peripherals drivers & anti-cheat
    "nvcontainer",
    "nvdisplay.container",
    "nvidia share",
    "nvtelemetrycontainer",
    "nvidia broadcast",
    "nvbroadcast",
    "realtek",
    "rtkauduservice64",
    "ravcpl64",
    "vgc",
    "vgtray",
    "beservice",
    "easyanticheat",
    "easyanticheat_eos",
];

/// Returns true if the process belongs to Windows core, drivers, or BoooMar itself.
pub fn is_system_protected(raw_name: &str, exe_path: Option<&Path>) -> bool {
    let stem = normalize_stem(raw_name);
    if stem.is_empty() {
        return true;
    }

    if PROTECTED_SYSTEM_EXACT.iter().any(|&p| stem == p) {
        return true;
    }

    if let Some(path) = exe_path {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        if lower.starts_with("c:\\windows\\")
            || lower.contains("\\windowsapps\\microsoft.")
            || lower.contains("\\microsoft\\windows defender\\")
        {
            return true;
        }
    }

    false
}

/// System/shell processes that spawn independent user apps and must NOT pass
/// their identity down to child processes (e.g. `explorer.exe` -> `mpv.exe`).
pub fn is_shell_boundary(raw_name: &str) -> bool {
    let stem = normalize_stem(raw_name);
    matches!(
        stem.as_str(),
        "explorer"
            | "svchost"
            | "services"
            | "cmd"
            | "powershell"
            | "pwsh"
            | "windowsterminal"
            | "openconsole"
            | "conhost"
            | "runtimebroker"
            | "taskhostw"
            | "sihost"
            | "wininit"
            | "userinit"
            | "dllhost"
            | "wmiprvse"
            | "searchhost"
            | "startmenuexperiencehost"
    )
}

/// Strip `.exe` suffix and lowercase (including Cyrillic) for reliable matching.
pub fn normalize_stem(raw_name: &str) -> String {
    let trimmed = raw_name.trim();
    let without_ext = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    without_ext.to_lowercase()
}

/// Map a raw process name to a human-friendly grouped app identity.
pub fn identify_app(raw_name: &str) -> AppIdentity {
    let stem = normalize_stem(raw_name);

    // Exact / prefix / family mappings
    let (group_key, display_name, category) = match stem.as_str() {
        // Discord variants (including DiscordDevelopment / Phoenix, PTB, Canary, Vesktop)
        "discord" => ("discord", "Discord", AppCategory::Discord),
        "discorddevelopment" => ("discord", "Discord (Development)", AppCategory::Discord),
        "discordptb" => ("discord", "Discord (PTB)", AppCategory::Discord),
        "discordcanary" => ("discord", "Discord (Canary)", AppCategory::Discord),
        "vesktop" | "vencorddesktop" | "armcord" => ("discord", "Discord (Custom)", AppCategory::Discord),

        // Steam
        "steam" | "steamwebhelper" | "steamservice" | "gameoverlayui" => {
            ("steam", "Steam", AppCategory::Steam)
        }

        // Browsers
        "msedge" | "msedgewebview2" => ("msedge", "Microsoft Edge", AppCategory::Browser),
        "chrome" => ("chrome", "Google Chrome", AppCategory::Browser),
        "firefox" => ("firefox", "Mozilla Firefox", AppCategory::Browser),
        "opera" | "opera_gx" => ("opera", "Opera", AppCategory::Browser),
        "browser" | "yandex" => ("yandex_browser", "Яндекс Браузер", AppCategory::Browser),
        "brave" => ("brave", "Brave Browser", AppCategory::Browser),
        "vivaldi" => ("vivaldi", "Vivaldi", AppCategory::Browser),

        // Launchers
        "epicgameslauncher" | "epicwebhelper" => ("epic", "Epic Games", AppCategory::Launcher),
        "battle.net" | "agent" => ("battlenet", "Battle.net", AppCategory::Launcher),
        "upc" | "ubisoftconnect" => ("ubisoft", "Ubisoft Connect", AppCategory::Launcher),
        "eadesktop" | "eabackgroundservice" => ("ea", "EA App", AppCategory::Launcher),
        "riotclientservices" | "riotclientux" => ("riot", "Riot Client", AppCategory::Launcher),
        "millida launcher" | "millida" => ("millida", "Millida Launcher", AppCategory::Launcher),

        // Media & Music
        "яндекс музыка" | "yandexmusic" => ("yandex_music", "Яндекс Музыка", AppCategory::Media),
        "spotify" => ("spotify", "Spotify", AppCategory::Media),
        "mpv" => ("mpv", "MPV Player", AppCategory::Media),
        "vlc" => ("vlc", "VLC Media Player", AppCategory::Media),
        "aimp" => ("aimp", "AIMP", AppCategory::Media),

        // Messengers
        "telegram" => ("telegram", "Telegram", AppCategory::Chat),
        "ayugram" => ("ayugram", "AyuGram", AppCategory::Chat),
        "whatsapp" => ("whatsapp", "WhatsApp", AppCategory::Chat),

        // Overlays / Recording / Streaming
        "obs64" | "obs32" => ("obs", "OBS Studio", AppCategory::Overlay),
        "medal" | "medalencoder" => ("medal", "Medal.tv", AppCategory::Overlay),
        "overwolf" | "overwolfbrowser" => ("overwolf", "Overwolf", AppCategory::Overlay),
        "wallpaper32" | "wallpaper64" => ("wallpaper_engine", "Wallpaper Engine", AppCategory::Wallpaper),

        // Desktop toys & wallpapers
        "lively" | "lively.watchdog" | "lively.cef" => {
            ("lively", "Lively Wallpaper", AppCategory::Wallpaper)
        }
        "bongocat" => ("bongocat", "BongoCat", AppCategory::Wallpaper),

        // VPN / Proxy / Bypass
        "tgwsproxy_windows" | "tgwsproxy" => ("tgwsproxy", "TgWsProxy", AppCategory::Network),
        "winws" | "winws2" | "zapret" | "goodbyedpi" => {
            ("zapret", "Zapret", AppCategory::Network)
        }
        "amnezia" | "amneziavpn" => ("amnezia", "AmneziaVPN", AppCategory::Network),
        "v2rayn" | "nekoray" | "clash" | "sing-box" | "xray" => {
            ("proxy_client", "Proxy Client", AppCategory::Network)
        }
        "incy" | "incy-worker" => ("incy", "INCY VPN", AppCategory::Network),

        // Dev / IDE
        "antigravity" | "language_server" => ("antigravity", "Antigravity IDE", AppCategory::Dev),
        "code" => ("vscode", "VS Code", AppCategory::Dev),
        "cursor" => ("cursor", "Cursor IDE", AppCategory::Dev),
        "node" => ("node", "Node.js", AppCategory::Dev),
        "cargo" | "rustc" | "rust-analyzer" => ("rust_dev", "Rust Toolchain", AppCategory::Dev),

        // Misc known tools
        "qbittorrent" => ("qbittorrent", "qBittorrent", AppCategory::Other),
        "aida64" => ("aida64", "AIDA64", AppCategory::Other),
        "icons" => ("icons", "Desktop Icons", AppCategory::Other),

        _ => {
            // Clean up unknown process name for display
            let clean = raw_name
                .strip_suffix(".exe")
                .or_else(|| raw_name.strip_suffix(".EXE"))
                .unwrap_or(raw_name);
            return AppIdentity {
                group_key: stem,
                display_name: clean.to_string(),
                category: AppCategory::Other,
            };
        }
    };

    AppIdentity {
        group_key: group_key.to_string(),
        display_name: display_name.to_string(),
        category,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_discord_development_and_steam() {
        let disc = identify_app("DiscordDevelopment.exe");
        assert_eq!(disc.group_key, "discord");
        assert_eq!(disc.category, AppCategory::Discord);
        assert_eq!(disc.display_name, "Discord (Development)");

        let steam = identify_app("steamwebhelper.exe");
        assert_eq!(steam.group_key, "steam");
        assert_eq!(steam.category, AppCategory::Steam);
    }

    #[test]
    fn protects_critical_windows_and_self() {
        assert!(is_system_protected("csrss.exe", None));
        assert!(is_system_protected("svchost.exe", None));
        assert!(is_system_protected("BoooMar.exe", None));
        assert!(is_system_protected(
            "custom.exe",
            Some(Path::new(r"C:\Windows\System32\custom.exe"))
        ));
        assert!(!is_system_protected(
            "DiscordDevelopment.exe",
            Some(Path::new(r"C:\Games\My\DiscordPhoenix\DiscordDevelopment.exe"))
        ));
    }
}
