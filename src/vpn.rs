use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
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
    let p = PathBuf::from(r"C:\Program Files\INCY\incy.exe");
    if p.exists() {
        Some(p)
    } else {
        None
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

pub fn start_incy(exe_path: &std::path::Path) -> Result<String, String> {
    Command::new(exe_path)
        .spawn()
        .map_err(|e| format!("Не удалось запустить INCY: {}", e))?;
    Ok("INCY VPN запущен.".to_string())
}

pub fn stop_incy() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    for target in ["incy-worker.exe", "incy.exe"] {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/IM", target]);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x08000000);
        let _ = cmd.output();
    }
    Ok("INCY VPN остановлен.".to_string())
}

pub fn restart_incy(exe_path: &std::path::Path) -> Result<String, String> {
    let _ = stop_incy();
    std::thread::sleep(Duration::from_millis(350));
    start_incy(exe_path)
}

/// Spawn non-blocking background TCP ping workers and stream `(server_id, PingState)` updates.
pub fn spawn_ping_all(servers: &[IncyServer]) -> Receiver<(String, PingState)> {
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
                s.spawn(|| loop {
                    let item = {
                        let mut q = queue.lock().unwrap();
                        q.pop()
                    };
                    let Some((id, host, port)) = item else { break };
                    let state = match tcp_ping(&host, port, Duration::from_millis(1200)) {
                        Ok(ms) => PingState::Ok(ms),
                        Err(()) => PingState::Na,
                    };
                    if tx.send((id, state)).is_err() {
                        break;
                    }
                });
            }
        });
    });

    rx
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
