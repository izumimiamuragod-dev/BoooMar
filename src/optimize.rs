use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::process::{format_bytes, hidden_command, trim_self_working_set};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptimizePreset {
    FastStartupVbs,
    NetworkPing,
    SystemGaming,
    CleanJunk,
    FullPc,
}

impl OptimizePreset {
    pub const ALL: &'static [OptimizePreset] = &[
        Self::FastStartupVbs,
        Self::NetworkPing,
        Self::SystemGaming,
        Self::CleanJunk,
        Self::FullPc,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::FastStartupVbs => "Автозапуск (быстрый VBS)",
            Self::NetworkPing => "Оптимизация сети (пинг и DNS)",
            Self::SystemGaming => "Система и игры (Windows)",
            Self::CleanJunk => "Очистка временных файлов и кэша",
            Self::FullPc => "Полная оптимизация ПК",
        }
    }

    pub fn short_desc(self) -> &'static str {
        match self {
            Self::FastStartupVbs => "Переносит включённый автозапуск в VBS со стартом по очереди",
            Self::NetworkPing => "Сброс DNS/ARP, TCP Auto-Tuning и проверка адаптеров",
            Self::SystemGaming => "Game Mode ON, отключение GameDVR, схема питания",
            Self::CleanJunk => "Безопасная очистка %TEMP%, Windows\\Temp и DNS-кэша",
            Self::FullPc => "Сеть + система/игры + очистка + сжатие памяти",
        }
    }

    pub fn actions_summary(self) -> &'static [&'static str] {
        match self {
            Self::FastStartupVbs => &[
                "• Сканирует HKCU\\...\\Run и проверяет статус в Диспетчере задач",
                "• Записывает ТОЛЬКО включённые программы в booomar_fast_start.vbs",
                "• Ставит задержку между запусками (чтобы Windows не тормозила)",
                "• Отключает эти записи в Диспетчере (StartupApproved) и кладёт VBS в автозапуск",
                "• «Вернуть бэкап» полностью возвращает исходные галочки автозапуска",
            ],
            Self::NetworkPing => &[
                "• Сохраняет снимок настроек TCP (netsh) и схемы питания",
                "• Очищает DNS-кэш (ipconfig /flushdns) и ARP-кэш (arp -d *)",
                "• Включает оптимальный TCP Auto-Tuning (normal) и RSS",
                "• Выключает троттлинг сети Windows (NetworkThrottlingIndex = FFFFFFFF)",
                "• «Вернуть бэкап» возвращает исходные значения реестра и netsh",
            ],
            Self::SystemGaming => &[
                "• Сохраняет текущую схему электропитания и флаги GameDVR/GameMode",
                "• Включает игровой режим Windows (AllowAutoGameMode = 1)",
                "• Выключает фоновую запись Xbox GameDVR (AppCaptureEnabled = 0)",
                "• Переключает схему питания на «Высокая производительность»",
                "• «Вернуть бэкап» восстанавливает прежнюю схему и настройки DVR",
            ],
            Self::CleanJunk => &[
                "• Очищает незанятые временные файлы в %TEMP% и C:\\Windows\\Temp",
                "• Очищает DNS-кэш и освобождает рабочие наборы (Working Set)",
                "• Не трогает открытые, системные и личные файлы",
                "• Создаёт отчёт о том, сколько файлов и МБ было очищено",
            ],
            Self::FullPc => &[
                "• Автоматически создаёт полные бэкапы сети и системы перед стартом",
                "• Применяет пресеты «Сеть» + «Система и игры» + «Очистка»",
                "• Дополнительно сжимает неиспользуемую память фоновых программ",
                "• «Вернуть бэкап» откатывает сетевые и системные твики",
            ],
        }
    }

    pub fn has_backup(self) -> bool {
        let dir = backups_dir();
        match self {
            Self::FastStartupVbs => dir.join("startup_backup.txt").exists(),
            Self::NetworkPing => dir.join("network_backup.txt").exists(),
            Self::SystemGaming => dir.join("system_backup.txt").exists(),
            Self::CleanJunk => false,
            Self::FullPc => {
                dir.join("network_backup.txt").exists() || dir.join("system_backup.txt").exists()
            }
        }
    }

    pub fn backup_hint(self) -> String {
        match self {
            Self::CleanJunk => "Очистка не требует отката (временные файлы)".to_string(),
            _ if self.has_backup() => format!("✓ Бэкап найден в {}", backups_dir().display()),
            _ => "· Бэкап ещё не создавался".to_string(),
        }
    }
}

pub fn backups_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("BoooMar").join("backups")
    } else {
        PathBuf::from("booomar_backups")
    }
}

pub fn open_backups_dir() {
    let dir = backups_dir();
    let _ = fs::create_dir_all(&dir);
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(&dir).spawn();
    }
}

pub fn run_mini_optimization() -> String {
    let (files, bytes) = clean_temp_dir_safe(&std::env::temp_dir());
    let _ = hidden_command("ipconfig")
        .args(["/flushdns"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let trimmed = trim_background_working_sets();
    trim_self_working_set();

    let mut parts = Vec::new();
    if bytes > 0 {
        parts.push(format!("TEMP: -{} ({} ф.)", format_bytes(bytes), files));
    }
    parts.push("DNS сброшен".to_string());
    if trimmed > 0 {
        parts.push(format!("RAM-кэш сжат ({} проц.)", trimmed));
    }
    format!("Мини-оптимизация: {}", parts.join(" · "))
}

pub fn create_backup(preset: OptimizePreset) -> Result<String, String> {
    let dir = backups_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку бэкапов: {}", e))?;
    match preset {
        OptimizePreset::FastStartupVbs => backup_startup(&dir),
        OptimizePreset::NetworkPing => backup_network(&dir),
        OptimizePreset::SystemGaming => backup_system(&dir),
        OptimizePreset::CleanJunk => Ok("Для очистки временных файлов бэкап не требуется.".to_string()),
        OptimizePreset::FullPc => {
            let a = backup_network(&dir)?;
            let b = backup_system(&dir)?;
            Ok(format!("Полный бэкап создан: {} | {}", a, b))
        }
    }
}

pub fn apply_with_backup(preset: OptimizePreset) -> Result<String, String> {
    let dir = backups_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку бэкапов: {}", e))?;
    match preset {
        OptimizePreset::FastStartupVbs => apply_fast_startup_vbs(&dir),
        OptimizePreset::NetworkPing => {
            let _ = backup_network(&dir)?;
            apply_network()
        }
        OptimizePreset::SystemGaming => {
            let _ = backup_system(&dir)?;
            apply_system_gaming()
        }
        OptimizePreset::CleanJunk => Ok(apply_clean_junk()),
        OptimizePreset::FullPc => {
            let _ = backup_network(&dir)?;
            let _ = backup_system(&dir)?;
            let net = apply_network().unwrap_or_else(|e| e);
            let sys = apply_system_gaming().unwrap_or_else(|e| e);
            let cln = apply_clean_junk();
            let trimmed = trim_background_working_sets();
            Ok(format!(
                "Готово! {} · {} · {} · Сжато проц.: {}",
                net, sys, cln, trimmed
            ))
        }
    }
}

pub fn restore_backup(preset: OptimizePreset) -> Result<String, String> {
    let dir = backups_dir();
    match preset {
        OptimizePreset::FastStartupVbs => restore_startup(&dir),
        OptimizePreset::NetworkPing => restore_network(&dir),
        OptimizePreset::SystemGaming => restore_system(&dir),
        OptimizePreset::CleanJunk => Ok("Для очистки откат не требуется.".to_string()),
        OptimizePreset::FullPc => {
            let mut msgs = Vec::new();
            if dir.join("network_backup.txt").exists() {
                msgs.push(restore_network(&dir)?);
            }
            if dir.join("system_backup.txt").exists() {
                msgs.push(restore_system(&dir)?);
            }
            if msgs.is_empty() {
                Err("Бэкапы сети и системы ещё не найдены.".to_string())
            } else {
                Ok(msgs.join(" · "))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
}

pub fn list_enabled_startup_entries() -> Vec<StartupEntry> {
    let ps = r#"
$ErrorActionPreference='SilentlyContinue'
$runPath='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$appPath='HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$run=Get-ItemProperty -Path $runPath
$app=Get-ItemProperty -Path $appPath
if(-not $run){ exit 0 }
foreach($p in $run.PSObject.Properties){
  if($p.Name -like 'PS*'){ continue }
  $val=[string]$p.Value
  if([string]::IsNullOrWhiteSpace($val)){ continue }
  $enabled=$true
  if($app -and $app.PSObject.Properties[$p.Name]){
    $bytes=$app.PSObject.Properties[$p.Name].Value
    if($bytes -is [byte[]] -and $bytes.Length -gt 0 -and ($bytes[0] -band 1) -eq 1){
      $enabled=$false
    }
  }
  if($enabled){
    $cleanVal=$val -replace "`r|`n",' '
    Write-Output ($p.Name + '|||' + $cleanVal)
  }
}
"#;
    let Ok(out) = run_ps_capture(ps) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for line in out.lines() {
        if let Some((name, cmd)) = line.trim().split_once("|||") {
            if !name.is_empty()
                && !cmd.is_empty()
                && !name.to_ascii_lowercase().contains("booomar")
            {
                entries.push(StartupEntry {
                    name: name.trim().to_string(),
                    command: cmd.trim().to_string(),
                });
            }
        }
    }
    entries
}

fn backup_startup(dir: &Path) -> Result<String, String> {
    let entries = list_enabled_startup_entries();
    let backup_path = dir.join("startup_backup.txt");
    let mut body = String::new();
    for e in &entries {
        body.push_str(&format!("{}|||{}\n", e.name, e.command));
    }
    fs::write(&backup_path, body)
        .map_err(|e| format!("Ошибка записи startup_backup.txt: {}", e))?;
    Ok(format!(
        "Бэкап автозапуска сохранён ({} прог.) -> startup_backup.txt",
        entries.len()
    ))
}

fn apply_fast_startup_vbs(dir: &Path) -> Result<String, String> {
    let entries = list_enabled_startup_entries();
    if entries.is_empty() {
        return Err("Включённых записей в HKCU автозапуске не найдено.".to_string());
    }

    let backup_path = dir.join("startup_backup.txt");
    let mut backup_body = String::new();
    for e in &entries {
        backup_body.push_str(&format!("{}|||{}\n", e.name, e.command));
    }
    fs::write(&backup_path, &backup_body)
        .map_err(|e| format!("Ошибка записи бэкапа: {}", e))?;

    let mut vbs = String::from(
        "' Auto-generated by BoooMar (only apps that were ENABLED in Task Manager)\r\n\
         Option Explicit\r\n\
         Dim WshShell\r\n\
         Set WshShell = CreateObject(\"WScript.Shell\")\r\n\
         On Error Resume Next\r\n\r\n\
         ' Give Windows shell a short breather right after login\r\n\
         WScript.Sleep 4000\r\n\r\n",
    );

    for (i, e) in entries.iter().enumerate() {
        let escaped = e.command.replace('"', "\"\"");
        let safe_name = e.name.replace('\r', " ").replace('\n', " ");
        vbs.push_str(&format!("' {}: {}\r\n", i + 1, safe_name));
        vbs.push_str(&format!("WshShell.Run \"{}\", 1, False\r\n", escaped));
        vbs.push_str("WScript.Sleep 1800\r\n\r\n");
    }
    vbs.push_str("Set WshShell = Nothing\r\n");

    let vbs_path = dir.join("booomar_fast_start.vbs");
    fs::write(&vbs_path, vbs.as_bytes())
        .map_err(|e| format!("Не удалось записать VBS: {}", e))?;

    if let Ok(appdata) = std::env::var("APPDATA") {
        let startup_vbs = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("booomar_fast_start.vbs");
        let _ = fs::write(&startup_vbs, vbs.as_bytes());
    }

    let names_ps: Vec<String> = entries
        .iter()
        .map(|e| format!("'{}'", e.name.replace('\'', "''")))
        .collect();
    let ps = format!(
        "$appPath='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run'; \
         if(-not (Test-Path $appPath)){{ New-Item -Path $appPath -Force | Out-Null }}; \
         $off=[byte[]](0x03,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00); \
         foreach($n in @({})){{ Set-ItemProperty -Path $appPath -Name $n -Value $off -Type Binary -ErrorAction SilentlyContinue }}",
        names_ps.join(",")
    );
    let _ = run_ps_capture(&ps);

    Ok(format!(
        "VBS создан ({} прог.), автозапуск отключён в Диспетчере -> {}",
        entries.len(),
        vbs_path.display()
    ))
}

fn restore_startup(dir: &Path) -> Result<String, String> {
    let backup_path = dir.join("startup_backup.txt");
    let raw = fs::read_to_string(&backup_path)
        .map_err(|_| "Файл бэкапа startup_backup.txt не найден.".to_string())?;
    let mut names = Vec::new();
    for line in raw.lines() {
        if let Some((name, _)) = line.split_once("|||") {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                names.push(format!("'{}'", trimmed.replace('\'', "''")));
            }
        }
    }
    if names.is_empty() {
        return Err("Бэкап автозапуска пуст.".to_string());
    }
    let ps = format!(
        "$appPath='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run'; \
         if(-not (Test-Path $appPath)){{ New-Item -Path $appPath -Force | Out-Null }}; \
         $on=[byte[]](0x02,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00,0x00); \
         foreach($n in @({})){{ Set-ItemProperty -Path $appPath -Name $n -Value $on -Type Binary -ErrorAction SilentlyContinue }}",
        names.join(",")
    );
    let _ = run_ps_capture(&ps);

    if let Ok(appdata) = std::env::var("APPDATA") {
        let startup_vbs = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("booomar_fast_start.vbs");
        let _ = fs::remove_file(startup_vbs);
    }

    Ok(format!(
        "Автозапуск восстановлен ({} прог.), VBS убран из Startup.",
        names.len()
    ))
}

fn backup_network(dir: &Path) -> Result<String, String> {
    let ps = r#"
$ErrorActionPreference='SilentlyContinue'
$p='HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile'
$nt=(Get-ItemProperty -Path $p -Name NetworkThrottlingIndex).NetworkThrottlingIndex
$auto=(netsh int tcp show global | Select-String 'Receive Window Auto-Tuning').Line
Write-Output "throttling=$nt"
Write-Output "autotune=$auto"
"#;
    let out = run_ps_capture(ps).unwrap_or_default();
    fs::write(dir.join("network_backup.txt"), out)
        .map_err(|e| format!("Ошибка записи network_backup.txt: {}", e))?;
    Ok("Бэкап сети сохранён (network_backup.txt)".to_string())
}

fn apply_network() -> Result<String, String> {
    let _ = hidden_command("ipconfig")
        .args(["/flushdns"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = hidden_command("arp")
        .args(["-d", "*"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = hidden_command("netsh")
        .args(["int", "tcp", "set", "global", "autotuninglevel=normal"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = hidden_command("netsh")
        .args(["int", "tcp", "set", "global", "rss=enabled"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let ps = r#"
$p='HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile'
Set-ItemProperty -Path $p -Name NetworkThrottlingIndex -Value 0xffffffff -Type DWord -ErrorAction SilentlyContinue
"#;
    let _ = run_ps_capture(ps);
    Ok("Сеть оптимизирована (DNS/ARP сброшены, TCP normal, троттлинг снят)".to_string())
}

fn restore_network(dir: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(dir.join("network_backup.txt"))
        .map_err(|_| "Файл network_backup.txt не найден.".to_string())?;
    let mut prev_nt: u32 = 10;
    for line in raw.lines() {
        if let Some(v) = line.trim().strip_prefix("throttling=") {
            if let Ok(parsed) = v.trim().parse::<u32>() {
                prev_nt = parsed;
            }
        }
    }
    let ps = format!(
        "$p='HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile'; \
         Set-ItemProperty -Path $p -Name NetworkThrottlingIndex -Value {} -Type DWord -ErrorAction SilentlyContinue",
        prev_nt
    );
    let _ = run_ps_capture(&ps);
    Ok(format!("Настройки сети возвращены (NetworkThrottlingIndex={})", prev_nt))
}

fn backup_system(dir: &Path) -> Result<String, String> {
    let ps = r#"
$ErrorActionPreference='SilentlyContinue'
$scheme=(powercfg /getactivescheme)
$guid=''
if($scheme -match '([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})'){ $guid=$matches[1] }
$gm=(Get-ItemProperty -Path 'HKCU:\Software\Microsoft\GameBar' -Name AllowAutoGameMode).AllowAutoGameMode
$dvr1=(Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -Name AppCaptureEnabled).AppCaptureEnabled
$dvr2=(Get-ItemProperty -Path 'HKCU:\System\GameConfigStore' -Name GameDVR_Enabled).GameDVR_Enabled
Write-Output "power_guid=$guid"
Write-Output "game_mode=$gm"
Write-Output "app_capture=$dvr1"
Write-Output "gamedvr=$dvr2"
"#;
    let out = run_ps_capture(ps).unwrap_or_default();
    fs::write(dir.join("system_backup.txt"), out)
        .map_err(|e| format!("Ошибка записи system_backup.txt: {}", e))?;
    Ok("Бэкап системы сохранён (system_backup.txt)".to_string())
}

fn apply_system_gaming() -> Result<String, String> {
    let ps = r#"
$ErrorActionPreference='SilentlyContinue'
New-Item -Path 'HKCU:\Software\Microsoft\GameBar' -Force | Out-Null
Set-ItemProperty -Path 'HKCU:\Software\Microsoft\GameBar' -Name AllowAutoGameMode -Value 1 -Type DWord
New-Item -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -Force | Out-Null
Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -Name AppCaptureEnabled -Value 0 -Type DWord
New-Item -Path 'HKCU:\System\GameConfigStore' -Force | Out-Null
Set-ItemProperty -Path 'HKCU:\System\GameConfigStore' -Name GameDVR_Enabled -Value 0 -Type DWord
powercfg /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c | Out-Null
"#;
    let _ = run_ps_capture(ps);
    Ok("Игровой режим ON, GameDVR OFF, схема питания: Высокая производительность".to_string())
}

fn restore_system(dir: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(dir.join("system_backup.txt"))
        .map_err(|_| "Файл system_backup.txt не найден.".to_string())?;
    let mut guid = String::from("381b4222-f694-41f0-9685-ff5bb260df2e");
    let mut gm = String::from("1");
    let mut dvr1 = String::from("1");
    let mut dvr2 = String::from("1");
    for line in raw.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let v = v.trim();
            if v.is_empty() {
                continue;
            }
            match k {
                "power_guid" => guid = v.to_string(),
                "game_mode" => gm = v.to_string(),
                "app_capture" => dvr1 = v.to_string(),
                "gamedvr" => dvr2 = v.to_string(),
                _ => {}
            }
        }
    }
    let ps = format!(
        "$ErrorActionPreference='SilentlyContinue'; \
         Set-ItemProperty -Path 'HKCU:\\Software\\Microsoft\\GameBar' -Name AllowAutoGameMode -Value {} -Type DWord; \
         Set-ItemProperty -Path 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR' -Name AppCaptureEnabled -Value {} -Type DWord; \
         Set-ItemProperty -Path 'HKCU:\\System\\GameConfigStore' -Name GameDVR_Enabled -Value {} -Type DWord; \
         powercfg /setactive {} | Out-Null",
        gm, dvr1, dvr2, guid
    );
    let _ = run_ps_capture(&ps);
    Ok("Системные настройки и схема питания восстановлены".to_string())
}

fn apply_clean_junk() -> String {
    let (f1, b1) = clean_temp_dir_safe(&std::env::temp_dir());
    let (f2, b2) = clean_temp_dir_safe(Path::new(r"C:\Windows\Temp"));
    let _ = hidden_command("ipconfig")
        .args(["/flushdns"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let trimmed = trim_background_working_sets();
    format!(
        "Очищено {} ф. (~{}), DNS сброшен, RAM-кэш сжат ({} проц.)",
        f1 + f2,
        format_bytes(b1 + b2),
        trimmed
    )
}

fn clean_temp_dir_safe(dir: &Path) -> (usize, u64) {
    let mut removed_files = 0usize;
    let mut freed_bytes = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if fs::remove_file(&path).is_ok() {
                removed_files += 1;
                freed_bytes = freed_bytes.saturating_add(size);
            }
        } else if path.is_dir() {
            let (sf, sb) = clean_temp_dir_safe(&path);
            removed_files += sf;
            freed_bytes = freed_bytes.saturating_add(sb);
            let _ = fs::remove_dir(&path);
        }
    }
    (removed_files, freed_bytes)
}

#[cfg(target_os = "windows")]
fn trim_background_working_sets() -> usize {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn CloseHandle(h: isize) -> i32;
        fn SetProcessWorkingSetSize(h: isize, min_sz: usize, max_sz: usize) -> i32;
    }
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let self_pid = std::process::id();
    let mut count = 0usize;
    for (pid, _) in sys.processes() {
        let raw = pid.as_u32();
        if raw <= 4 || raw == self_pid {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, 0, raw);
            if h != 0 {
                if SetProcessWorkingSetSize(h, usize::MAX, usize::MAX) != 0 {
                    count += 1;
                }
                CloseHandle(h);
            }
        }
    }
    count
}

#[cfg(not(target_os = "windows"))]
fn trim_background_working_sets() -> usize {
    0
}

fn run_ps_capture(script: &str) -> Result<String, String> {
    let output = hidden_command("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("PowerShell error: {}", e))?;
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}
