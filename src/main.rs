mod apps;
mod config;
mod extras;
mod extras_cfg;
mod optimize;
mod process;
mod tgws;
mod ui;
mod vpn;
mod zapret;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen, SetSize, SetTitle},
    ExecutableCommand,
};

use config::WhitelistConfig;
use extras::{
    scan_extra_tools, spawn_daily_update_check, spawn_install_or_update, UpdateCheckResult,
};
use extras_cfg::{
    acquire_daemon_mutex, ensure_daemon_autostart, is_daemon_running, run_full_pc_scan,
    show_windows_toast, spawn_hotkey_listener, DiscoveredExtras, ExtrasConfig, SharedHotkeyState,
};
use optimize::{
    apply_with_backup, create_backup, list_enabled_startup_entries, open_backups_dir,
    restore_backup, OptimizePreset,
};
use process::{BoostPreset, SystemSnapshot};
use tgws::{
    build_tg_proxy_link, find_tgws_exe, open_proxy_in_telegram, query_tgws_status, start_tgws,
    stop_tgws,
};
use ui::{
    format_server_name, render, restore_terminal, AppState, ExtrasMenuItem, HitZone, MenuAction,
    Screen, EXTRAS_MENU_ITEMS, GITHUB_URL, MENU_ITEMS,
};
use vpn::{
    find_incy_exe, ping_active_server, query_incy_status, restart_incy, set_active_server,
    spawn_ping_all, start_incy, stop_incy, PingState,
};
use zapret::{
    find_zapret_dir, query_zapret_status, spawn_start_zapret, spawn_stop_zapret, start_zapret_sync,
    stop_zapret_sync,
};

fn main() -> io::Result<()> {
    if std::env::args().any(|a| a == "--hotkey-daemon") {
        run_hotkey_daemon();
        return Ok(());
    }

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = io::stdout().execute(DisableMouseCapture);
        let _ = io::stdout().execute(LeaveAlternateScreen);
        restore_terminal();
        default_hook(info);
    }));

    let mut stdout = io::stdout();
    stdout.execute(SetTitle("BoooMar — Game Booster"))?;
    let _ = stdout.execute(SetSize(108, 35));
    center_terminal_window();

    stdout.execute(EnterAlternateScreen)?;
    stdout.execute(EnableMouseCapture)?;
    terminal::enable_raw_mode()?;

    let mut whitelist = WhitelistConfig::load();
    let mut snap = SystemSnapshot::new();
    let mut state = AppState::new();

    if state.extras_cfg.daemon_autostart {
        let _ = ensure_daemon_autostart(true);
    }
    state.daemon_running = is_daemon_running();

    let result = run_loop(&mut state, &mut snap, &mut whitelist);

    let _ = stdout.execute(DisableMouseCapture);
    let _ = stdout.execute(LeaveAlternateScreen);
    restore_terminal();
    let _ = stdout.flush();

    result
}

#[cfg(target_os = "windows")]
fn center_terminal_window() {
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleWindow() -> isize;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn SystemParametersInfoW(
            ui_action: u32,
            ui_param: u32,
            pv_param: *mut Rect,
            f_win_ini: u32,
        ) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }

    const SPI_GETWORKAREA: u32 = 0x0030;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;

    std::thread::sleep(Duration::from_millis(30));
    unsafe {
        let mut hwnd = GetConsoleWindow();
        if hwnd == 0 || IsWindowVisible(hwnd) == 0 {
            hwnd = GetForegroundWindow();
        }
        if hwnd == 0 {
            return;
        }
        let mut win_rect = Rect::default();
        let mut work_rect = Rect::default();
        if GetWindowRect(hwnd, &mut win_rect) == 0
            || SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work_rect, 0) == 0
        {
            return;
        }
        let win_w = win_rect.right - win_rect.left;
        let win_h = win_rect.bottom - win_rect.top;
        let work_w = work_rect.right - work_rect.left;
        let work_h = work_rect.bottom - work_rect.top;
        let x = work_rect.left + (work_w - win_w) / 2;
        let y = work_rect.top + (work_h - win_h) / 2;
        let _ = SetWindowPos(hwnd, 0, x.max(0), y.max(0), 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
}

#[cfg(not(target_os = "windows"))]
fn center_terminal_window() {}

fn run_loop(
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &mut WhitelistConfig,
) -> io::Result<()> {
    let mut last_fast_tick = Instant::now();
    let mut tick_count: u64 = 0;
    let mut dirty = true;
    let mut ping_rx: Option<Receiver<(String, PingState)>> = None;
    let mut ping_cancel: Option<Arc<AtomicBool>> = None;
    let mut zapret_rx: Option<Receiver<Result<String, String>>> = None;
    let mut install_rx: Option<(String, Receiver<Result<String, String>>)> = None;
    let mut update_rx: Option<Receiver<UpdateCheckResult>> = spawn_daily_update_check();
    let mut opt_rx: Option<Receiver<Result<String, String>>> = None;
    let mut scan_rx: Option<Receiver<DiscoveredExtras>> = None;
    let mut switch_rx: Option<Receiver<(String, String)>> = None;
    let mut last_switch_done: Option<Instant> = None;

    let shared_hk = SharedHotkeyState::from_config(&state.extras_cfg);
    let hotkey_rx = spawn_hotkey_listener(Arc::clone(&shared_hk));

    loop {
        while hotkey_rx.try_recv().is_ok() {
            if is_daemon_running() {
                continue;
            }
            let cooldown = Duration::from_millis(state.extras_cfg.cooldown_ms);
            let in_cooldown = last_switch_done
                .map(|t| t.elapsed() < cooldown)
                .unwrap_or(false);
            if switch_rx.is_some() || in_cooldown {
                state.status_note =
                    Some("Переключение VPN↔Zapret ещё выполняется, подожди...".to_string());
                dirty = true;
            } else {
                state.hotkey_busy = true;
                state.status_note = Some("Переключаю VPN ↔ Zapret...".to_string());
                let cfg_clone = state.extras_cfg.clone();
                switch_rx = Some(spawn_switch_vpn_zapret(cfg_clone));
                dirty = true;
            }
        }

        if let Some(rx) = &switch_rx {
            if let Ok((title, body)) = rx.try_recv() {
                state.hotkey_busy = false;
                last_switch_done = Some(Instant::now());
                state.status_note = Some(format!("{} — {}", title, body));
                if state.extras_cfg.notifications_enabled {
                    show_windows_toast(&title, &body);
                }
                snap.refresh(false);
                refresh_extras_statuses(state, snap);
                switch_rx = None;
                dirty = true;
            }
        }

        if let Some(rx) = &scan_rx {
            if let Ok(found) = rx.try_recv() {
                let mut changed = false;
                if let Some(z) = found.zapret_dirs.first() {
                    state.extras_cfg.zapret_dir = Some(z.display().to_string());
                    changed = true;
                }
                if let Some((_, incy)) = found.vpn_exes.iter().find(|(n, _)| n == "INCY VPN") {
                    state.extras_cfg.incy_exe = Some(incy.display().to_string());
                    changed = true;
                }
                if let Some(tg) = found.tgws_exes.first() {
                    state.extras_cfg.tgws_exe = Some(tg.display().to_string());
                    changed = true;
                }
                if changed {
                    let _ = state.extras_cfg.save();
                }
                let vpn_names: Vec<String> = found
                    .vpn_exes
                    .iter()
                    .map(|(n, _)| n.clone())
                    .collect();
                state.discovered_summary = Some(format!(
                    "Найдено на ПК: Zapret: {} · VPN: {} ({}) · Proxy: {}",
                    found.zapret_dirs.len(),
                    found.vpn_exes.len(),
                    if vpn_names.is_empty() {
                        "—".to_string()
                    } else {
                        vpn_names.join(", ")
                    },
                    found.tgws_exes.len()
                ));
                state.status_note = Some("Поиск по ПК завершён.".to_string());
                snap.refresh(false);
                refresh_extras_statuses(state, snap);
                scan_rx = None;
                dirty = true;
            }
        }

        if let Some(rx) = &opt_rx {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(msg) => state.status_note = Some(msg),
                    Err(e) => state.status_note = Some(e),
                }
                state.startup_preview = list_enabled_startup_entries();
                opt_rx = None;
                dirty = true;
            }
        }

        if let Some((tool_name, rx)) = &install_rx {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(msg) => {
                        state
                            .update_info
                            .updates_available
                            .retain(|u| u != tool_name);
                        state.status_note = Some(msg);
                    }
                    Err(e) => state.status_note = Some(e),
                }
                state.extras_tools = scan_extra_tools(&state.update_info);
                install_rx = None;
                dirty = true;
            }
        }

        if let Some(rx) = &update_rx {
            if let Ok(upd) = rx.try_recv() {
                if !upd.updates_available.is_empty() && state.status_note.is_none() {
                    state.status_note = Some(format!(
                        "Доступны обновления ({}) — открой «Дополнительно».",
                        upd.updates_available.join(", ")
                    ));
                }
                state.update_info = upd;
                update_rx = None;
                dirty = true;
            }
        }

        if let Some(rx) = &zapret_rx {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(msg) => state.status_note = Some(msg),
                    Err(e) => state.status_note = Some(e),
                }
                snap.refresh(false);
                state.zapret_status = Some(query_zapret_status(snap));
                zapret_rx = None;
                dirty = true;
            }
        }

        if let Some(rx) = &ping_rx {
            let mut got_any = false;
            while let Ok((id, p_state)) = rx.try_recv() {
                if let Some(v) = state.vpn_status.as_mut() {
                    if let Some(srv) = v.servers.iter_mut().find(|s| s.id == id) {
                        srv.ping = p_state;
                    }
                }
                got_any = true;
            }
            let still_pending = state
                .vpn_status
                .as_ref()
                .map(|v| v.servers.iter().any(|s| s.ping == PingState::Pending))
                .unwrap_or(false);
            if !still_pending {
                ping_rx = None;
            }
            if got_any {
                dirty = true;
            }
        }

        if dirty {
            render(state, snap, whitelist)?;
            dirty = false;
        }

        if !event::poll(Duration::from_millis(220))? {
            if state.screen == Screen::Vpn && ping_rx.is_some() {
                state.ping_anim_frame = state.ping_anim_frame.wrapping_add(1);
                dirty = true;
            }
            if last_fast_tick.elapsed() >= Duration::from_millis(1500) {
                last_fast_tick = Instant::now();
                tick_count = tick_count.wrapping_add(1);
                if state.extras_cfg.reload_if_changed() {
                    shared_hk.update(&state.extras_cfg);
                }
                state.daemon_running = is_daemon_running();
                match state.screen {
                    Screen::Dashboard => {
                        let refresh_external = tick_count % 3 == 0;
                        snap.refresh(refresh_external);
                    }
                    Screen::Picker
                    | Screen::Whitelist
                    | Screen::ExtrasInstall
                    | Screen::Optimize
                    | Screen::OptimizeDetail => {
                        snap.refresh_ram_only();
                    }
                    Screen::ExtrasMenu => {
                        snap.refresh(false);
                        refresh_extras_statuses(state, snap);
                    }
                    Screen::Zapret => {
                        snap.refresh(false);
                        state.zapret_status = Some(query_zapret_status(snap));
                    }
                    Screen::Vpn => {
                        snap.refresh(false);
                        if let Some(prev) = state.vpn_status.as_mut() {
                            let fresh = query_incy_status(snap);
                            prev.app_running = fresh.app_running;
                            prev.tunnel_running = fresh.tunnel_running;
                        }
                    }
                    Screen::TgWsProxy => {
                        snap.refresh(false);
                        state.tgws_status = Some(query_tgws_status(snap));
                    }
                }
                dirty = true;
            }
            continue;
        }

        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    return Ok(());
                }

                let should_quit = match state.screen {
                    Screen::Dashboard => {
                        handle_dashboard_key(key, state, snap, whitelist, &mut scan_rx)
                    }
                    Screen::Picker => {
                        handle_picker_key(key, state, snap, whitelist);
                        false
                    }
                    Screen::Whitelist => {
                        handle_whitelist_key(key, state, snap, whitelist);
                        false
                    }
                    Screen::Optimize => {
                        handle_optimize_key(key, state);
                        false
                    }
                    Screen::OptimizeDetail => {
                        handle_optimize_detail_key(key, state, &mut opt_rx);
                        false
                    }
                    Screen::ExtrasMenu => {
                        handle_extras_menu_key(key, state, snap, &mut ping_rx, &mut ping_cancel);
                        false
                    }
                    Screen::Zapret => {
                        handle_zapret_key(key, state, snap, &mut zapret_rx);
                        false
                    }
                    Screen::Vpn => {
                        handle_vpn_key(key, state, snap, &mut ping_rx, &mut ping_cancel);
                        false
                    }
                    Screen::TgWsProxy => {
                        handle_tgws_key(key, state, snap);
                        false
                    }
                    Screen::ExtrasInstall => {
                        handle_extras_key(key, state, &mut install_rx);
                        false
                    }
                };

                if should_quit {
                    return Ok(());
                }
                dirty = true;
            }
            Event::Mouse(mouse) => {
                let (should_quit, changed) = handle_mouse(
                    mouse,
                    state,
                    snap,
                    whitelist,
                    &mut ping_rx,
                    &mut ping_cancel,
                    &mut zapret_rx,
                    &mut install_rx,
                    &mut opt_rx,
                    &mut scan_rx,
                );
                if should_quit {
                    return Ok(());
                }
                if changed {
                    dirty = true;
                }
            }
            Event::Resize(_, _) => {
                dirty = true;
            }
            _ => {}
        }
    }
}

fn move_up(idx: &mut usize) {
    *idx = idx.saturating_sub(1);
}

fn move_down(idx: &mut usize, len: usize) {
    if len > 0 && *idx + 1 < len {
        *idx += 1;
    }
}

fn refresh_extras_statuses(state: &mut AppState, snap: &SystemSnapshot) {
    state.zapret_status = Some(query_zapret_status(snap));
    state.vpn_status = Some(query_incy_status(snap));
    state.tgws_status = Some(query_tgws_status(snap));
}

fn handle_dashboard_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &WhitelistConfig,
    scan_rx: &mut Option<Receiver<DiscoveredExtras>>,
) -> bool {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => {
            move_up(&mut state.menu_idx);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.menu_idx, MENU_ITEMS.len());
        }
        KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
            return true;
        }
        KeyCode::Enter => {
            return execute_menu_action(state, snap, whitelist, scan_rx);
        }
        _ => {}
    }
    false
}

fn execute_menu_action(
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &WhitelistConfig,
    scan_rx: &mut Option<Receiver<DiscoveredExtras>>,
) -> bool {
    state.status_note = None;
    state.hovered_row = None;
    state.hovered_github = false;

    match MENU_ITEMS[state.menu_idx].action {
        MenuAction::Preset(preset) => {
            let targets = snap.targets_for_preset(preset, whitelist);
            if targets.is_empty() {
                state.last_report = None;
                state.status_note =
                    Some("Подходящих программ для закрытия не найдено.".to_string());
            } else {
                let run_mini_opt = preset == BoostPreset::MaxFps;
                let report =
                    snap.kill_groups_with_opt(&targets, whitelist, preset.title(), run_mini_opt);
                state.last_report = Some(report);
            }
        }
        MenuAction::OpenPicker => {
            snap.refresh(true);
            state.selected_keys.clear();
            state.search_mode = false;
            state.search_query.clear();
            state.picker_idx = 0;
            state.picker_scroll = 0;
            state.screen = Screen::Picker;
        }
        MenuAction::OpenWhitelist => {
            snap.refresh(true);
            state.whitelist_idx = 0;
            state.whitelist_scroll = 0;
            state.screen = Screen::Whitelist;
        }
        MenuAction::OpenOptimize => {
            state.optimize_idx = 0;
            state.optimize_action_idx = 0;
            state.screen = Screen::Optimize;
        }
        MenuAction::OpenExtras => {
            snap.refresh(false);
            refresh_extras_statuses(state, snap);
            state.daemon_running = is_daemon_running();
            state.extras_menu_idx = 0;
            state.screen = Screen::ExtrasMenu;
            let missing_any = state
                .zapret_status
                .as_ref()
                .and_then(|z| z.root_dir.as_ref())
                .is_none()
                || state
                    .vpn_status
                    .as_ref()
                    .and_then(|v| v.exe_path.as_ref())
                    .is_none()
                || state
                    .tgws_status
                    .as_ref()
                    .and_then(|t| t.exe_path.as_ref())
                    .is_none();
            if missing_any && scan_rx.is_none() {
                state.status_note =
                    Some("Ищу Zapret / VPN / Proxy в фоне...".to_string());
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(run_full_pc_scan());
                });
                *scan_rx = Some(rx);
            }
        }
        MenuAction::Quit => return true,
    }
    false
}

fn active_hit_list(state: &AppState) -> &[HitZone] {
    match state.screen {
        Screen::Dashboard => &state.hits.menu_rows,
        Screen::Picker => &state.hits.picker_rows,
        Screen::Whitelist => &state.hits.whitelist_rows,
        Screen::Optimize => &state.hits.optimize_rows,
        Screen::OptimizeDetail => &state.hits.optimize_action_rows,
        Screen::ExtrasMenu => &state.hits.extras_menu_rows,
        Screen::Zapret => &state.hits.zapret_rows,
        Screen::Vpn => &state.hits.vpn_rows,
        Screen::TgWsProxy => &state.hits.tgws_rows,
        Screen::ExtrasInstall => &state.hits.extras_install_rows,
    }
}

fn go_back(
    state: &mut AppState,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
    ping_cancel: &mut Option<Arc<AtomicBool>>,
) {
    if let Some(cancel) = ping_cancel.take() {
        cancel.store(true, Ordering::Relaxed);
    }
    *ping_rx = None;
    state.status_note = None;
    state.hovered_row = None;
    state.hovered_github = false;
    state.hovered_vpn_toggle = false;
    match state.screen {
        Screen::Dashboard => {}
        Screen::Picker | Screen::Whitelist | Screen::Optimize | Screen::ExtrasMenu => {
            state.screen = Screen::Dashboard;
        }
        Screen::OptimizeDetail => {
            state.screen = Screen::Optimize;
        }
        Screen::Zapret | Screen::Vpn | Screen::TgWsProxy | Screen::ExtrasInstall => {
            state.screen = Screen::ExtrasMenu;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_mouse(
    mouse: MouseEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &mut WhitelistConfig,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
    ping_cancel: &mut Option<Arc<AtomicBool>>,
    zapret_rx: &mut Option<Receiver<Result<String, String>>>,
    install_rx: &mut Option<(String, Receiver<Result<String, String>>)>,
    opt_rx: &mut Option<Receiver<Result<String, String>>>,
    scan_rx: &mut Option<Receiver<DiscoveredExtras>>,
) -> (bool, bool) {
    match mouse.kind {
        MouseEventKind::Moved => {
            let new_gh = state
                .hits
                .github_link
                .map(|z| z.contains(mouse.column, mouse.row))
                .unwrap_or(false);
            let new_vpn_toggle = state
                .hits
                .vpn_toggle_btn
                .map(|z| z.contains(mouse.column, mouse.row))
                .unwrap_or(false);
            let new_row = active_hit_list(state)
                .iter()
                .find(|z| z.contains(mouse.column, mouse.row))
                .map(|z| z.row);

            if new_gh != state.hovered_github
                || new_vpn_toggle != state.hovered_vpn_toggle
                || new_row != state.hovered_row
            {
                state.hovered_github = new_gh;
                state.hovered_vpn_toggle = new_vpn_toggle;
                state.hovered_row = new_row;
                return (false, true);
            }
            (false, false)
        }
        MouseEventKind::Down(MouseButton::Right) => {
            if state.screen != Screen::Dashboard {
                go_back(state, ping_rx, ping_cancel);
                return (false, true);
            }
            (false, false)
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(gh) = state.hits.github_link {
                if gh.contains(mouse.column, mouse.row) {
                    open_url(GITHUB_URL);
                    state.status_note = Some("Открываю GitHub в браузере...".to_string());
                    return (false, true);
                }
            }
            if let Some(vpn_btn) = state.hits.vpn_toggle_btn {
                if vpn_btn.contains(mouse.column, mouse.row) {
                    toggle_incy_vpn(state, snap);
                    return (false, true);
                }
            }
            if let Some(z_btn) = state.hits.zapret_toggle_btn {
                if z_btn.contains(mouse.column, mouse.row) {
                    toggle_zapret_quick(state, zapret_rx);
                    return (false, true);
                }
            }
            if let Some(t_btn) = state.hits.tgws_toggle_btn {
                if t_btn.contains(mouse.column, mouse.row) {
                    state.tgws_idx = 0;
                    execute_tgws_action(state, snap);
                    return (false, true);
                }
            }
            if let Some(cfg_btn) = state.hits.extras_config_btn {
                if cfg_btn.contains(mouse.column, mouse.row) {
                    state.extras_cfg.open_in_editor();
                    state.status_note = Some(format!(
                        "Конфиг открыт в Блокноте: {}",
                        extras_cfg::config_path().display()
                    ));
                    return (false, true);
                }
            }
            if let Some(scan_btn) = state.hits.extras_scan_btn {
                if scan_btn.contains(mouse.column, mouse.row) {
                    if scan_rx.is_none() {
                        state.status_note =
                            Some("Сканирую ПК в поисках Zapret / VPN / Proxy...".to_string());
                        let (tx, rx) = mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(run_full_pc_scan());
                        });
                        *scan_rx = Some(rx);
                    }
                    return (false, true);
                }
            }
            if let Some(d_btn) = state.hits.extras_daemon_btn {
                if d_btn.contains(mouse.column, mouse.row) {
                    state.extras_cfg.daemon_autostart = !state.extras_cfg.daemon_autostart;
                    let _ = state.extras_cfg.save();
                    match ensure_daemon_autostart(state.extras_cfg.daemon_autostart) {
                        Ok(msg) => state.status_note = Some(msg),
                        Err(e) => state.status_note = Some(e),
                    }
                    state.daemon_running = is_daemon_running();
                    return (false, true);
                }
            }

            let hit_idx = active_hit_list(state)
                .iter()
                .find(|z| z.contains(mouse.column, mouse.row))
                .map(|z| z.index);

            let Some(idx) = hit_idx else {
                return (false, false);
            };

            match state.screen {
                Screen::Dashboard => {
                    state.menu_idx = idx;
                    let quit = execute_menu_action(state, snap, whitelist, scan_rx);
                    (quit, true)
                }
                Screen::Picker => {
                    state.picker_idx = idx;
                    let filtered = state.filtered_groups(snap);
                    if let Some(g) = filtered.get(idx) {
                        let k = &g.group_key;
                        if state.selected_keys.contains(k) {
                            state.selected_keys.remove(k);
                        } else {
                            state.selected_keys.insert(k.clone());
                        }
                    }
                    (false, true)
                }
                Screen::Whitelist => {
                    state.whitelist_idx = idx;
                    if let Some(g) = snap.groups.get(idx) {
                        whitelist.toggle(&g.group_key);
                    }
                    (false, true)
                }
                Screen::Optimize => {
                    state.optimize_idx = idx;
                    open_selected_optimize_item(state);
                    (false, true)
                }
                Screen::OptimizeDetail => {
                    state.optimize_action_idx = idx;
                    execute_optimize_action(state, opt_rx);
                    (false, true)
                }
                Screen::ExtrasMenu => {
                    state.extras_menu_idx = idx;
                    open_selected_extras_item(state, snap, ping_rx, ping_cancel);
                    (false, true)
                }
                Screen::Zapret => {
                    state.zapret_idx = idx;
                    run_selected_zapret_item(state, zapret_rx);
                    (false, true)
                }
                Screen::Vpn => {
                    state.vpn_idx = idx;
                    select_current_vpn_server(state, snap);
                    (false, true)
                }
                Screen::TgWsProxy => {
                    state.tgws_idx = idx;
                    execute_tgws_action(state, snap);
                    (false, true)
                }
                Screen::ExtrasInstall => {
                    state.extras_idx = idx;
                    run_selected_extra_install(state, install_rx);
                    (false, true)
                }
            }
        }
        MouseEventKind::ScrollUp => match state.screen {
            Screen::Dashboard => {
                move_up(&mut state.menu_idx);
                (false, true)
            }
            Screen::Picker => {
                move_up(&mut state.picker_idx);
                (false, true)
            }
            Screen::Whitelist => {
                move_up(&mut state.whitelist_idx);
                (false, true)
            }
            Screen::Optimize => {
                move_up(&mut state.optimize_idx);
                (false, true)
            }
            Screen::OptimizeDetail => {
                move_up(&mut state.optimize_action_idx);
                (false, true)
            }
            Screen::ExtrasMenu => {
                move_up(&mut state.extras_menu_idx);
                (false, true)
            }
            Screen::Zapret => {
                move_up(&mut state.zapret_idx);
                (false, true)
            }
            Screen::Vpn => {
                move_up(&mut state.vpn_idx);
                (false, true)
            }
            Screen::TgWsProxy => {
                move_up(&mut state.tgws_idx);
                (false, true)
            }
            Screen::ExtrasInstall => {
                move_up(&mut state.extras_idx);
                (false, true)
            }
        },
        MouseEventKind::ScrollDown => match state.screen {
            Screen::Dashboard => {
                move_down(&mut state.menu_idx, MENU_ITEMS.len());
                (false, true)
            }
            Screen::Picker => {
                let len = state.filtered_groups(snap).len();
                move_down(&mut state.picker_idx, len);
                (false, true)
            }
            Screen::Whitelist => {
                move_down(&mut state.whitelist_idx, snap.groups.len());
                (false, true)
            }
            Screen::Optimize => {
                move_down(&mut state.optimize_idx, OptimizePreset::ALL.len() + 1);
                (false, true)
            }
            Screen::OptimizeDetail => {
                move_down(&mut state.optimize_action_idx, 5);
                (false, true)
            }
            Screen::ExtrasMenu => {
                move_down(&mut state.extras_menu_idx, EXTRAS_MENU_ITEMS.len());
                (false, true)
            }
            Screen::Zapret => {
                let len = state
                    .zapret_status
                    .as_ref()
                    .map(|z| z.presets.len() + if z.is_running { 1 } else { 0 })
                    .unwrap_or(0);
                move_down(&mut state.zapret_idx, len);
                (false, true)
            }
            Screen::Vpn => {
                let len = state.filtered_vpn_indices().len();
                move_down(&mut state.vpn_idx, len);
                (false, true)
            }
            Screen::TgWsProxy => {
                move_down(&mut state.tgws_idx, 3);
                (false, true)
            }
            Screen::ExtrasInstall => {
                move_down(&mut state.extras_idx, state.extras_tools.len());
                (false, true)
            }
        },
        _ => (false, false),
    }
}

fn handle_picker_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &WhitelistConfig,
) {
    if state.search_mode {
        match key.code {
            KeyCode::Esc => {
                state.search_mode = false;
                state.search_query.clear();
                state.picker_idx = 0;
            }
            KeyCode::Enter => {
                state.search_mode = false;
            }
            KeyCode::Backspace => {
                state.search_query.pop();
                state.picker_idx = 0;
            }
            KeyCode::Char(c) => {
                state.search_query.push(c);
                state.picker_idx = 0;
            }
            _ => {}
        }
        return;
    }

    let filtered_keys: Vec<String> = state
        .filtered_groups(snap)
        .into_iter()
        .map(|g| g.group_key.clone())
        .collect();

    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::Dashboard;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.picker_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.picker_idx, filtered_keys.len());
        }
        KeyCode::Char(' ') => {
            if let Some(k) = filtered_keys.get(state.picker_idx) {
                if state.selected_keys.contains(k) {
                    state.selected_keys.remove(k);
                } else {
                    state.selected_keys.insert(k.clone());
                }
            }
        }
        KeyCode::Char('a') | KeyCode::Char('A') => {
            let non_wl: Vec<String> = filtered_keys
                .iter()
                .filter(|k| !whitelist.is_whitelisted(k))
                .cloned()
                .collect();
            let all_selected = !non_wl.is_empty()
                && non_wl.iter().all(|k| state.selected_keys.contains(k));
            if all_selected {
                for k in non_wl {
                    state.selected_keys.remove(&k);
                }
            } else {
                for k in non_wl {
                    state.selected_keys.insert(k);
                }
            }
        }
        KeyCode::Char('/') => {
            state.search_mode = true;
        }
        KeyCode::Enter => {
            let targets: Vec<String> = if !state.selected_keys.is_empty() {
                state.selected_keys.iter().cloned().collect()
            } else if let Some(k) = filtered_keys.get(state.picker_idx) {
                vec![k.clone()]
            } else {
                Vec::new()
            };

            if !targets.is_empty() {
                let report = snap.kill_groups(&targets, whitelist, "Поштучное закрытие");
                state.selected_keys.clear();
                state.last_report = Some(report);
                state.screen = Screen::Dashboard;
            }
        }
        _ => {}
    }
}

fn handle_whitelist_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &SystemSnapshot,
    whitelist: &mut WhitelistConfig,
) {
    let len = snap.groups.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::Dashboard;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.whitelist_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.whitelist_idx, len);
        }
        KeyCode::Char(' ') | KeyCode::Enter => {
            if let Some(g) = snap.groups.get(state.whitelist_idx) {
                whitelist.toggle(&g.group_key);
            }
        }
        _ => {}
    }
}

fn handle_optimize_key(key: KeyEvent, state: &mut AppState) {
    let len = OptimizePreset::ALL.len() + 1;
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::Dashboard;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.optimize_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.optimize_idx, len);
        }
        KeyCode::Enter => open_selected_optimize_item(state),
        _ => {}
    }
}

fn open_selected_optimize_item(state: &mut AppState) {
    state.status_note = None;
    state.hovered_row = None;
    if state.optimize_idx >= OptimizePreset::ALL.len() {
        state.screen = Screen::Dashboard;
        return;
    }
    let preset = OptimizePreset::ALL[state.optimize_idx];
    if preset == OptimizePreset::FastStartupVbs {
        state.startup_preview = list_enabled_startup_entries();
    }
    state.optimize_action_idx = 0;
    state.screen = Screen::OptimizeDetail;
}

fn handle_optimize_detail_key(
    key: KeyEvent,
    state: &mut AppState,
    opt_rx: &mut Option<Receiver<Result<String, String>>>,
) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::Optimize;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => {
            move_up(&mut state.optimize_action_idx);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.optimize_action_idx, 5);
        }
        KeyCode::Enter => execute_optimize_action(state, opt_rx),
        _ => {}
    }
}

fn execute_optimize_action(
    state: &mut AppState,
    opt_rx: &mut Option<Receiver<Result<String, String>>>,
) {
    if opt_rx.is_some() {
        state.status_note = Some("Дождись завершения текущей операции...".to_string());
        return;
    }
    let preset = OptimizePreset::ALL
        .get(state.optimize_idx)
        .copied()
        .unwrap_or(OptimizePreset::FastStartupVbs);

    match state.optimize_action_idx {
        0 => {
            state.status_note = Some("Создаю бэкап...".to_string());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(create_backup(preset));
            });
            *opt_rx = Some(rx);
        }
        1 => {
            state.status_note = Some("Делаю бэкап и применяю изменения...".to_string());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(apply_with_backup(preset));
            });
            *opt_rx = Some(rx);
        }
        2 => {
            state.status_note = Some("Восстанавливаю бэкап...".to_string());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(restore_backup(preset));
            });
            *opt_rx = Some(rx);
        }
        3 => {
            open_backups_dir();
            state.status_note = Some("Открыл папку бэкапов в Проводнике.".to_string());
        }
        4 => {
            state.screen = Screen::Optimize;
            state.status_note = None;
        }
        _ => {}
    }
}

fn toggle_zapret_quick(
    state: &mut AppState,
    zapret_rx: &mut Option<Receiver<Result<String, String>>>,
) {
    let Some(z) = &state.zapret_status else {
        return;
    };
    if z.is_running {
        let root = z.root_dir.clone();
        state.status_note = Some("Останавливаю Zapret...".to_string());
        *zapret_rx = Some(spawn_stop_zapret(root));
        return;
    }
    let Some(root) = z.root_dir.clone() else {
        state.status_note = Some("Папка Zapret не найдена — нажми «Поиск по ПК».".to_string());
        return;
    };
    let preset = z
        .saved_preset
        .clone()
        .or_else(|| z.presets.first().cloned())
        .unwrap_or_else(|| "general".to_string());
    state.status_note = Some(format!("Запускаю Zapret ({})...", preset));
    *zapret_rx = Some(spawn_start_zapret(root, preset));
}

fn spawn_switch_vpn_zapret(cfg: ExtrasConfig) -> Receiver<(String, String)> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut snap = SystemSnapshot::new();
        let vpn_st = query_incy_status(&snap);
        let zap_st = query_zapret_status(&snap);
        let vpn_on = vpn_st.app_running || vpn_st.tunnel_running;
        let zap_on = zap_st.is_running;

        if vpn_on {
            let _ = stop_incy();
            std::thread::sleep(Duration::from_millis(500));
            let root = cfg
                .zapret_dir
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(find_zapret_dir);
            if let Some(r) = root {
                let preset = cfg
                    .zapret_last_preset
                    .or(cfg.zapret_saved_bat)
                    .or_else(|| zap_st.presets.first().cloned())
                    .unwrap_or_else(|| "general".to_string());
                match start_zapret_sync(&r, &preset) {
                    Ok(_) => {
                        let _ = tx.send((
                            "BoooMar · Zapret включён".to_string(),
                            format!("Готово! Активен: {} (VPN выключен)", preset),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(("BoooMar · Ошибка Zapret".to_string(), e));
                    }
                }
            } else {
                let _ = tx.send((
                    "BoooMar · VPN выключен".to_string(),
                    "Папка Zapret не найдена на ПК.".to_string(),
                ));
            }
        } else {
            if zap_on {
                let _ = stop_zapret_sync(zap_st.root_dir.as_deref());
                std::thread::sleep(Duration::from_millis(450));
            }
            let incy = cfg
                .incy_exe
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(find_incy_exe);
            if let Some(exe) = incy {
                let _ = start_incy(&exe);
                std::thread::sleep(Duration::from_millis(900));
                snap.refresh(false);
                let fresh = query_incy_status(&snap);
                let info = ping_active_server(&fresh);
                let body = match info {
                    Some((srv, Some(ms))) => {
                        format!(
                            "Готово! Сервер: {} · Пинг: {} ms",
                            format_server_name(&srv),
                            ms
                        )
                    }
                    Some((srv, None)) => {
                        format!(
                            "Готово! Сервер: {} · Пинг: n/a",
                            format_server_name(&srv)
                        )
                    }
                    None => "Готово! INCY VPN запущен.".to_string(),
                };
                let _ = tx.send(("BoooMar · VPN включён".to_string(), body));
            } else {
                let _ = tx.send((
                    "BoooMar · INCY не найден".to_string(),
                    "Открой «Дополнительно» и нажми «Поиск по ПК».".to_string(),
                ));
            }
        }
    });
    rx
}

fn handle_extras_menu_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
    ping_cancel: &mut Option<Arc<AtomicBool>>,
) {
    let len = EXTRAS_MENU_ITEMS.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            go_back(state, ping_rx, ping_cancel);
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => {
            move_up(&mut state.extras_menu_idx);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.extras_menu_idx, len);
        }
        KeyCode::Enter => {
            open_selected_extras_item(state, snap, ping_rx, ping_cancel);
        }
        _ => {}
    }
}

fn open_selected_extras_item(
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
    ping_cancel: &mut Option<Arc<AtomicBool>>,
) {
    let (item, _, _) = EXTRAS_MENU_ITEMS[state.extras_menu_idx];
    state.status_note = None;
    state.hovered_row = None;
    match item {
        ExtrasMenuItem::Zapret => {
            if find_zapret_dir().is_none() {
                state.status_note = Some(
                    "Zapret не установлен — открой «Скачать программы» ниже.".to_string(),
                );
                return;
            }
            snap.refresh(false);
            state.zapret_status = Some(query_zapret_status(snap));
            state.zapret_idx = 0;
            state.zapret_scroll = 0;
            state.screen = Screen::Zapret;
        }
        ExtrasMenuItem::Vpn => {
            if find_incy_exe().is_none() {
                state.status_note = Some(
                    "INCY VPN не установлен — открой «Скачать программы» ниже.".to_string(),
                );
                return;
            }
            snap.refresh(false);
            state.zapret_status = Some(query_zapret_status(snap));
            let vpn = query_incy_status(snap);
            state.ping_anim_frame = 0;
            if let Some(old_c) = ping_cancel.take() {
                old_c.store(true, Ordering::Relaxed);
            }
            let cancel = Arc::new(AtomicBool::new(false));
            *ping_rx = Some(spawn_ping_all(&vpn.servers, Arc::clone(&cancel)));
            *ping_cancel = Some(cancel);
            state.vpn_status = Some(vpn);
            state.vpn_idx = 0;
            state.vpn_scroll = 0;
            state.vpn_search_mode = false;
            state.vpn_search_query.clear();
            state.screen = Screen::Vpn;
        }
        ExtrasMenuItem::TgWsProxy => {
            if find_tgws_exe().is_none() {
                state.status_note = Some(
                    "TgWsProxy не установлен — открой «Скачать программы» ниже.".to_string(),
                );
                return;
            }
            snap.refresh(false);
            state.tgws_status = Some(query_tgws_status(snap));
            state.tgws_idx = 0;
            state.screen = Screen::TgWsProxy;
        }
        ExtrasMenuItem::CheckAndInstall => {
            state.extras_tools = scan_extra_tools(&state.update_info);
            state.extras_idx = 0;
            state.screen = Screen::ExtrasInstall;
        }
        ExtrasMenuItem::Back => {
            state.screen = Screen::Dashboard;
        }
    }
}

fn handle_zapret_key(
    key: KeyEvent,
    state: &mut AppState,
    _snap: &mut SystemSnapshot,
    zapret_rx: &mut Option<Receiver<Result<String, String>>>,
) {
    let len = state
        .zapret_status
        .as_ref()
        .map(|z| z.presets.len() + if z.is_running { 1 } else { 0 })
        .unwrap_or(0);

    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::ExtrasMenu;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.zapret_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.zapret_idx, len);
        }
        KeyCode::Enter => {
            run_selected_zapret_item(state, zapret_rx);
        }
        KeyCode::Char('x') | KeyCode::Char('X') => {
            let root = state
                .zapret_status
                .as_ref()
                .and_then(|z| z.root_dir.clone());
            state.status_note = Some("Останавливаю Zapret...".to_string());
            *zapret_rx = Some(spawn_stop_zapret(root));
        }
        _ => {}
    }
}

fn run_selected_zapret_item(
    state: &mut AppState,
    zapret_rx: &mut Option<Receiver<Result<String, String>>>,
) {
    let Some(z) = &state.zapret_status else {
        return;
    };
    let root_opt = z.root_dir.clone();
    let extra_stop = if z.is_running { 1 } else { 0 };

    if z.is_running && state.zapret_idx == 0 {
        state.status_note = Some("Останавливаю Zapret...".to_string());
        *zapret_rx = Some(spawn_stop_zapret(root_opt));
        return;
    }

    let Some(root) = root_opt else {
        state.status_note = Some("Папка Zapret не найдена.".to_string());
        return;
    };
    let preset_idx = state.zapret_idx.saturating_sub(extra_stop);
    let Some(preset) = z.presets.get(preset_idx).cloned() else {
        return;
    };

    let already_active = z.is_running
        && z.active_preset
            .as_deref()
            .map(|a| a.eq_ignore_ascii_case(&preset))
            .unwrap_or(false);
    if already_active {
        state.status_note = Some("Останавливаю Zapret...".to_string());
        *zapret_rx = Some(spawn_stop_zapret(Some(root)));
        return;
    }

    state.status_note = Some(format!("Запускаю Zapret ({})...", preset));
    *zapret_rx = Some(spawn_start_zapret(root, preset));
}

fn handle_vpn_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
    ping_cancel: &mut Option<Arc<AtomicBool>>,
) {
    if state.vpn_search_mode {
        match key.code {
            KeyCode::Esc => {
                state.vpn_search_mode = false;
                state.vpn_search_query.clear();
                state.vpn_idx = 0;
            }
            KeyCode::Enter => {
                state.vpn_search_mode = false;
            }
            KeyCode::Backspace => {
                state.vpn_search_query.pop();
                state.vpn_idx = 0;
            }
            KeyCode::Char(c) => {
                state.vpn_search_query.push(c);
                state.vpn_idx = 0;
            }
            _ => {}
        }
        return;
    }

    let len = state.filtered_vpn_indices().len();

    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            go_back(state, ping_rx, ping_cancel);
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.vpn_idx),
        KeyCode::Down | KeyCode::Char('j') => move_down(&mut state.vpn_idx, len),
        KeyCode::Char('/') => {
            state.vpn_search_mode = true;
        }
        KeyCode::Char('t') | KeyCode::Char('T') => {
            toggle_incy_vpn(state, snap);
        }
        KeyCode::Char('p') | KeyCode::Char('P') => {
            if let Some(v) = state.vpn_status.as_mut() {
                for s in &mut v.servers {
                    s.ping = PingState::Pending;
                }
                state.ping_anim_frame = 0;
                if let Some(old_c) = ping_cancel.take() {
                    old_c.store(true, Ordering::Relaxed);
                }
                let cancel = Arc::new(AtomicBool::new(false));
                *ping_rx = Some(spawn_ping_all(&v.servers, Arc::clone(&cancel)));
                *ping_cancel = Some(cancel);
                state.status_note = Some("Проверяю пинг серверов...".to_string());
            }
        }
        KeyCode::Char('s') | KeyCode::Char('S') => {
            if let Some(v) = state.vpn_status.as_mut() {
                v.servers.sort_by_key(|s| match s.ping {
                    PingState::Ok(ms) => (0, ms),
                    PingState::Pending => (1, u32::MAX),
                    PingState::Na => (2, u32::MAX),
                });
                state.vpn_idx = 0;
                state.vpn_scroll = 0;
                state.status_note = Some("Серверы отсортированы по пингу.".to_string());
            }
        }
        KeyCode::Enter => {
            select_current_vpn_server(state, snap);
        }
        _ => {}
    }
}

fn toggle_incy_vpn(state: &mut AppState, snap: &mut SystemSnapshot) {
    let (running, exe) = if let Some(v) = &state.vpn_status {
        (v.app_running || v.tunnel_running, v.exe_path.clone())
    } else {
        (false, None)
    };
    if running {
        let _ = stop_incy();
        state.status_note = Some("INCY VPN выключен.".to_string());
    } else if let Some(path) = exe {
        match start_incy(&path) {
            Ok(msg) => state.status_note = Some(msg),
            Err(e) => state.status_note = Some(e),
        }
    } else {
        state.status_note = Some("INCY не найден в C:\\Program Files\\INCY".to_string());
    }
    std::thread::sleep(Duration::from_millis(250));
    snap.refresh(false);
    let mut fresh = query_incy_status(snap);
    if let Some(old) = &state.vpn_status {
        for srv in fresh.servers.iter_mut() {
            if let Some(prev) = old.servers.iter().find(|p| p.id == srv.id) {
                srv.ping = prev.ping;
            }
        }
    }
    state.vpn_status = Some(fresh);
}

fn select_current_vpn_server(state: &mut AppState, snap: &mut SystemSnapshot) {
    let filtered = state.filtered_vpn_indices();
    let Some(&srv_idx) = filtered.get(state.vpn_idx) else {
        return;
    };
    let Some(v) = state.vpn_status.as_mut() else {
        return;
    };

    let srv = v.servers[srv_idx].clone();
    let was_running = v.app_running || v.tunnel_running;

    if srv.is_active && was_running {
        let _ = stop_incy();
        state.status_note = Some("INCY VPN выключен.".to_string());
        std::thread::sleep(Duration::from_millis(250));
        snap.refresh(false);
        let fresh = query_incy_status(snap);
        v.app_running = fresh.app_running;
        v.tunnel_running = fresh.tunnel_running;
        return;
    }

    let Some(db_path) = v.db_path.clone() else {
        state.status_note = Some("Не найден incy.db".to_string());
        return;
    };
    if let Err(e) = set_active_server(&db_path, &srv.id) {
        state.status_note = Some(e);
        return;
    }

    for (i, s) in v.servers.iter_mut().enumerate() {
        s.is_active = i == srv_idx;
    }
    v.active_server_name = Some(srv.name.clone());

    if let Some(exe) = v.exe_path.clone() {
        if was_running {
            let _ = restart_incy(&exe);
            state.status_note = Some(format!(
                "Выбран сервер {} (INCY перезапущен, окно свернётся в трей).",
                ui::format_server_name(&srv.name)
            ));
        } else {
            let _ = start_incy(&exe);
            state.status_note = Some(format!(
                "Выбран сервер {} (INCY запущен, окно свернётся в трей).",
                ui::format_server_name(&srv.name)
            ));
        }
    } else {
        state.status_note = Some(format!(
            "Выбран сервер {}.",
            ui::format_server_name(&srv.name)
        ));
    }

    std::thread::sleep(Duration::from_millis(250));
    snap.refresh(false);
    let fresh = query_incy_status(snap);
    v.app_running = fresh.app_running;
    v.tunnel_running = fresh.tunnel_running;
}

fn handle_tgws_key(key: KeyEvent, state: &mut AppState, snap: &mut SystemSnapshot) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::ExtrasMenu;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.tgws_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.tgws_idx, 3);
        }
        KeyCode::Enter => {
            execute_tgws_action(state, snap);
        }
        KeyCode::Char('t') | KeyCode::Char('T') => {
            state.tgws_idx = 0;
            execute_tgws_action(state, snap);
        }
        KeyCode::Char('c') | KeyCode::Char('C') => {
            state.tgws_idx = 1;
            execute_tgws_action(state, snap);
        }
        _ => {}
    }
}

fn execute_tgws_action(state: &mut AppState, snap: &mut SystemSnapshot) {
    match state.tgws_idx {
        0 => {
            let (running, exe) = if let Some(t) = &state.tgws_status {
                (t.is_running, t.exe_path.clone())
            } else {
                (false, None)
            };
            if running {
                let _ = stop_tgws();
                state.status_note = Some("TgWsProxy остановлен.".to_string());
            } else if let Some(path) = exe {
                match start_tgws(&path) {
                    Ok(msg) => state.status_note = Some(msg),
                    Err(e) => state.status_note = Some(e),
                }
            } else {
                state.status_note = Some(
                    "TgWsProxy не найден — скачай его в «Скачать программы».".to_string(),
                );
            }
            std::thread::sleep(Duration::from_millis(250));
            snap.refresh(false);
            state.tgws_status = Some(query_tgws_status(snap));
        }
        1 => {
            if let Some(cfg) = state.tgws_status.as_ref().and_then(|t| t.config.as_ref()) {
                if let Some(link) = build_tg_proxy_link(cfg) {
                    match open_proxy_in_telegram(snap, &link) {
                        Ok(msg) => state.status_note = Some(msg),
                        Err(e) => state.status_note = Some(e),
                    }
                } else {
                    state.status_note = Some("В config.json не указан secret.".to_string());
                }
            } else {
                state.status_note = Some("config.json не найден.".to_string());
            }
        }
        2 => {
            state.screen = Screen::ExtrasMenu;
            state.status_note = None;
        }
        _ => {}
    }
}

fn handle_extras_key(
    key: KeyEvent,
    state: &mut AppState,
    install_rx: &mut Option<(String, Receiver<Result<String, String>>)>,
) {
    let len = state.extras_tools.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
            state.screen = Screen::ExtrasMenu;
            state.status_note = None;
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.extras_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.extras_idx, len);
        }
        KeyCode::Enter => {
            run_selected_extra_install(state, install_rx);
        }
        _ => {}
    }
}

fn run_selected_extra_install(
    state: &mut AppState,
    install_rx: &mut Option<(String, Receiver<Result<String, String>>)>,
) {
    if install_rx.is_some() {
        state.status_note = Some("Дождись завершения текущей загрузки...".to_string());
        return;
    }
    let Some(tool) = state.extras_tools.get(state.extras_idx).cloned() else {
        return;
    };
    if let Some(existing) = &tool.installed_path {
        if !tool.has_update {
            state.status_note = Some(format!(
                "{} уже установлен ({}) — обновление не требуется.",
                tool.name,
                existing.display()
            ));
            return;
        }
        state.status_note = Some(format!("Обновляю {} в {}...", tool.name, existing.display()));
    } else {
        state.status_note = Some(format!("Скачиваю {} с GitHub...", tool.name));
    }

    let rx = spawn_install_or_update(tool.clone());
    *install_rx = Some((tool.name.to_string(), rx));
}

fn run_hotkey_daemon() {
    let Some(_mutex) = acquire_daemon_mutex() else {
        return;
    };
    let mut cfg = ExtrasConfig::load();
    let shared_hk = SharedHotkeyState::from_config(&cfg);
    let hotkey_rx = spawn_hotkey_listener(Arc::clone(&shared_hk));
    let mut switch_rx: Option<Receiver<(String, String)>> = None;
    let mut last_done: Option<Instant> = None;
    let mut last_reload = Instant::now();

    loop {
        if last_reload.elapsed() >= Duration::from_secs(2) {
            last_reload = Instant::now();
            if cfg.reload_if_changed() {
                shared_hk.update(&cfg);
            }
        }

        if let Some(rx) = &switch_rx {
            if let Ok((title, body)) = rx.try_recv() {
                last_done = Some(Instant::now());
                if cfg.notifications_enabled {
                    show_windows_toast(&title, &body);
                }
                switch_rx = None;
            }
        }

        while hotkey_rx.try_recv().is_ok() {
            let cooldown = Duration::from_millis(cfg.cooldown_ms);
            let in_cd = last_done.map(|t| t.elapsed() < cooldown).unwrap_or(false);
            if switch_rx.is_none() && !in_cd {
                switch_rx = Some(spawn_switch_vpn_zapret(cfg.clone()));
            }
        }

        std::thread::sleep(Duration::from_millis(60));
    }
}

fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(url).spawn();
    }
}
