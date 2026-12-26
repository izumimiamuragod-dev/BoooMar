use std::path::Path;

/// High-level category for grouping, readable descriptions, and preset filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AppCategory {
    Discord,
    Steam,
    Game,
    Browser,
    Launcher,
    Media,
    Chat,
    Overlay,
    Wallpaper,
    Dev,
    Network,
    Utility,
    Other,
}

impl AppCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Discord => "Discord",
            Self::Steam => "Steam",
            Self::Game => "Игра",
            Self::Browser => "Браузер",
            Self::Launcher => "Лаунчер",
            Self::Media => "Медиа",
            Self::Chat => "Мессенджер",
            Self::Overlay => "Запись/Оверлей",
            Self::Wallpaper => "Обои/Виджет",
            Self::Dev => "Разработка",
            Self::Network => "VPN/Прокси",
            Self::Utility => "Утилита",
            Self::Other => "Программа",
        }
    }
}

/// Metadata resolved for a raw Windows process name (and optional executable path).
#[derive(Debug, Clone)]
pub struct AppIdentity {
    pub group_key: String,
    pub display_name: String,
    pub category: AppCategory,
    pub description: String,
}

/// Processes that must NEVER be terminated or clutter the user's app list.
const PROTECTED_SYSTEM_EXACT: &[&str] = &[
    "system",
    "system idle process",
    "registry",
    "idle",
    "memory compression",
    "secure system",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "lsaiso",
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
    "searchprotocolhost",
    "searchfilterhost",
    "searchapp",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "textinputhost",
    "applicationframehost",
    "systemsettings",
    "systemsettingsbroker",
    "settingsynchost",
    "securityhealthservice",
    "securityhealthsystray",
    "msmpeng",
    "nissrv",
    "defenderaiplatformhost",
    "mpdefendercoreservice",
    "sgrmbroker",
    "audiodg",
    "spoolsv",
    "wmiprvse",
    "wmiapsrv",
    "dllhost",
    "rundll32",
    "msiexec",
    "smartscreen",
    "widgetservice",
    "widgets",
    "lockapp",
    "logonui",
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
    "usocoreworker",
    "backgroundtaskhost",
    "compattelrunner",
    "phoneexperiencehost",
    "gamebar",
    "gamebarpresencewriter",
    "gamingservices",
    "gamingservicesnet",
    "gameinputsvc",
    "tabtip",
    "werfault",
    "wermgr",
    "crashpad_handler",
    "chrome_crashpad_handler",
    "msedge_crashpad_handler",
    "sdxhelper",
    "officeclicktorun",
    "microsoftedgeupdate",
    "googleupdate",
    "braveupdate",
    "yandexupdate",
    "onedrivesetup",
    "crossdeviceservice",
    "crossdeviceresume",
    "dataexchangehost",
    "prevhost",
    "chxsmartscreen",
    "pickerhost",
    "consent",
    "slui",
    "vds",
    "vssvc",
    "wbengine",
    "ngciso",
    "bioiso",
    "nvcontainer",
    "nvdisplay.container",
    "nvidia share",
    "nvidia overlay",
    "nvtelemetrycontainer",
    "nvidia broadcast",
    "nvbroadcast",
    "nvsphelper64",
    "amdfendrsr",
    "atieclxx",
    "atiesrxx",
    "igfxem",
    "igfxhk",
    "igfxtray",
    "igfxcuiservice",
    "intelcphecisvc",
    "wmiregistrationservice",
    "realtek",
    "rtkauduservice64",
    "rtkuwp",
    "ravcpl64",
    "nahimicservice",
    "nahimic3",
    "nahimicsvc32",
    "nahimicsvc64",
    "msi_central_service",
    "msi_case_service",
    "msi.centralserver",
    "msi.terminalserver",
    "mystic_light_service",
    "lightkeeperservice",
    "ledkeeper2",
    "cc_engine_x64",
    "msi companion",
    "armourycrate.service",
    "armourycrate.usersessionhelper",
    "asussystemdiagnosis",
    "asusoptimization",
    "asuslinkremote",
    "lightingservice",
    "gcc",
    "gigabyteupdateservice",
    "corsair.service",
    "corsaircpuidservice",
    "razer game manager service",
    "razer_elevation_service",
    "rzsdkservice",
    "logi_lamparray_service",
    "vgc",
    "vgtray",
    "beservice",
    "bedaisy",
    "easyanticheat",
    "easyanticheat_eos",
    "faceitservice",
    "pbcl",
    "pnkbstra",
    "pnkbstrb",
];

pub fn is_system_protected(raw_name: &str, exe_path: Option<&Path>) -> bool {
    let stem = normalize_stem(raw_name);
    if stem.is_empty() {
        return true;
    }

    if PROTECTED_SYSTEM_EXACT.iter().any(|&p| stem == p) {
        return true;
    }

    if stem.ends_with("crashhandler")
        || stem.ends_with("crashhandler64")
        || stem.ends_with("crashpad_handler")
        || stem.starts_with("msi_")
        || stem.starts_with("msi.")
        || stem.starts_with("nahimic")
        || stem.starts_with("windowsdefender")
    {
        return true;
    }

    if let Some(path) = exe_path {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        if lower.starts_with("c:\\windows\\")
            || lower.contains("\\windowsapps\\microsoft.windows")
            || lower.contains("\\windowsapps\\microsoft.xboxgamingoverlay")
            || lower.contains("\\windowsapps\\microsoft.gamingservices")
            || lower.contains("\\windowsapps\\microsoft.desktopappinstaller")
            || lower.contains("\\windowsapps\\microsoft.screensketch")
            || lower.contains("\\microsoft\\windows defender\\")
            || lower.contains("\\msi\\msi center\\")
            || lower.contains("\\msi\\mystic light\\")
        {
            return true;
        }
    }

    false
}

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
            | "searchapp"
            | "startmenuexperiencehost"
            | "shellexperiencehost"
    )
}

pub fn is_standalone_known_app(raw_name: &str) -> bool {
    let stem = normalize_stem(raw_name);
    matches!(
        stem.as_str(),
        "telegram"
            | "ayugram"
            | "unigram"
            | "whatsapp"
            | "whatsapp.root"
            | "viber"
            | "skype"
            | "teams"
            | "ms-teams"
            | "zoom"
            | "slack"
            | "element"
            | "signal"
            | "max"
            | "discord"
            | "discorddevelopment"
            | "discordptb"
            | "discordcanary"
            | "vesktop"
            | "vencorddesktop"
            | "armcord"
            | "steam"
            | "epicgameslauncher"
            | "battle.net"
            | "upc"
            | "ubisoftconnect"
            | "eadesktop"
            | "riotclientservices"
            | "goggalaxy"
            | "playnite.desktopapp"
            | "vkplay"
            | "gamecenter"
            | "lgc"
            | "wgc"
            | "prismlauncher"
            | "modrinth"
            | "modrinth app"
            | "curseforge"
            | "tlauncher"
            | "millida"
            | "millida launcher"
            | "robloxplayerbeta"
            | "msedge"
            | "chrome"
            | "chromium"
            | "firefox"
            | "opera"
            | "opera_gx"
            | "browser"
            | "yandex"
            | "yandexbrowser"
            | "brave"
            | "vivaldi"
            | "arc"
            | "waterfox"
            | "librewolf"
            | "zen"
            | "floorp"
            | "thorium"
            | "comet"
            | "duckduckgo"
            | "tor"
            | "marbrow"
            | "obs64"
            | "obs32"
            | "streamlabs obs"
            | "spotify"
            | "яндекс музыка"
            | "yandexmusic"
            | "soundcloud"
            | "vlc"
            | "aimp"
            | "potplayermini64"
            | "potplayermini"
            | "foobar2000"
            | "musicbee"
            | "qbittorrent"
            | "utorrent"
            | "bittorrent"
            | "deluge"
            | "transmission-qt"
            | "fdm"
            | "idm"
            | "idman"
            | "code"
            | "cursor"
            | "windsurf"
            | "zed"
            | "subl"
            | "notepad++"
            | "notion"
            | "obsidian"
            | "figma"
            | "photoshop"
            | "afterfx"
            | "illustrator"
            | "blender"
            | "audacity"
            | "kdenlive"
            | "davinci resolve"
            | "resolve"
            | "fl64"
            | "fl"
            | "lively"
            | "wallpaper32"
            | "wallpaper64"
            | "bongocat"
            | "rainmeter"
            | "translucenttb"
            | "incy"
            | "amnezia"
            | "amneziavpn"
            | "v2rayn"
            | "nekoray"
            | "hiddify"
            | "happ"
            | "clash"
            | "clash-verge"
            | "wireguard"
            | "openvpn"
            | "tgwsproxy_windows"
            | "tgwsproxy"
            | "tgwsmar"
            | "winws"
            | "winws2"
            | "goodbyedpi"
            | "zapret"
    )
}

pub fn normalize_stem(raw_name: &str) -> String {
    let trimmed = raw_name.trim();
    let without_ext = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    without_ext.to_lowercase()
}

pub fn identify_app(raw_name: &str, exe_path: Option<&Path>) -> AppIdentity {
    let stem = normalize_stem(raw_name);
    let path_lower = exe_path
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let known: Option<(&str, &str, AppCategory, &str)> = match stem.as_str() {
        "discord" | "discorddevelopment" | "discordptb" | "discordcanary" => (
            "discord",
            "Discord",
            AppCategory::Discord,
            "Голосовой чат, звонки и стримы",
        )
            .into(),
        "vesktop" | "vencorddesktop" | "armcord" => (
            "discord",
            "Discord",
            AppCategory::Discord,
            "Альтернативный клиент Discord",
        )
            .into(),
        "steam" | "steamwebhelper" | "steamservice" | "gameoverlayui" => (
            "steam",
            "Steam",
            AppCategory::Steam,
            "Игровая платформа и магазин",
        )
            .into(),
        "chrome" => (
            "chrome",
            "Google Chrome",
            AppCategory::Browser,
            "Веб-браузер Chromium",
        )
            .into(),
        "chromium" => (
            "chromium",
            "Chromium",
            AppCategory::Browser,
            "Веб-браузер Chromium",
        )
            .into(),
        "msedge" => (
            "msedge",
            "Microsoft Edge",
            AppCategory::Browser,
            "Системный браузер Edge",
        )
            .into(),
        "msedgewebview2" => (
            "webview2",
            "Edge WebView2",
            AppCategory::Browser,
            "Встроенный браузер приложений",
        )
            .into(),
        "firefox" => (
            "firefox",
            "Mozilla Firefox",
            AppCategory::Browser,
            "Веб-браузер Gecko",
        )
            .into(),
        "opera" => (
            "opera",
            "Opera",
            AppCategory::Browser,
            "Веб-браузер Opera",
        )
            .into(),
        "opera_gx" => (
            "opera_gx",
            "Opera GX",
            AppCategory::Browser,
            "Игровой браузер Opera GX",
        )
            .into(),
        "browser" | "yandex" | "yandexbrowser" => (
            "yandex_browser",
            "Яндекс Браузер",
            AppCategory::Browser,
            "Веб-браузер Яндекс",
        )
            .into(),
        "brave" => (
            "brave",
            "Brave Browser",
            AppCategory::Browser,
            "Приватный браузер Chromium",
        )
            .into(),
        "vivaldi" => (
            "vivaldi",
            "Vivaldi",
            AppCategory::Browser,
            "Настраиваемый браузер",
        )
            .into(),
        "arc" => ("arc", "Arc Browser", AppCategory::Browser, "Веб-браузер Arc").into(),
        "zen" => ("zen", "Zen Browser", AppCategory::Browser, "Браузер на базе Firefox").into(),
        "waterfox" => (
            "waterfox",
            "Waterfox",
            AppCategory::Browser,
            "Браузер на базе Firefox",
        )
            .into(),
        "librewolf" => (
            "librewolf",
            "LibreWolf",
            AppCategory::Browser,
            "Приватный браузер Firefox",
        )
            .into(),
        "floorp" => (
            "floorp",
            "Floorp",
            AppCategory::Browser,
            "Браузер на базе Firefox",
        )
            .into(),
        "thorium" => (
            "thorium",
            "Thorium",
            AppCategory::Browser,
            "Ускоренный браузер Chromium",
        )
            .into(),
        "comet" => (
            "comet",
            "Comet Browser",
            AppCategory::Browser,
            "Веб-браузер Comet",
        )
            .into(),
        "duckduckgo" => (
            "duckduckgo",
            "DuckDuckGo",
            AppCategory::Browser,
            "Приватный веб-браузер",
        )
            .into(),
        "tor" => ("tor", "Tor Browser", AppCategory::Browser, "Анонимный браузер Tor").into(),
        "marbrow" => (
            "marbrow",
            "MarBrow",
            AppCategory::Browser,
            "Пользовательский веб-браузер",
        )
            .into(),
        "maxthon" | "palemoon" | "seamonkey" => (
            "alt_browser",
            raw_name,
            AppCategory::Browser,
            "Веб-браузер",
        )
            .into(),
        "epicgameslauncher" | "epicwebhelper" => (
            "epic",
            "Epic Games",
            AppCategory::Launcher,
            "Игровой магазин и лаунчер",
        )
            .into(),
        "battle.net" | "agent" => (
            "battlenet",
            "Battle.net",
            AppCategory::Launcher,
            "Лаунчер игр Blizzard",
        )
            .into(),
        "upc" | "ubisoftconnect" | "ubisoftgamelauncher" => (
            "ubisoft",
            "Ubisoft Connect",
            AppCategory::Launcher,
            "Лаунчер игр Ubisoft",
        )
            .into(),
        "eadesktop" | "eabackgroundservice" | "origin" => (
            "ea",
            "EA App",
            AppCategory::Launcher,
            "Лаунчер игр Electronic Arts",
        )
            .into(),
        "riotclientservices" | "riotclientux" | "riot client" => (
            "riot",
            "Riot Client",
            AppCategory::Launcher,
            "Лаунчер Valorant / LoL",
        )
            .into(),
        "goggalaxy" | "galaxyclient" => (
            "gog",
            "GOG Galaxy",
            AppCategory::Launcher,
            "Библиотека и магазин GOG",
        )
            .into(),
        "vkplay" | "gamecenter" => (
            "vkplay",
            "VK Play",
            AppCategory::Launcher,
            "Российский игровой центр",
        )
            .into(),
        "lgc" | "wgc" => (
            "lesta",
            "Lesta / Wargaming",
            AppCategory::Launcher,
            "Лаунчер игр Lesta / WG",
        )
            .into(),
        "playnite.desktopapp" | "playnite.fullscreenapp" => (
            "playnite",
            "Playnite",
            AppCategory::Launcher,
            "Единая библиотека игр",
        )
            .into(),
        "curseforge" => (
            "curseforge",
            "CurseForge",
            AppCategory::Launcher,
            "Менеджер модов и сборок",
        )
            .into(),
        "modrinth" | "modrinth app" => (
            "modrinth",
            "Modrinth App",
            AppCategory::Launcher,
            "Лаунчер модов Minecraft",
        )
            .into(),
        "prismlauncher" | "multimc" => (
            "prismlauncher",
            "Prism Launcher",
            AppCategory::Launcher,
            "Лаунчер Minecraft",
        )
            .into(),
        "tlauncher" => (
            "tlauncher",
            "TLauncher",
            AppCategory::Launcher,
            "Лаунчер Minecraft",
        )
            .into(),
        "millida launcher" | "millida" => (
            "millida",
            "Millida Launcher",
            AppCategory::Launcher,
            "Игровой лаунчер",
        )
            .into(),
        "faceit" | "faceitclient" => (
            "faceit",
            "FACEIT",
            AppCategory::Launcher,
            "Клиент киберспорт-платформы",
        )
            .into(),
        "r2modman" | "thunderstore" => (
            "r2modman",
            "r2modman",
            AppCategory::Launcher,
            "Менеджер модов для игр",
        )
            .into(),
        "vortex" => (
            "vortex",
            "Vortex",
            AppCategory::Launcher,
            "Менеджер модов Nexus",
        )
            .into(),
        "hydralauncher" | "hydra" => (
            "hydra",
            "Hydra Launcher",
            AppCategory::Launcher,
            "Игровой лаунчер",
        )
            .into(),
        "cs2" | "csgo" => ("cs2", "Counter-Strike 2", AppCategory::Game, "Шутер (Valve)").into(),
        "dota2" => ("dota2", "Dota 2", AppCategory::Game, "MOBA-игра (Valve)").into(),
        "valorant" | "valorant-win64-shipping" => (
            "valorant",
            "Valorant",
            AppCategory::Game,
            "Тактический шутер (Riot)",
        )
            .into(),
        "fortniteclient-win64-shipping" => (
            "fortnite",
            "Fortnite",
            AppCategory::Game,
            "Королевская битва (Epic)",
        )
            .into(),
        "gta5" | "playgtav" => ("gta5", "GTA V", AppCategory::Game, "Экшен-игра (Rockstar)").into(),
        "factorio" => ("factorio", "Factorio", AppCategory::Game, "Стратегия / фабрика").into(),
        "ac4bfsp" | "ac4bfmp" => (
            "ac4bf",
            "AC IV: Black Flag",
            AppCategory::Game,
            "Экшен-игра (Ubisoft)",
        )
            .into(),
        "cyberpunk2077" => ("cyberpunk", "Cyberpunk 2077", AppCategory::Game, "RPG-игра (CDPR)").into(),
        "witcher3" => ("witcher3", "The Witcher 3", AppCategory::Game, "RPG-игра (CDPR)").into(),
        "eldenring" => (
            "eldenring",
            "Elden Ring",
            AppCategory::Game,
            "Action RPG (FromSoftware)",
        )
            .into(),
        "rustclient" => ("rust_game", "Rust", AppCategory::Game, "Игра на выживание").into(),
        "tslgame" => ("pubg", "PUBG", AppCategory::Game, "Королевская битва").into(),
        "r5apex" => ("apex", "Apex Legends", AppCategory::Game, "Шутер (EA)").into(),
        "overwatch" => ("overwatch", "Overwatch 2", AppCategory::Game, "Шутер (Blizzard)").into(),
        "league of legends" | "leagueclient" | "leagueclientux" => (
            "lol",
            "League of Legends",
            AppCategory::Game,
            "MOBA-игра (Riot)",
        )
            .into(),
        "genshinimpact" | "yuanshen" => (
            "genshin",
            "Genshin Impact",
            AppCategory::Game,
            "Action RPG (HoYoverse)",
        )
            .into(),
        "starrail" => ("hsr", "Honkai: Star Rail", AppCategory::Game, "RPG (HoYoverse)").into(),
        "robloxplayerbeta" => (
            "roblox",
            "Roblox",
            AppCategory::Game,
            "Игровая платформа Roblox",
        )
            .into(),
        "robloxstudiobeta" => (
            "roblox_studio",
            "Roblox Studio",
            AppCategory::Dev,
            "Редактор игр Roblox",
        )
            .into(),
        "terraria" => ("terraria", "Terraria", AppCategory::Game, "Песочница / игра").into(),
        "stardew valley" => ("stardew", "Stardew Valley", AppCategory::Game, "Симулятор фермы").into(),
        "worldoftanks" | "tanki" => ("tanks", "Мир Танков / WoT", AppCategory::Game, "Танковый экшен").into(),
        "aces" => ("warthunder", "War Thunder", AppCategory::Game, "Военный экшен").into(),
        "escapefromtarkov" => ("eft", "Escape from Tarkov", AppCategory::Game, "Хардкорный шутер").into(),
        "minecraft" | "minecraft.windows" => ("minecraft", "Minecraft", AppCategory::Game, "Песочница / игра").into(),
        "яндекс музыка" | "yandexmusic" => (
            "yandex_music",
            "Яндекс Музыка",
            AppCategory::Media,
            "Стриминг музыки",
        )
            .into(),
        "spotify" => ("spotify", "Spotify", AppCategory::Media, "Стриминг музыки").into(),
        "soundcloud" => ("soundcloud", "SoundCloud", AppCategory::Media, "Стриминг музыки").into(),
        "mpv" => ("mpv", "MPV Player", AppCategory::Media, "Лёгкий видеоплеер").into(),
        "vlc" => ("vlc", "VLC Player", AppCategory::Media, "Медиаплеер видео/аудио").into(),
        "potplayermini64" | "potplayermini" => ("potplayer", "PotPlayer", AppCategory::Media, "Видеоплеер").into(),
        "mpc-hc64" | "mpc-hc" | "mpc-be64" => ("mpc", "MPC Player", AppCategory::Media, "Классический видеоплеер").into(),
        "aimp" => ("aimp", "AIMP", AppCategory::Media, "Аудиоплеер").into(),
        "foobar2000" => ("foobar2000", "foobar2000", AppCategory::Media, "Аудиоплеер").into(),
        "musicbee" => ("musicbee", "MusicBee", AppCategory::Media, "Аудиоплеер").into(),
        "itunes" | "applemusic" => ("apple_music", "Apple Music", AppCategory::Media, "Стриминг музыки").into(),
        "deezer" => ("deezer", "Deezer", AppCategory::Media, "Стриминг музыки").into(),
        "telegram" => ("telegram", "Telegram", AppCategory::Chat, "Мессенджер и звонки").into(),
        "ayugram" => ("ayugram", "AyuGram", AppCategory::Chat, "Модифицированный Telegram").into(),
        "unigram" => ("unigram", "Unigram", AppCategory::Chat, "Клиент Telegram").into(),
        "whatsapp" | "whatsapp.root" => ("whatsapp", "WhatsApp", AppCategory::Chat, "Мессенджер и звонки").into(),
        "viber" => ("viber", "Viber", AppCategory::Chat, "Мессенджер").into(),
        "teams" | "ms-teams" => ("teams", "Microsoft Teams", AppCategory::Chat, "Рабочий чат и звонки").into(),
        "zoom" => ("zoom", "Zoom", AppCategory::Chat, "Видеоконференции").into(),
        "slack" => ("slack", "Slack", AppCategory::Chat, "Рабочий мессенджер").into(),
        "skype" => ("skype", "Skype", AppCategory::Chat, "Видеозвонки и чат").into(),
        "element" => ("element", "Element", AppCategory::Chat, "Мессенджер Matrix").into(),
        "signal" => ("signal", "Signal", AppCategory::Chat, "Приватный мессенджер").into(),
        "max" => ("max", "MAX", AppCategory::Chat, "Мессенджер").into(),
        "obs64" | "obs32" => ("obs", "OBS Studio", AppCategory::Overlay, "Запись экрана и стриминг").into(),
        "streamlabs obs" => ("streamlabs", "Streamlabs", AppCategory::Overlay, "Программа для стримов").into(),
        "medal" | "medalencoder" => ("medal", "Medal.tv", AppCategory::Overlay, "Автозапись игровых клипов").into(),
        "overwolf" | "overwolfbrowser" => ("overwolf", "Overwolf", AppCategory::Overlay, "Игровые оверлеи и аддоны").into(),
        "sharex" => ("sharex", "ShareX", AppCategory::Overlay, "Скриншоты и запись экрана").into(),
        "lightshot" => ("lightshot", "Lightshot", AppCategory::Overlay, "Быстрые скриншоты").into(),
        "flameshot" => ("flameshot", "Flameshot", AppCategory::Overlay, "Скриншоты").into(),
        "msiafterburner" => ("afterburner", "MSI Afterburner", AppCategory::Overlay, "Разгон и мониторинг GPU").into(),
        "rtss" | "rtsshooksloader64" => ("rtss", "RivaTuner (RTSS)", AppCategory::Overlay, "Оверлей FPS и лимит кадров").into(),
        "lghub" | "lghub_agent" | "lghub_updater" => ("lghub", "Logitech G HUB", AppCategory::Overlay, "ПО для периферии Logitech").into(),
        "razer synapse 3" | "razersynapse" | "razercentral" => ("razer", "Razer Synapse", AppCategory::Overlay, "ПО для периферии Razer").into(),
        "steelseriesgg" | "steelseriesengine" | "steelseriessonars" => ("steelseries", "SteelSeries GG", AppCategory::Overlay, "ПО для наушников/мыши").into(),
        "icue" => ("icue", "Corsair iCUE", AppCategory::Overlay, "Подсветка и периферия").into(),
        "voicemeeter" | "voicemeeterpro" | "voicemeeter8" => ("voicemeeter", "VoiceMeeter", AppCategory::Overlay, "Виртуальный аудиомикшер").into(),
        "wallpaper32" | "wallpaper64" => ("wallpaper_engine", "Wallpaper Engine", AppCategory::Wallpaper, "Живые обои (жрёт GPU/RAM)").into(),
        "lively" | "lively.watchdog" | "lively.cef" => ("lively", "Lively Wallpaper", AppCategory::Wallpaper, "Живые обои рабочего стола").into(),
        "bongocat" => ("bongocat", "BongoCat", AppCategory::Wallpaper, "Виджет-анимация на экране").into(),
        "rainmeter" => ("rainmeter", "Rainmeter", AppCategory::Wallpaper, "Виджеты рабочего стола").into(),
        "translucenttb" => ("translucenttb", "TranslucentTB", AppCategory::Wallpaper, "Прозрачная панель задач").into(),
        "windhawk" => ("windhawk", "Windhawk", AppCategory::Wallpaper, "Моды интерфейса Windows").into(),
        "tgwsproxy_windows" | "tgwsproxy" | "tgwsmar" => ("tgwsproxy", "TgWsProxy", AppCategory::Network, "WS-прокси для Telegram").into(),
        "winws" | "winws2" | "zapret" | "goodbyedpi" => ("zapret", "Zapret", AppCategory::Network, "Обход замедлений и DPI").into(),
        "amnezia" | "amneziavpn" => ("amnezia", "AmneziaVPN", AppCategory::Network, "VPN-клиент Amnezia").into(),
        "incy" | "incy-worker" => ("incy", "INCY VPN", AppCategory::Network, "VLESS/Xray VPN-клиент").into(),
        "v2rayn" | "nekoray" | "nekobox" | "hiddify" | "happ" | "clash" | "clash-verge"
        | "sing-box" | "xray" => ("proxy_client", "VPN / Proxy клиент", AppCategory::Network, "Клиент проксирования трафика").into(),
        "wireguard" => ("wireguard", "WireGuard", AppCategory::Network, "VPN-туннель WireGuard").into(),
        "openvpn" | "openvpn-gui" => ("openvpn", "OpenVPN", AppCategory::Network, "VPN-клиент OpenVPN").into(),
        "warp-svc" | "cloudflare warp" => ("warp", "Cloudflare WARP", AppCategory::Network, "VPN/DNS-клиент Cloudflare").into(),
        "radmin vpn" | "rvcontrolsvc" => ("radmin_vpn", "Radmin VPN", AppCategory::Network, "Виртуальная локальная сеть").into(),
        "hamachi-2-ui" | "zerotier-one_x64" | "tailscale" | "tailscaled" => ("mesh_vpn", raw_name, AppCategory::Network, "Виртуальная сеть / VPN").into(),
        "code" => ("vscode", "VS Code", AppCategory::Dev, "Редактор кода").into(),
        "cursor" => ("cursor", "Cursor IDE", AppCategory::Dev, "Редактор кода").into(),
        "windsurf" => ("windsurf", "Windsurf IDE", AppCategory::Dev, "Редактор кода").into(),
        "antigravity" | "language_server" => ("dev_ide", "IDE / Редактор", AppCategory::Dev, "Среда разработки").into(),
        "zed" => ("zed", "Zed Editor", AppCategory::Dev, "Редактор кода").into(),
        "subl" => ("sublime", "Sublime Text", AppCategory::Dev, "Текстовый редактор").into(),
        "notepad++" => ("notepadpp", "Notepad++", AppCategory::Utility, "Текстовый редактор").into(),
        "idea64" | "pycharm64" | "clion64" | "rustrover64" | "webstorm64" | "rider64" => ("jetbrains", "JetBrains IDE", AppCategory::Dev, "Среда разработки JetBrains").into(),
        "devenv" => ("visualstudio", "Visual Studio", AppCategory::Dev, "Среда разработки Microsoft").into(),
        "node" => ("node", "Node.js", AppCategory::Dev, "Среда выполнения JS").into(),
        "python" | "pythonw" => ("python", "Python", AppCategory::Dev, "Интерпретатор Python").into(),
        "java" | "javaw" => ("java", "Java", AppCategory::Dev, "Платформа Java (или Minecraft)").into(),
        "cargo" | "rustc" | "rust-analyzer" => ("rust_dev", "Rust Toolchain", AppCategory::Dev, "Компилятор / инструменты Rust").into(),
        "docker desktop" | "com.docker.backend" => ("docker", "Docker Desktop", AppCategory::Dev, "Контейнеры Docker").into(),
        "postman" => ("postman", "Postman", AppCategory::Dev, "Тестирование API").into(),
        "notion" => ("notion", "Notion", AppCategory::Utility, "Заметки и задачи").into(),
        "obsidian" => ("obsidian", "Obsidian", AppCategory::Utility, "База знаний и заметки").into(),
        "figma" => ("figma", "Figma", AppCategory::Utility, "Дизайн интерфейсов").into(),
        "photoshop" => ("photoshop", "Photoshop", AppCategory::Utility, "Графический редактор Adobe").into(),
        "illustrator" => ("illustrator", "Illustrator", AppCategory::Utility, "Векторный редактор Adobe").into(),
        "afterfx" => ("afterfx", "After Effects", AppCategory::Utility, "Монтаж и эффекты Adobe").into(),
        "adobe premiere pro" => ("premiere", "Premiere Pro", AppCategory::Utility, "Видеомонтаж Adobe").into(),
        "davinci resolve" | "resolve" => ("resolve", "DaVinci Resolve", AppCategory::Utility, "Видеомонтаж и цветокор").into(),
        "kdenlive" => ("kdenlive", "Kdenlive", AppCategory::Utility, "Видеоредактор").into(),
        "blender" => ("blender", "Blender", AppCategory::Utility, "3D-моделирование и рендер").into(),
        "audacity" => ("audacity", "Audacity", AppCategory::Utility, "Аудиоредактор").into(),
        "fl64" | "fl" => ("flstudio", "FL Studio", AppCategory::Utility, "Создание музыки (DAW)").into(),
        "qbittorrent" => ("qbittorrent", "qBittorrent", AppCategory::Utility, "Торрент-клиент").into(),
        "utorrent" | "bittorrent" => ("utorrent", "uTorrent", AppCategory::Utility, "Торрент-клиент").into(),
        "deluge" | "transmission-qt" => ("torrent", raw_name, AppCategory::Utility, "Торрент-клиент").into(),
        "fdm" | "idm" | "idman" => ("downloader", raw_name, AppCategory::Utility, "Менеджер загрузок").into(),
        "onedrive" => ("onedrive", "OneDrive", AppCategory::Utility, "Облако Microsoft").into(),
        "googledrivefs" => ("gdrive", "Google Drive", AppCategory::Utility, "Облако Google").into(),
        "yandexdisk2" | "yandexdisk" => ("ydisk", "Яндекс Диск", AppCategory::Utility, "Облако Яндекс").into(),
        "dropbox" => ("dropbox", "Dropbox", AppCategory::Utility, "Облачное хранилище").into(),
        "anydesk" => ("anydesk", "AnyDesk", AppCategory::Utility, "Удалённый доступ к ПК").into(),
        "teamviewer" => ("teamviewer", "TeamViewer", AppCategory::Utility, "Удалённый доступ к ПК").into(),
        "rustdesk" => ("rustdesk", "RustDesk", AppCategory::Utility, "Удалённый доступ к ПК").into(),
        "parsec" | "parsecd" => ("parsec", "Parsec", AppCategory::Overlay, "Стрим экрана и игр").into(),
        "everything" => ("everything", "Everything", AppCategory::Utility, "Мгновенный поиск файлов").into(),
        "aida64" => ("aida64", "AIDA64", AppCategory::Utility, "Мониторинг железа и датчиков").into(),
        "hwinfo64" | "hwinfo" => ("hwinfo", "HWiNFO", AppCategory::Utility, "Датчики температуры и железа").into(),
        "cpuz" => ("cpuz", "CPU-Z", AppCategory::Utility, "Информация о процессоре").into(),
        "winrar" | "7zfm" => ("archiver", raw_name, AppCategory::Utility, "Архиватор файлов").into(),
        "marclick" => ("marclick", "MarClick", AppCategory::Utility, "Автокликер").into(),
        "icons" => ("icons", "Desktop Icons", AppCategory::Wallpaper, "Утилита для иконок рабочего стола").into(),
        "winword" | "excel" | "powerpnt" | "outlook" => ("office", raw_name, AppCategory::Utility, "Пакет Microsoft Office").into(),
        _ => None,
    };

    if let Some((key, disp, cat, desc)) = known {
        return AppIdentity {
            group_key: key.to_string(),
            display_name: disp.to_string(),
            category: cat,
            description: desc.to_string(),
        };
    }

    let clean = raw_name
        .strip_suffix(".exe")
        .or_else(|| raw_name.strip_suffix(".EXE"))
        .unwrap_or(raw_name)
        .to_string();

    let (category, description) = guess_category_and_desc(&stem, &path_lower);

    if let Some((b_key, b_name)) = detect_browser_by_path(&path_lower) {
        return AppIdentity {
            group_key: b_key.to_string(),
            display_name: b_name.to_string(),
            category: AppCategory::Browser,
            description: "Веб-браузер (определён по пути)".to_string(),
        };
    }

    AppIdentity {
        group_key: stem,
        display_name: clean,
        category,
        description: description.to_string(),
    }
}

fn detect_browser_by_path(path_lower: &str) -> Option<(&'static str, &'static str)> {
    if path_lower.is_empty() {
        return None;
    }
    if path_lower.contains("\\google\\chrome\\") {
        Some(("chrome", "Google Chrome"))
    } else if path_lower.contains("\\microsoft\\edge\\") {
        Some(("msedge", "Microsoft Edge"))
    } else if path_lower.contains("\\bravesoftware\\") {
        Some(("brave", "Brave Browser"))
    } else if path_lower.contains("\\mozilla firefox\\") {
        Some(("firefox", "Mozilla Firefox"))
    } else if path_lower.contains("\\yandex\\yandexbrowser\\") {
        Some(("yandex_browser", "Яндекс Браузер"))
    } else if path_lower.contains("\\opera gx\\") {
        Some(("opera_gx", "Opera GX"))
    } else if path_lower.contains("\\opera\\") {
        Some(("opera", "Opera"))
    } else if path_lower.contains("\\vivaldi\\") {
        Some(("vivaldi", "Vivaldi"))
    } else if path_lower.contains("\\zen browser\\") {
        Some(("zen", "Zen Browser"))
    } else {
        None
    }
}

fn guess_category_and_desc(stem: &str, path_lower: &str) -> (AppCategory, &'static str) {
    let in_game_dir = path_lower.contains("\\steamapps\\common\\")
        || path_lower.contains("\\epic games\\")
        || path_lower.contains("\\riot games\\")
        || path_lower.contains("\\ubisoft\\ubisoft game launcher\\games\\")
        || path_lower.contains("\\gog galaxy\\games\\")
        || path_lower.contains("\\ea games\\")
        || path_lower.contains("\\xboxgames\\")
        || (path_lower.contains("\\games\\") && !path_lower.contains("zapret"))
        || path_lower.contains("\\unity\\")
        || path_lower.contains("\\unreal");

    let looks_like_game = in_game_dir
        || stem.contains("-win64-shipping")
        || stem.contains("-win32-shipping")
        || stem.contains("game")
        || stem.contains("unityplayer")
        || stem.contains("unreal");

    if looks_like_game
        && !stem.contains("launcher")
        && !stem.contains("updater")
        && !stem.contains("setup")
        && !stem.contains("tgws")
        && !stem.contains("proxy")
        && !stem.contains("vpn")
    {
        return (AppCategory::Game, "Вероятно, игра (по пути/движку)");
    }

    if stem.contains("browser") || stem.contains("webview") || stem.contains("chromium") {
        return (AppCategory::Browser, "Вероятно, браузер / веб-окно");
    }

    if stem.contains("vpn")
        || stem.contains("proxy")
        || stem.contains("wireguard")
        || stem.contains("socks")
        || stem.contains("zapret")
        || stem.contains("winws")
        || stem.contains("byedpi")
        || stem.contains("tun")
        || stem.contains("xray")
        || stem.contains("sing-box")
    {
        return (AppCategory::Network, "Вероятно, VPN / прокси / обход");
    }

    if stem.contains("launcher") || stem.contains("patcher") || stem.contains("updater") {
        return (AppCategory::Launcher, "Вероятно, лаунчер / автообновление");
    }

    if stem.contains("music")
        || stem.contains("player")
        || stem.contains("audio")
        || stem.contains("video")
        || stem.contains("media")
    {
        return (AppCategory::Media, "Вероятно, медиаплеер");
    }

    if stem.contains("chat")
        || stem.contains("messenger")
        || stem.contains("mail")
        || stem.contains("call")
    {
        return (AppCategory::Chat, "Вероятно, мессенджер / почта");
    }

    if stem.contains("overlay")
        || stem.contains("record")
        || stem.contains("capture")
        || stem.contains("stream")
        || stem.contains("clip")
    {
        return (AppCategory::Overlay, "Вероятно, запись экрана / оверлей");
    }

    if stem.contains("wallpaper") || stem.contains("widget") || stem.contains("desktop") {
        return (AppCategory::Wallpaper, "Вероятно, виджет / оформление");
    }

    if stem.contains("server")
        || stem.contains("compiler")
        || stem.contains("gradle")
        || stem.contains("dotnet")
        || stem.contains("build")
        || stem.contains("git")
        || stem.contains("cargo")
    {
        return (AppCategory::Dev, "Вероятно, сервер / инструмент разработки");
    }

    if stem.contains("click")
        || stem.contains("macro")
        || stem.contains("tool")
        || stem.contains("util")
        || stem.contains("manager")
        || stem.contains("monitor")
        || stem.contains("sync")
    {
        return (AppCategory::Utility, "Вероятно, вспомогательная утилита");
    }

    (AppCategory::Other, "Пользовательское приложение")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_discord_clean_name_and_steam() {
        let disc = identify_app("DiscordDevelopment.exe", None);
        assert_eq!(disc.group_key, "discord");
        assert_eq!(disc.category, AppCategory::Discord);
        assert_eq!(disc.display_name, "Discord");

        let steam = identify_app("steamwebhelper.exe", None);
        assert_eq!(steam.group_key, "steam");
        assert_eq!(steam.category, AppCategory::Steam);
    }

    #[test]
    fn guesses_game_by_path_and_filters_oem_junk() {
        let game = identify_app(
            "MyCoolApp.exe",
            Some(Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\CoolGame\MyCoolApp.exe")),
        );
        assert_eq!(game.category, AppCategory::Game);

        assert!(is_system_protected("DefenderAiPlatformHost.exe", None));
        assert!(is_system_protected("MSI_Central_Service.exe", None));
        assert!(is_system_protected("LEDKeeper2.exe", None));
        assert!(is_system_protected("TabTip.exe", None));
        assert!(is_system_protected("BoooMar.exe", None));
    }
}
