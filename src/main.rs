mod apps;
mod config;
mod extras;
mod process;
mod tgws;
mod ui;
mod vpn;
mod zapret;

use std::io::{self, Write};
use std::process::Command;
use std::sync::mpsc::Receiver;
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
use extras::{install_extra_tool, scan_extra_tools, shared_apps_dir};
use process::SystemSnapshot;
use tgws::{build_tg_proxy_link, config_dir as tgws_config_dir, query_tgws_status, start_tgws, stop_tgws};
use ui::{
    render, restore_terminal, AppState, ExtrasMenuItem, HitZone, MenuAction, Screen,
    EXTRAS_MENU_ITEMS, GITHUB_URL, MENU_ITEMS,
};
use vpn::{
    query_incy_status, restart_incy, set_active_server, spawn_ping_all, start_incy, stop_incy,
    PingState,
};
use zapret::{query_zapret_status, start_zapret_preset, stop_zapret};

fn main() -> io::Result<()> {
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

    loop {
        // Drain async VPN ping updates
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
                match state.screen {
                    Screen::Dashboard => {
                        let refresh_external = tick_count % 3 == 0;
                        snap.refresh(refresh_external);
                    }
                    Screen::Picker | Screen::Whitelist | Screen::ExtrasInstall => {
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
                    Screen::Dashboard => handle_dashboard_key(key, state, snap, whitelist),
                    Screen::Picker => {
                        handle_picker_key(key, state, snap, whitelist);
                        false
                    }
                    Screen::Whitelist => {
                        handle_whitelist_key(key, state, snap, whitelist);
                        false
                    }
                    Screen::ExtrasMenu => {
                        handle_extras_menu_key(key, state, snap, &mut ping_rx);
                        false
                    }
                    Screen::Zapret => {
                        handle_zapret_key(key, state, snap);
                        false
                    }
                    Screen::Vpn => {
                        handle_vpn_key(key, state, snap, &mut ping_rx);
                        false
                    }
                    Screen::TgWsProxy => {
                        handle_tgws_key(key, state, snap);
                        false
                    }
                    Screen::ExtrasInstall => {
                        handle_extras_key(key, state, snap);
                        false
                    }
                };

                if should_quit {
                    return Ok(());
                }
                dirty = true;
            }
            Event::Mouse(mouse) => {
                let (should_quit, changed) =
                    handle_mouse(mouse, state, snap, whitelist, &mut ping_rx);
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
            return execute_menu_action(state, snap, whitelist);
        }
        _ => {}
    }
    false
}

fn execute_menu_action(
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &WhitelistConfig,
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
                let report = snap.kill_groups(&targets, whitelist, preset.title());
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
            state.screen = Screen::Whitelist;
        }
        MenuAction::OpenExtras => {
            snap.refresh(false);
            refresh_extras_statuses(state, snap);
            state.extras_menu_idx = 0;
            state.screen = Screen::ExtrasMenu;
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
        Screen::ExtrasMenu => &state.hits.extras_menu_rows,
        Screen::Zapret => &state.hits.zapret_rows,
        Screen::Vpn => &state.hits.vpn_rows,
        Screen::TgWsProxy => &[],
        Screen::ExtrasInstall => &state.hits.extras_install_rows,
    }
}

fn go_back(state: &mut AppState) {
    state.status_note = None;
    state.hovered_row = None;
    state.hovered_github = false;
    match state.screen {
        Screen::Dashboard => {}
        Screen::Picker | Screen::Whitelist | Screen::ExtrasMenu => {
            state.screen = Screen::Dashboard;
        }
        Screen::Zapret | Screen::Vpn | Screen::TgWsProxy | Screen::ExtrasInstall => {
            state.screen = Screen::ExtrasMenu;
        }
    }
}

fn handle_mouse(
    mouse: MouseEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    whitelist: &mut WhitelistConfig,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
) -> (bool, bool) {
    match mouse.kind {
        MouseEventKind::Moved => {
            let new_gh = state
                .hits
                .github_link
                .map(|z| z.contains(mouse.column, mouse.row))
                .unwrap_or(false);
            let new_row = active_hit_list(state)
                .iter()
                .find(|z| z.contains(mouse.column, mouse.row))
                .map(|z| z.row);

            if new_gh != state.hovered_github || new_row != state.hovered_row {
                state.hovered_github = new_gh;
                state.hovered_row = new_row;
                return (false, true);
            }
            (false, false)
        }
        MouseEventKind::Down(MouseButton::Right) => {
            if state.screen != Screen::Dashboard {
                go_back(state);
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
                    let quit = execute_menu_action(state, snap, whitelist);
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
                    let mut keys: Vec<String> = snap
                        .groups
                        .iter()
                        .map(|g| g.group_key.clone())
                        .collect();
                    for saved in &whitelist.protected_keys {
                        if !keys.contains(saved) {
                            keys.push(saved.clone());
                        }
                    }
                    if let Some(k) = keys.get(idx) {
                        whitelist.toggle(k);
                    }
                    (false, true)
                }
                Screen::ExtrasMenu => {
                    state.extras_menu_idx = idx;
                    open_selected_extras_item(state, snap, ping_rx);
                    (false, true)
                }
                Screen::Zapret => {
                    state.zapret_idx = idx;
                    run_selected_zapret_preset(state, snap);
                    (false, true)
                }
                Screen::Vpn => {
                    state.vpn_idx = idx;
                    select_current_vpn_server(state, snap);
                    (false, true)
                }
                Screen::TgWsProxy => (false, false),
                Screen::ExtrasInstall => {
                    state.extras_idx = idx;
                    run_selected_extra_install(state, snap);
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
            Screen::TgWsProxy => (false, false),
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
                let len = snap.groups.len().max(whitelist.protected_keys.len());
                move_down(&mut state.whitelist_idx, len);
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
                    .map(|z| z.presets.len())
                    .unwrap_or(0);
                move_down(&mut state.zapret_idx, len);
                (false, true)
            }
            Screen::Vpn => {
                let len = state.filtered_vpn_indices().len();
                move_down(&mut state.vpn_idx, len);
                (false, true)
            }
            Screen::TgWsProxy => (false, false),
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
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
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
    let mut keys: Vec<String> = snap
        .groups
        .iter()
        .map(|g| g.group_key.clone())
        .collect();
    for saved in &whitelist.protected_keys {
        if !keys.contains(saved) {
            keys.push(saved.clone());
        }
    }

    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.whitelist_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.whitelist_idx, keys.len());
        }
        KeyCode::Char(' ') | KeyCode::Enter => {
            if let Some(k) = keys.get(state.whitelist_idx) {
                whitelist.toggle(k);
            }
        }
        _ => {}
    }
}

fn handle_extras_menu_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
) {
    let len = EXTRAS_MENU_ITEMS.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => {
            move_up(&mut state.extras_menu_idx);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.extras_menu_idx, len);
        }
        KeyCode::Enter => {
            open_selected_extras_item(state, snap, ping_rx);
        }
        _ => {}
    }
}

fn open_selected_extras_item(
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
) {
    let (item, _, _) = EXTRAS_MENU_ITEMS[state.extras_menu_idx];
    state.status_note = None;
    state.hovered_row = None;
    match item {
        ExtrasMenuItem::Zapret => {
            snap.refresh(false);
            state.zapret_status = Some(query_zapret_status(snap));
            state.zapret_idx = 0;
            state.zapret_scroll = 0;
            state.screen = Screen::Zapret;
        }
        ExtrasMenuItem::Vpn => {
            snap.refresh(false);
            let vpn = query_incy_status(snap);
            state.ping_anim_frame = 0;
            *ping_rx = Some(spawn_ping_all(&vpn.servers));
            state.vpn_status = Some(vpn);
            state.vpn_idx = 0;
            state.vpn_scroll = 0;
            state.vpn_search_mode = false;
            state.vpn_search_query.clear();
            state.screen = Screen::Vpn;
        }
        ExtrasMenuItem::TgWsProxy => {
            snap.refresh(false);
            state.tgws_status = Some(query_tgws_status(snap));
            state.screen = Screen::TgWsProxy;
        }
        ExtrasMenuItem::CheckAndInstall => {
            state.extras_tools = scan_extra_tools();
            state.extras_idx = 0;
            state.screen = Screen::ExtrasInstall;
        }
        ExtrasMenuItem::Back => {
            state.screen = Screen::Dashboard;
        }
    }
}

fn handle_zapret_key(key: KeyEvent, state: &mut AppState, snap: &mut SystemSnapshot) {
    let len = state
        .zapret_status
        .as_ref()
        .map(|z| z.presets.len())
        .unwrap_or(0);

    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.zapret_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.zapret_idx, len);
        }
        KeyCode::Enter => {
            run_selected_zapret_preset(state, snap);
        }
        KeyCode::Char('x') | KeyCode::Char('X') => {
            let root = state
                .zapret_status
                .as_ref()
                .and_then(|z| z.root_dir.clone());
            state.status_note = Some("Останавливаю Zapret...".to_string());
            let _ = render(state, snap, &WhitelistConfig::load());
            match stop_zapret(root.as_deref()) {
                Ok(msg) => state.status_note = Some(msg),
                Err(e) => state.status_note = Some(e),
            }
            snap.refresh(false);
            state.zapret_status = Some(query_zapret_status(snap));
        }
        _ => {}
    }
}

fn run_selected_zapret_preset(state: &mut AppState, snap: &mut SystemSnapshot) {
    let Some(z) = &state.zapret_status else {
        return;
    };
    let Some(root) = z.root_dir.clone() else {
        state.status_note = Some("Папка Zapret не найдена.".to_string());
        return;
    };
    let Some(preset) = z.presets.get(state.zapret_idx).cloned() else {
        return;
    };

    state.status_note = Some(format!("Запускаю Zapret ({})...", preset));
    let _ = render(state, snap, &WhitelistConfig::load());
    match start_zapret_preset(&root, &preset) {
        Ok(msg) => state.status_note = Some(msg),
        Err(e) => state.status_note = Some(e),
    }
    snap.refresh(false);
    state.zapret_status = Some(query_zapret_status(snap));
}

fn handle_vpn_key(
    key: KeyEvent,
    state: &mut AppState,
    snap: &mut SystemSnapshot,
    ping_rx: &mut Option<Receiver<(String, PingState)>>,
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
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.vpn_idx),
        KeyCode::Down | KeyCode::Char('j') => move_down(&mut state.vpn_idx, len),
        KeyCode::Char('/') => {
            state.vpn_search_mode = true;
        }
        KeyCode::Char('t') | KeyCode::Char('T') => {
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
            std::thread::sleep(Duration::from_millis(300));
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
        KeyCode::Char('p') | KeyCode::Char('P') => {
            if let Some(v) = state.vpn_status.as_mut() {
                for s in &mut v.servers {
                    s.ping = PingState::Pending;
                }
                state.ping_anim_frame = 0;
                *ping_rx = Some(spawn_ping_all(&v.servers));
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

fn select_current_vpn_server(state: &mut AppState, snap: &mut SystemSnapshot) {
    let filtered = state.filtered_vpn_indices();
    let Some(&srv_idx) = filtered.get(state.vpn_idx) else {
        return;
    };
    let Some(v) = state.vpn_status.as_mut() else {
        return;
    };
    let Some(db_path) = v.db_path.clone() else {
        state.status_note = Some("Не найден incy.db".to_string());
        return;
    };
    let srv = v.servers[srv_idx].clone();
    if let Err(e) = set_active_server(&db_path, &srv.id) {
        state.status_note = Some(e);
        return;
    }

    for (i, s) in v.servers.iter_mut().enumerate() {
        s.is_active = i == srv_idx;
    }
    v.active_server_name = Some(srv.name.clone());

    if let Some(exe) = v.exe_path.clone() {
        if v.app_running || v.tunnel_running {
            let _ = restart_incy(&exe);
            state.status_note = Some(format!(
                "Выбран сервер {} (INCY перезапущен).",
                ui::format_server_name(&srv.name)
            ));
        } else {
            let _ = start_incy(&exe);
            state.status_note = Some(format!(
                "Выбран сервер {} (INCY запущен).",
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
}

fn handle_tgws_key(key: KeyEvent, state: &mut AppState, snap: &mut SystemSnapshot) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
        KeyCode::Char('t') | KeyCode::Char('T') | KeyCode::Enter => {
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
                    "TgWsProxy не найден — скачай его в «Проверка и загрузка».".to_string(),
                );
            }
            std::thread::sleep(Duration::from_millis(250));
            snap.refresh(false);
            state.tgws_status = Some(query_tgws_status(snap));
        }
        KeyCode::Char('c') | KeyCode::Char('C') => {
            if let Some(cfg) = state.tgws_status.as_ref().and_then(|t| t.config.as_ref()) {
                if let Some(link) = build_tg_proxy_link(cfg) {
                    open_url(&link);
                    state.status_note = Some("Открываю прокси в Telegram...".to_string());
                } else {
                    state.status_note = Some("В config.json не указан secret.".to_string());
                }
            } else {
                state.status_note = Some("config.json не найден.".to_string());
            }
        }
        KeyCode::Char('o') | KeyCode::Char('O') => {
            if let Some(dir) = tgws_config_dir() {
                let _ = Command::new("explorer").arg(dir).spawn();
            }
        }
        _ => {}
    }
}

fn handle_extras_key(key: KeyEvent, state: &mut AppState, snap: &mut SystemSnapshot) {
    let len = state.extras_tools.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => go_back(state),
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') => move_up(&mut state.extras_idx),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') => {
            move_down(&mut state.extras_idx, len);
        }
        KeyCode::Enter => {
            run_selected_extra_install(state, snap);
        }
        KeyCode::Char('o') | KeyCode::Char('O') => {
            if let Some(dir) = shared_apps_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = Command::new("explorer").arg(dir).spawn();
            }
        }
        _ => {}
    }
}

fn run_selected_extra_install(state: &mut AppState, snap: &mut SystemSnapshot) {
    let Some(tool) = state.extras_tools.get(state.extras_idx).cloned() else {
        return;
    };
    state.status_note = Some(format!("Скачиваю {} с GitHub...", tool.name));
    let _ = render(state, snap, &WhitelistConfig::load());
    match install_extra_tool(tool.id) {
        Ok(msg) => state.status_note = Some(msg),
        Err(e) => state.status_note = Some(e),
    }
    state.extras_tools = scan_extra_tools();
}

fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(url).spawn();
    }
}
