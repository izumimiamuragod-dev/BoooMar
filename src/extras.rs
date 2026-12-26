use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::tgws::{find_tgws_exe, stop_tgws};
use crate::vpn::{find_incy_exe, stop_incy};
use crate::zapret::{find_zapret_dir, spawn_stop_zapret};

/// Shared folder for user's tools & downloaded apps in `%LOCALAPPDATA%\MarLanLan\Booomar`.
pub fn shared_apps_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(local).join("MarLanLan").join("Booomar"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraToolId {
    Zapret2Next,
    TgWsProxy,
    IncyVpn,
}

#[derive(Debug, Clone)]
pub struct ExtraToolEntry {
    pub id: ExtraToolId,
    pub name: &'static str,
    pub description: &'static str,
    pub installed_path: Option<PathBuf>,
    pub has_update: bool,
    pub latest_tag: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCheckResult {
    pub updates_available: Vec<String>,
    pub latest_tags: Vec<(ExtraToolId, String)>,
}

pub fn scan_extra_tools(cached_updates: &UpdateCheckResult) -> Vec<ExtraToolEntry> {
    let tag_for = |id: ExtraToolId| -> Option<String> {
        cached_updates
            .latest_tags
            .iter()
            .find(|(tid, _)| *tid == id)
            .map(|(_, t)| t.clone())
    };
    let has_upd = |label: &str| -> bool {
        cached_updates
            .updates_available
            .iter()
            .any(|u| u == label)
    };

    vec![
        ExtraToolEntry {
            id: ExtraToolId::Zapret2Next,
            name: "Zapret 2 NEXT",
            description: "Обход блокировок (Dunterbabochka/zapret2-next)",
            installed_path: find_zapret_dir(),
            has_update: has_upd("Zapret 2 NEXT"),
            latest_tag: tag_for(ExtraToolId::Zapret2Next),
        },
        ExtraToolEntry {
            id: ExtraToolId::TgWsProxy,
            name: "TgWsProxy",
            description: "Локальный WS-прокси для Telegram (Flowseal/tg-ws-proxy)",
            installed_path: find_tgws_exe(),
            has_update: has_upd("TgWsProxy"),
            latest_tag: tag_for(ExtraToolId::TgWsProxy),
        },
        ExtraToolEntry {
            id: ExtraToolId::IncyVpn,
            name: "INCY VPN",
            description: "VLESS/Xray VPN-клиент (INCY-DEV/incy-platforms)",
            installed_path: find_incy_exe(),
            has_update: has_upd("INCY VPN"),
            latest_tag: tag_for(ExtraToolId::IncyVpn),
        },
    ]
}

/// Download or update an extra tool asynchronously.
pub fn spawn_install_or_update(tool: ExtraToolEntry) -> Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = install_or_update_sync(&tool);
        let _ = tx.send(res);
    });
    rx
}

fn install_or_update_sync(tool: &ExtraToolEntry) -> Result<String, String> {
    if let Some(existing) = &tool.installed_path {
        if !tool.has_update {
            return Ok(format!(
                "{} уже установлен ({}) — обновление не требуется.",
                tool.name,
                existing.display()
            ));
        }
    }

    let base = shared_apps_dir().ok_or_else(|| "Не найдена папка AppData\\Local".to_string())?;
    fs::create_dir_all(&base).map_err(|e| format!("Не удалось создать папку: {}", e))?;

    match tool.id {
        ExtraToolId::Zapret2Next => {
            let target_dir = tool
                .installed_path
                .clone()
                .unwrap_or_else(|| base.join("zapret2-next"));
            let _ = spawn_stop_zapret(Some(target_dir.clone())).recv();
            install_zapret2_next(&base, &target_dir)
        }
        ExtraToolId::TgWsProxy => {
            let target_exe = tool
                .installed_path
                .clone()
                .unwrap_or_else(|| base.join("TgWsProxy").join("TgWsProxy_windows.exe"));
            let _ = stop_tgws();
            install_tgws_proxy(&target_exe)
        }
        ExtraToolId::IncyVpn => {
            let target_dir = tool
                .installed_path
                .as_ref()
                .and_then(|p| p.parent().map(PathBuf::from))
                .unwrap_or_else(|| base.join("INCY"));
            let _ = stop_incy();
            install_incy_vpn(&base, &target_dir)
        }
    }
}

fn install_zapret2_next(base: &Path, target_dir: &Path) -> Result<String, String> {
    let zip_path = base.join("zapret2-next-latest.zip");
    let staging = base.join("zapret2-next.staging");

    let ps = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $resp=Invoke-WebRequest -Uri 'https://github.com/Dunterbabochka/zapret2-next/releases/latest' -UseBasicParsing; \
         $tag=($resp.BaseResponse.ResponseUri.AbsoluteUri -split '/')[-1]; \
         if(-not $tag){{ throw 'Не удалось определить версию Zapret' }}; \
         $assetsHtml=(Invoke-WebRequest -Uri \"https://github.com/Dunterbabochka/zapret2-next/releases/expanded_assets/$tag\" -UseBasicParsing).Content; \
         if($assetsHtml -match 'href=\"([^\"]*?/releases/download/[^\"]+?\\.zip)\"'){{ \
             $dl='https://github.com' + $matches[1] \
         }} else {{ throw 'ZIP-архив в релизе не найден' }}; \
         Invoke-WebRequest -Uri $dl -OutFile '{}' -UseBasicParsing; \
         if(Test-Path '{}'){{ Remove-Item '{}' -Recurse -Force }}; \
         Expand-Archive -Path '{}' -DestinationPath '{}' -Force; \
         Remove-Item '{}' -Force -ErrorAction SilentlyContinue; \
         $src='{}'; \
         $sub=Get-ChildItem '{}' -Directory | Select-Object -First 1; \
         if($sub -and -not (Test-Path (Join-Path '{}' 'service.bat'))){{ $src=$sub.FullName }}; \
         New-Item -ItemType Directory -Force -Path '{}' | Out-Null; \
         Get-ChildItem $src | Copy-Item -Destination '{}' -Recurse -Force; \
         Remove-Item '{}' -Recurse -Force -ErrorAction SilentlyContinue; \
         Set-Content -Path (Join-Path '{}' '.boooomar_version') -Value $tag -NoNewline; \
         Write-Output $tag",
        zip_path.display(),
        staging.display(),
        staging.display(),
        zip_path.display(),
        staging.display(),
        zip_path.display(),
        staging.display(),
        staging.display(),
        staging.display(),
        target_dir.display(),
        target_dir.display(),
        staging.display(),
        target_dir.display()
    );

    let tag = run_hidden_powershell(&ps)?;
    Ok(format!(
        "Zapret 2 NEXT ({}) готов в {}",
        tag.trim(),
        target_dir.display()
    ))
}

fn install_tgws_proxy(exe_path: &Path) -> Result<String, String> {
    let target_dir = exe_path
        .parent()
        .ok_or_else(|| "Некорректный путь TgWsProxy".to_string())?;
    fs::create_dir_all(target_dir).map_err(|e| format!("Ошибка создания папки: {}", e))?;
    let tmp_path = target_dir.join("TgWsProxy_windows.exe.tmp");

    let ps = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $resp=Invoke-WebRequest -Uri 'https://github.com/Flowseal/tg-ws-proxy/releases/latest' -UseBasicParsing; \
         $tag=($resp.BaseResponse.ResponseUri.AbsoluteUri -split '/')[-1]; \
         Invoke-WebRequest -Uri 'https://github.com/Flowseal/tg-ws-proxy/releases/latest/download/TgWsProxy_windows.exe' -OutFile '{}' -UseBasicParsing; \
         Move-Item -Path '{}' -Destination '{}' -Force; \
         if($tag){{ Set-Content -Path (Join-Path '{}' '.boooomar_version') -Value $tag -NoNewline }}; \
         Write-Output $tag",
        tmp_path.display(),
        tmp_path.display(),
        exe_path.display(),
        target_dir.display()
    );

    let tag = run_hidden_powershell(&ps)?;
    Ok(format!(
        "TgWsProxy ({}) готов в {}",
        tag.trim(),
        exe_path.display()
    ))
}

fn install_incy_vpn(base: &Path, target_dir: &Path) -> Result<String, String> {
    let zip_path = base.join("incy-windows-portable.zip");
    let staging = base.join("incy.staging");

    let ps = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $html=(Invoke-WebRequest -Uri 'https://github.com/INCY-DEV/incy-platforms/releases' -UseBasicParsing).Content; \
         if($html -match '/INCY-DEV/incy-platforms/releases/tag/(desktop-v[0-9A-Za-z._-]+)'){{ \
             $tag=$matches[1] \
         }} else {{ throw 'Desktop-релиз INCY не найден' }}; \
         $dl=\"https://github.com/INCY-DEV/incy-platforms/releases/download/$tag/incy-windows-portable.zip\"; \
         Invoke-WebRequest -Uri $dl -OutFile '{}' -UseBasicParsing; \
         if(Test-Path '{}'){{ Remove-Item '{}' -Recurse -Force }}; \
         Expand-Archive -Path '{}' -DestinationPath '{}' -Force; \
         Remove-Item '{}' -Force -ErrorAction SilentlyContinue; \
         $src='{}'; \
         $sub=Get-ChildItem '{}' -Directory | Select-Object -First 1; \
         if($sub -and -not (Test-Path (Join-Path '{}' 'incy.exe'))){{ $src=$sub.FullName }}; \
         New-Item -ItemType Directory -Force -Path '{}' | Out-Null; \
         Get-ChildItem $src | Copy-Item -Destination '{}' -Recurse -Force; \
         Remove-Item '{}' -Recurse -Force -ErrorAction SilentlyContinue; \
         Set-Content -Path (Join-Path '{}' '.boooomar_version') -Value $tag -NoNewline; \
         Write-Output $tag",
        zip_path.display(),
        staging.display(),
        staging.display(),
        zip_path.display(),
        staging.display(),
        zip_path.display(),
        staging.display(),
        staging.display(),
        staging.display(),
        target_dir.display(),
        target_dir.display(),
        staging.display(),
        target_dir.display()
    );

    let tag = run_hidden_powershell(&ps)?;
    Ok(format!(
        "INCY VPN ({}) готов в {}",
        tag.trim(),
        target_dir.display()
    ))
}

pub fn spawn_daily_update_check() -> Option<Receiver<UpdateCheckResult>> {
    let base = shared_apps_dir()?;
    let log_path = base.join("update_check.log");
    let today = current_day_stamp();

    if let Ok(raw) = fs::read_to_string(&log_path) {
        if let Some(cached) = parse_update_log(&raw, &today) {
            let (tx, rx) = mpsc::channel();
            let _ = tx.send(cached);
            return Some(rx);
        }
    }

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = run_update_check_sync(&base, &log_path, &today);
        let _ = tx.send(res);
    });
    Some(rx)
}

fn run_update_check_sync(base: &Path, log_path: &Path, today: &str) -> UpdateCheckResult {
    let _ = fs::create_dir_all(base);
    let mut res = UpdateCheckResult::default();

    let ps = r#"
$ErrorActionPreference='SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
$z=((Invoke-WebRequest -Uri 'https://github.com/Dunterbabochka/zapret2-next/releases/latest' -UseBasicParsing).BaseResponse.ResponseUri.AbsoluteUri -split '/')[-1]
$t=((Invoke-WebRequest -Uri 'https://github.com/Flowseal/tg-ws-proxy/releases/latest' -UseBasicParsing).BaseResponse.ResponseUri.AbsoluteUri -split '/')[-1]
$ih=(Invoke-WebRequest -Uri 'https://github.com/INCY-DEV/incy-platforms/releases' -UseBasicParsing).Content
$i=''
if($ih -match '/INCY-DEV/incy-platforms/releases/tag/(desktop-v[0-9A-Za-z._-]+)'){ $i=$matches[1] }
Write-Output "zapret=$z"
Write-Output "tgws=$t"
Write-Output "incy=$i"
"#;

    let zapret_dir = find_zapret_dir();
    let tgws_dir = find_tgws_exe().and_then(|p| p.parent().map(PathBuf::from));
    let incy_dir = find_incy_exe().and_then(|p| p.parent().map(PathBuf::from));

    if let Ok(out) = run_hidden_powershell(ps) {
        for line in out.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                let tag = v.trim().to_string();
                if tag.is_empty() {
                    continue;
                }
                match k {
                    "zapret" => {
                        res.latest_tags.push((ExtraToolId::Zapret2Next, tag.clone()));
                        if let Some(dir) = &zapret_dir {
                            if let Some(local_ver) = read_zapret_version(dir) {
                                if local_ver != tag {
                                    res.updates_available.push("Zapret 2 NEXT".to_string());
                                }
                            }
                        }
                    }
                    "tgws" => {
                        res.latest_tags.push((ExtraToolId::TgWsProxy, tag.clone()));
                        if let Some(dir) = &tgws_dir {
                            if let Some(local_ver) = read_local_version(dir) {
                                if local_ver != tag {
                                    res.updates_available.push("TgWsProxy".to_string());
                                }
                            }
                        }
                    }
                    "incy" => {
                        res.latest_tags.push((ExtraToolId::IncyVpn, tag.clone()));
                        if let Some(dir) = &incy_dir {
                            if let Some(local_ver) = read_local_version(dir) {
                                if local_ver != tag {
                                    res.updates_available.push("INCY VPN".to_string());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut log_body = format!("date={}\n", today);
    log_body.push_str(&format!("updates={}\n", res.updates_available.join(",")));
    for (id, tag) in &res.latest_tags {
        let key = match id {
            ExtraToolId::Zapret2Next => "zapret",
            ExtraToolId::TgWsProxy => "tgws",
            ExtraToolId::IncyVpn => "incy",
        };
        log_body.push_str(&format!("{}={}\n", key, tag));
    }
    let _ = fs::write(log_path, log_body);

    res
}

fn read_zapret_version(dir: &Path) -> Option<String> {
    if let Some(v) = read_local_version(dir) {
        return Some(v);
    }
    let raw = fs::read_to_string(dir.join(".service").join("version.txt")).ok()?;
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() {
        None
    } else if trimmed.starts_with('v') {
        Some(trimmed)
    } else {
        Some(format!("v{}", trimmed))
    }
}

fn read_local_version(dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(dir.join(".boooomar_version")).ok()?;
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn parse_update_log(raw: &str, today: &str) -> Option<UpdateCheckResult> {
    let mut same_day = false;
    let mut res = UpdateCheckResult::default();
    for line in raw.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        match k {
            "date" => {
                if v == today {
                    same_day = true;
                }
            }
            "updates" => {
                for item in v.split(',') {
                    let s = item.trim();
                    if !s.is_empty() {
                        res.updates_available.push(s.to_string());
                    }
                }
            }
            "zapret" => res
                .latest_tags
                .push((ExtraToolId::Zapret2Next, v.to_string())),
            "tgws" => res
                .latest_tags
                .push((ExtraToolId::TgWsProxy, v.to_string())),
            "incy" => res.latest_tags.push((ExtraToolId::IncyVpn, v.to_string())),
            _ => {}
        }
    }
    if same_day {
        Some(res)
    } else {
        None
    }
}

fn current_day_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    days.to_string()
}

fn run_hidden_powershell(script: &str) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);

    let output = cmd.output().map_err(|e| format!("Ошибка запуска: {}", e))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        let msg = err.lines().next().unwrap_or("Ошибка загрузки").trim();
        Err(format!("Не удалось скачать: {}", msg))
    }
}
