use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};

use crate::process::SystemSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingState {
    Pending,
    Ok(u32),
    Na,
}

#[derive(Debug, Clone)]
pub struct IncyServer {
    pub id: String,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub protocol: String,
    pub is_active: bool,
    pub ping: PingState,
}

#[derive(Debug, Clone)]
pub struct IncyStatus {
    pub exe_path: Option<PathBuf>,
    pub db_path: Option<PathBuf>,
    pub app_running: bool,
    pub tunnel_running: bool,
    pub active_server_name: Option<String>,
    pub servers: Vec<IncyServer>,
}

pub fn find_incy_exe() -> Option<PathBuf> {
    if let Some(shared) = crate::extras::shared_apps_dir() {
        let p = shared.join("INCY").join("incy.exe");
        if p.exists() {
            return Some(p);
        }
    }
    let p = PathBuf::from(r"C:\Program Files\INCY\incy.exe");
    if p.exists() {
        Some(p)
    } else {
        crate::extras_cfg::quick_find_incy()
    }
}

pub fn find_incy_db() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let p = PathBuf::from(local).join("incy").join("incy.db");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

pub fn query_incy_status(snap: &SystemSnapshot) -> IncyStatus {
    let exe_path = find_incy_exe();
    let db_path = find_incy_db();

    let mut app_running = false;
    let mut tunnel_running = false;
    for proc_ in snap.sys.processes().values() {
        let name = proc_.name().to_string_lossy().to_ascii_lowercase();
        if name == "incy.exe" {
            app_running = true;
        } else if name == "incy-worker.exe" {
            tunnel_running = true;
        }
    }

    let servers = db_path
        .as_deref()
        .map(load_servers_from_db)
        .unwrap_or_default();

    let active_server_name = servers
        .iter()
        .find(|s| s.is_active)
        .map(|s| s.name.clone());

    IncyStatus {
        exe_path,
        db_path,
        app_running,
        tunnel_running,
        active_server_name,
        servers,
    }
}

fn load_servers_from_db(db_path: &std::path::Path) -> Vec<IncyServer> {
    let Ok(conn) = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };

    let Ok(mut stmt) = conn.prepare(
        "SELECT id, name, address, port, proxyProtocol, isActive
         FROM servers
         ORDER BY orderIndex ASC, name ASC",
    ) else {
        return Vec::new();
    };

    let rows = stmt.query_map([], |row| {
        Ok(IncyServer {
            id: row.get(0)?,
            name: row.get(1)?,
            address: row.get(2)?,
            port: row.get::<_, i64>(3).unwrap_or(443).clamp(1, 65535) as u16,
            protocol: row.get(4)?,
            is_active: row.get::<_, i64>(5).unwrap_or(0) != 0,
            ping: PingState::Pending,
        })
    });

    match rows {
        Ok(iter) => iter.flatten().collect(),
        Err(_) => Vec::new(),
    }
}

pub fn set_active_server(db_path: &std::path::Path, server_id: &str) -> Result<(), String> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Не удалось открыть incy.db: {}", e))?;

    conn.execute("UPDATE servers SET isActive = 0", [])
        .map_err(|e| format!("Ошибка БД: {}", e))?;
    conn.execute(
        "UPDATE servers SET isActive = 1 WHERE id = ?1",
        [server_id],
    )
    .map_err(|e| format!("Ошибка БД: {}", e))?;

    Ok(())
}

/// Start INCY and automatically close its GUI window once it appears so it stays in the tray.
pub fn start_incy(exe_path: &std::path::Path) -> Result<String, String> {
    let child = Command::new(exe_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Не удалось запустить INCY: {}", e))?;

    let pid = child.id();
    std::thread::spawn(move || {
        auto_minimize_incy_window(pid);
    });

    Ok("INCY VPN запущен (окно свернётся в трей).".to_string())
}

/// Kill `incy.exe` first (so it doesn't respawn `incy-worker.exe`), then `incy-worker.exe`.
pub fn stop_incy() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    for target in ["incy.exe", "incy-worker.exe"] {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/IM", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x08000000);
        let _ = cmd.status();
    }
    Ok("INCY VPN выключен.".to_string())
}

pub fn restart_incy(exe_path: &std::path::Path) -> Result<String, String> {
    let _ = stop_incy();
    std::thread::sleep(Duration::from_millis(350));
    start_incy(exe_path)
}

#[cfg(target_os = "windows")]
fn auto_minimize_incy_window(target_pid: u32) {
    use std::sync::atomic::{AtomicBool, Ordering};

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
            l_param: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
    }

    const WM_CLOSE: u32 = 0x0010;
    const SW_HIDE: i32 = 0;

    #[link(name = "user32")]
    extern "system" {
        fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
    }

    struct SearchCtx {
        pid: u32,
        closed: AtomicBool,
    }

    unsafe extern "system" fn enum_cb(hwnd: isize, l_param: isize) -> i32 {
        let ctx = &*(l_param as *const SearchCtx);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut win_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut win_pid);
        let mut buf = [0u16; 64];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let title = if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };

        if win_pid == ctx.pid || title.eq_ignore_ascii_case("INCY") {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
            ctx.closed.store(true, Ordering::Relaxed);
            return 0;
        }
        1
    }

    let ctx = SearchCtx {
        pid: target_pid,
        closed: AtomicBool::new(false),
    };
    let ptr = (&ctx as *const SearchCtx) as isize;

    for _ in 0..350 {
        std::thread::sleep(Duration::from_millis(20));
        unsafe {
            EnumWindows(enum_cb, ptr);
        }
        if ctx.closed.load(Ordering::Relaxed) {
            break;
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn auto_minimize_incy_window(_target_pid: u32) {}

/// Spawn non-blocking background TCP ping workers and stream `(server_id, PingState)` updates.
pub fn spawn_ping_all(
    servers: &[IncyServer],
    cancel: Arc<AtomicBool>,
) -> Receiver<(String, PingState)> {
    let (tx, rx) = mpsc::channel();
    let targets: Vec<(String, String, u16)> = servers
        .iter()
        .map(|s| (s.id.clone(), s.address.clone(), s.port))
        .collect();

    std::thread::spawn(move || {
        let queue = Mutex::new(targets);
        let worker_count = 16;
        std::thread::scope(|s| {
            for _ in 0..worker_count {
                let cancel_ref = &cancel;
                s.spawn(|| loop {
                    if cancel_ref.load(Ordering::Relaxed) {
                        break;
                    }
                    let item = {
                        let mut q = queue.lock().unwrap();
                        q.pop()
                    };
                    let Some((id, host, port)) = item else { break };
                    let state = match tcp_ping(&host, port, Duration::from_millis(1200)) {
                        Ok(ms) => PingState::Ok(ms),
                        Err(()) => PingState::Na,
                    };
                    if cancel_ref.load(Ordering::Relaxed) || tx.send((id, state)).is_err() {
                        break;
                    }
                });
            }
        });
    });

    rx
}

pub fn ping_active_server(status: &IncyStatus) -> Option<(String, Option<u32>)> {
    let srv = status
        .servers
        .iter()
        .find(|s| s.is_active)
        .or_else(|| status.servers.first())?;
    let ms = tcp_ping(&srv.address, srv.port, Duration::from_millis(1200)).ok();
    Some((srv.name.clone(), ms))
}

fn tcp_ping(host: &str, port: u16, timeout: Duration) -> Result<u32, ()> {
    let addr_str = format!("{}:{}", host, port);
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|_| ())?
        .next()
        .ok_or(())?;

    let start = Instant::now();
    TcpStream::connect_timeout(&addr, timeout).map_err(|_| ())?;
    Ok(start.elapsed().as_millis().min(u32::MAX as u128) as u32)
}
