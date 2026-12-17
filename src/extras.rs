use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::tgws::find_tgws_exe;
use crate::vpn::find_incy_exe;
use crate::zapret::find_zapret_dir;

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
    pub can_auto_install: bool,
}

pub fn scan_extra_tools() -> Vec<ExtraToolEntry> {
    vec![
        ExtraToolEntry {
            id: ExtraToolId::Zapret2Next,
            name: "Zapret 2 NEXT",
            description: "Обход блокировок (Dunterbabochka/zapret2-next)",
            installed_path: find_zapret_dir(),
            can_auto_install: true,
        },
        ExtraToolEntry {
            id: ExtraToolId::TgWsProxy,
            name: "TgWsProxy",
            description: "Локальный WS-прокси для Telegram (Flowseal/tg-ws-proxy)",
            installed_path: find_tgws_exe(),
            can_auto_install: true,
        },
        ExtraToolEntry {
            id: ExtraToolId::IncyVpn,
            name: "INCY VPN",
            description: "VLESS/Xray VPN-клиент",
            installed_path: find_incy_exe(),
            can_auto_install: false,
        },
    ]
}

pub fn install_extra_tool(id: ExtraToolId) -> Result<String, String> {
    let base = shared_apps_dir().ok_or_else(|| "Не найдена папка AppData\\Local".to_string())?;
    fs::create_dir_all(&base).map_err(|e| format!("Не удалось создать папку: {}", e))?;

    match id {
        ExtraToolId::Zapret2Next => install_zapret2_next(&base),
        ExtraToolId::TgWsProxy => install_tgws_proxy(&base),
        ExtraToolId::IncyVpn => {
            Err("INCY VPN устанавливается через свой инсталлятор (не на GitHub).".to_string())
        }
    }
}

fn install_zapret2_next(base: &std::path::Path) -> Result<String, String> {
    let target_dir = base.join("zapret2-next");
    let zip_path = base.join("zapret2-next-latest.zip");

    let ps = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $rel=Invoke-RestMethod -Uri 'https://api.github.com/repos/Dunterbabochka/zapret2-next/releases/latest' -Headers @{{'User-Agent'='BoooMar'}}; \
         $asset=$rel.assets | Where-Object {{ $_.name -like '*.zip' }} | Select-Object -First 1; \
         if(-not $asset){{ throw 'ZIP-архив в релизе не найден' }}; \
         Invoke-WebRequest -Uri $asset.browser_download_url -OutFile '{}'; \
         if(Test-Path '{}'){{ Remove-Item '{}' -Recurse -Force }}; \
         Expand-Archive -Path '{}' -DestinationPath '{}' -Force; \
         Remove-Item '{}' -Force -ErrorAction SilentlyContinue; \
         $sub=Get-ChildItem '{}' -Directory | Select-Object -First 1; \
         if($sub -and -not (Test-Path (Join-Path '{}' 'service.bat'))){{ \
             Get-ChildItem $sub.FullName | Move-Item -Destination '{}' -Force; \
             Remove-Item $sub.FullName -Recurse -Force -ErrorAction SilentlyContinue \
         }}; \
         Write-Output $rel.tag_name",
        zip_path.display(),
        target_dir.display(),
        target_dir.display(),
        zip_path.display(),
        target_dir.display(),
        zip_path.display(),
        target_dir.display(),
        target_dir.display(),
        target_dir.display()
    );

    let tag = run_hidden_powershell(&ps)?;
    Ok(format!(
        "Zapret 2 NEXT ({}) установлен в {}",
        tag.trim(),
        target_dir.display()
    ))
}

fn install_tgws_proxy(base: &std::path::Path) -> Result<String, String> {
    let target_dir = base.join("TgWsProxy");
    fs::create_dir_all(&target_dir).map_err(|e| format!("Ошибка создания папки: {}", e))?;
    let exe_path = target_dir.join("TgWsProxy_windows.exe");

    let ps = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $rel=Invoke-RestMethod -Uri 'https://api.github.com/repos/Flowseal/tg-ws-proxy/releases/latest' -Headers @{{'User-Agent'='BoooMar'}}; \
         $asset=$rel.assets | Where-Object {{ $_.name -eq 'TgWsProxy_windows.exe' }} | Select-Object -First 1; \
         if(-not $asset){{ throw 'TgWsProxy_windows.exe в релизе не найден' }}; \
         Invoke-WebRequest -Uri $asset.browser_download_url -OutFile '{}'; \
         Write-Output $rel.tag_name",
        exe_path.display()
    );

    let tag = run_hidden_powershell(&ps)?;
    Ok(format!(
        "TgWsProxy ({}) скачан в {}",
        tag.trim(),
        exe_path.display()
    ))
}

fn run_hidden_powershell(script: &str) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script]);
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
