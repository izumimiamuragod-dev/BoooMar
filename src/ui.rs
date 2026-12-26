use std::collections::BTreeSet;
use std::io::{self, BufWriter, Write};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    style::{Attribute, Color, ResetColor, SetAttribute, SetForegroundColor},
    terminal::{self, Clear, ClearType},
    QueueableCommand,
};

use crate::config::WhitelistConfig;
use crate::extras::{shared_apps_dir, ExtraToolEntry, UpdateCheckResult};
use crate::extras_cfg::ExtrasConfig;
use crate::optimize::{OptimizePreset, StartupEntry};
use crate::process::{format_bytes, AppGroup, BoostPreset, KillReport, SystemSnapshot};
use crate::tgws::TgWsStatus;
use crate::vpn::{IncyStatus, PingState};
use crate::zapret::ZapretStatus;

pub const GITHUB_URL: &str = "https://github.com/izumimiamuragod-dev";
pub const GITHUB_LABEL: &str = "github.com/izumimiamuragod-dev";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Picker,
    Whitelist,
    Optimize,
    OptimizeDetail,
    ExtrasMenu,
    Zapret,
    Vpn,
    TgWsProxy,
    ExtrasInstall,
}

#[derive(Debug, Clone, Copy)]
pub enum MenuAction {
    Preset(BoostPreset),
    OpenPicker,
    OpenWhitelist,
    OpenOptimize,
    OpenExtras,
    Quit,
}

pub struct MenuItemDef {
    pub action: MenuAction,
    pub label: &'static str,
    pub category: Option<&'static str>,
}

pub const MENU_ITEMS: &[MenuItemDef] = &[
    MenuItemDef {
        action: MenuAction::Preset(BoostPreset::AllExceptDiscordAndSteam),
        label: "Всё кроме Discord и Steam",
        category: Some("Пресеты"),
    },
    MenuItemDef {
        action: MenuAction::Preset(BoostPreset::AllExceptDiscord),
        label: "Всё кроме Discord",
        category: None,
    },
    MenuItemDef {
        action: MenuAction::Preset(BoostPreset::MaxFps),
        label: "Закрыть всё",
        category: None,
    },
    MenuItemDef {
        action: MenuAction::Preset(BoostPreset::LightClean),
        label: "Лёгкая очистка",
        category: None,
    },
    MenuItemDef {
        action: MenuAction::OpenPicker,
        label: "Выбрать программы поштучно",
        category: Some("Управление"),
    },
    MenuItemDef {
        action: MenuAction::OpenWhitelist,
        label: "Настроить исключения (Whitelist)",
        category: None,
    },
    MenuItemDef {
        action: MenuAction::OpenOptimize,
        label: "Оптимизация",
        category: None,
    },
    MenuItemDef {
        action: MenuAction::OpenExtras,
        label: "Дополнительно",
        category: None,
    },
    MenuItemDef {
        action: MenuAction::Quit,
        label: "Выход",
        category: Some("Система"),
    },
];

#[derive(Debug, Clone, Copy)]
pub enum ExtrasMenuItem {
    Zapret,
    Vpn,
    TgWsProxy,
    CheckAndInstall,
    Back,
}

pub const EXTRAS_MENU_ITEMS: &[(ExtrasMenuItem, &str, &str)] = &[
    (
        ExtrasMenuItem::Zapret,
        "Zapret",
        "Обход блокировок (winws2)",
    ),
    (
        ExtrasMenuItem::Vpn,
        "VPN (INCY)",
        "VLESS/Xray VPN и пинг серверов",
    ),
    (
        ExtrasMenuItem::TgWsProxy,
        "TgWsProxy",
        "Локальный WS-прокси для Telegram",
    ),
    (
        ExtrasMenuItem::CheckAndInstall,
        "Проверка и загрузка программ",
        "Наличие и скачивание в общую папку",
    ),
    (ExtrasMenuItem::Back, "← Назад", "Вернуться в главное меню"),
];

#[derive(Debug, Clone, Copy)]
pub struct HitZone {
    pub row: u16,
    pub col_start: u16,
    pub col_end: u16,
    pub index: usize,
}

impl HitZone {
    pub fn contains(self, col: u16, row: u16) -> bool {
        row == self.row && col >= self.col_start && col < self.col_end
    }
}

#[derive(Debug, Default)]
pub struct HitZones {
    pub github_link: Option<HitZone>,
    pub menu_rows: Vec<HitZone>,
    pub picker_rows: Vec<HitZone>,
    pub whitelist_rows: Vec<HitZone>,
    pub optimize_rows: Vec<HitZone>,
    pub optimize_action_rows: Vec<HitZone>,
    pub extras_menu_rows: Vec<HitZone>,
    pub extras_config_btn: Option<HitZone>,
    pub extras_scan_btn: Option<HitZone>,
    pub extras_daemon_btn: Option<HitZone>,
    pub zapret_toggle_btn: Option<HitZone>,
    pub zapret_rows: Vec<HitZone>,
    pub vpn_toggle_btn: Option<HitZone>,
    pub vpn_rows: Vec<HitZone>,
    pub tgws_toggle_btn: Option<HitZone>,
    pub tgws_rows: Vec<HitZone>,
    pub extras_install_rows: Vec<HitZone>,
}

impl HitZones {
    pub fn clear(&mut self) {
        self.github_link = None;
        self.menu_rows.clear();
        self.picker_rows.clear();
        self.whitelist_rows.clear();
        self.optimize_rows.clear();
        self.optimize_action_rows.clear();
        self.extras_menu_rows.clear();
        self.extras_config_btn = None;
        self.extras_scan_btn = None;
        self.extras_daemon_btn = None;
        self.zapret_toggle_btn = None;
        self.zapret_rows.clear();
        self.vpn_toggle_btn = None;
        self.vpn_rows.clear();
        self.tgws_toggle_btn = None;
        self.tgws_rows.clear();
        self.extras_install_rows.clear();
    }
}

pub struct AppState {
    pub screen: Screen,
    pub menu_idx: usize,
    pub picker_idx: usize,
    pub picker_scroll: usize,
    pub selected_keys: BTreeSet<String>,
    pub search_mode: bool,
    pub search_query: String,
    pub whitelist_idx: usize,
    pub whitelist_scroll: usize,
    pub optimize_idx: usize,
    pub optimize_action_idx: usize,
    pub startup_preview: Vec<StartupEntry>,
    pub extras_menu_idx: usize,
    pub extras_cfg: ExtrasConfig,
    pub hotkey_busy: bool,
    pub daemon_running: bool,
    pub discovered_summary: Option<String>,
    pub zapret_status: Option<ZapretStatus>,
    pub zapret_idx: usize,
    pub zapret_scroll: usize,
    pub vpn_status: Option<IncyStatus>,
    pub vpn_idx: usize,
    pub vpn_scroll: usize,
    pub vpn_search_mode: bool,
    pub vpn_search_query: String,
    pub ping_anim_frame: usize,
    pub tgws_status: Option<TgWsStatus>,
    pub tgws_idx: usize,
    pub extras_tools: Vec<ExtraToolEntry>,
    pub extras_idx: usize,
    pub update_info: UpdateCheckResult,
    pub last_report: Option<KillReport>,
    pub status_note: Option<String>,
    pub hovered_github: bool,
    pub hovered_vpn_toggle: bool,
    pub hovered_row: Option<u16>,
    pub hits: HitZones,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            screen: Screen::Dashboard,
            menu_idx: 0,
            picker_idx: 0,
            picker_scroll: 0,
            selected_keys: BTreeSet::new(),
            search_mode: false,
            search_query: String::new(),
            whitelist_idx: 0,
            whitelist_scroll: 0,
            optimize_idx: 0,
            optimize_action_idx: 0,
            startup_preview: Vec::new(),
            extras_menu_idx: 0,
            extras_cfg: ExtrasConfig::load(),
            hotkey_busy: false,
            daemon_running: false,
            discovered_summary: None,
            zapret_status: None,
            zapret_idx: 0,
            zapret_scroll: 0,
            vpn_status: None,
            vpn_idx: 0,
            vpn_scroll: 0,
            vpn_search_mode: false,
            vpn_search_query: String::new(),
            ping_anim_frame: 0,
            tgws_status: None,
            tgws_idx: 0,
            extras_tools: Vec::new(),
            extras_idx: 0,
            update_info: UpdateCheckResult::default(),
            last_report: None,
            status_note: None,
            hovered_github: false,
            hovered_vpn_toggle: false,
            hovered_row: None,
            hits: HitZones::default(),
        }
    }

    pub fn filtered_groups<'a>(&self, snap: &'a SystemSnapshot) -> Vec<&'a AppGroup> {
        let q = self.search_query.trim().to_ascii_lowercase();
        snap.groups
            .iter()
            .filter(|g| {
                if q.is_empty() {
                    return true;
                }
                g.display_name.to_ascii_lowercase().contains(&q)
                    || g.group_key.contains(&q)
                    || g.category.label().to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn filtered_vpn_indices(&self) -> Vec<usize> {
        let Some(vpn) = &self.vpn_status else {
            return Vec::new();
        };
        let q = self.vpn_search_query.trim().to_lowercase();
        vpn.servers
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                if q.is_empty() {
                    return true;
                }
                let formatted = format_server_name(&s.name).to_lowercase();
                formatted.contains(&q)
                    || s.address.to_lowercase().contains(&q)
                    || s.protocol.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }
}

pub fn render(
    state: &mut AppState,
    snap: &SystemSnapshot,
    whitelist: &WhitelistConfig,
) -> io::Result<()> {
    let (term_w, term_h) = terminal::size().unwrap_or((104, 34));
    let box_w = (term_w as usize).saturating_sub(2).clamp(68, 106);

    state.hits.clear();

    let stdout = io::stdout();
    let mut out = BufWriter::with_capacity(8192, stdout.lock());

    out.write_all(b"\x1b[?2026h")?;
    out.queue(Hide)?;
    out.queue(MoveTo(0, 0))?;

    match state.screen {
        Screen::Dashboard => render_dashboard(&mut out, state, snap, whitelist, box_w)?,
        Screen::Picker => render_picker(&mut out, state, snap, whitelist, box_w, term_h as usize)?,
        Screen::Whitelist => {
            render_whitelist(&mut out, state, snap, whitelist, box_w, term_h as usize)?
        }
        Screen::Optimize => render_optimize(&mut out, state, box_w)?,
        Screen::OptimizeDetail => render_optimize_detail(&mut out, state, box_w)?,
        Screen::ExtrasMenu => render_extras_menu(&mut out, state, box_w)?,
        Screen::Zapret => render_zapret(&mut out, state, box_w, term_h as usize)?,
        Screen::Vpn => render_vpn(&mut out, state, box_w, term_h as usize)?,
        Screen::TgWsProxy => render_tgws(&mut out, state, box_w)?,
        Screen::ExtrasInstall => render_extras(&mut out, state, box_w)?,
    }

    out.queue(Clear(ClearType::FromCursorDown))?;
    out.write_all(b"\x1b[?2026l")?;
    out.flush()
}

fn render_dashboard<W: Write>(
    out: &mut W,
    state: &mut AppState,
    snap: &SystemSnapshot,
    whitelist: &WhitelistConfig,
    box_w: usize,
) -> io::Result<()> {
    let mut row: u16 = 0;

    draw_box_top(out, box_w, "BoooMar", "Game Booster & Process Manager")?;
    row += 1;

    let ram_pct = if snap.total_ram > 0 {
        (snap.used_ram as f64 / snap.total_ram as f64) * 100.0
    } else {
        0.0
    };
    let ram_free = snap.total_ram.saturating_sub(snap.used_ram);
    let ram_color = if ram_pct >= 80.0 {
        Color::Red
    } else if ram_pct >= 60.0 {
        Color::Yellow
    } else {
        Color::Green
    };
    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "System RAM")?;
        w.queue(SetForegroundColor(ram_color))?;
        let bar = render_mini_bar(ram_pct, 10);
        write!(w, " {:<26}", format!("{} {:.1}%", bar, ram_pct))?;
        w.queue(SetForegroundColor(Color::Green))?;
        write!(w, " {:<16}", "● live (1.5s)")?;
        w.queue(ResetColor)?;
        write!(
            w,
            " {} / {} ({} free)",
            format_bytes(snap.used_ram),
            format_bytes(snap.total_ram),
            format_bytes(ram_free)
        )?;
        Ok(())
    })?;
    row += 1;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "GPU VRAM")?;
        if let Some(vram) = &snap.vram {
            let pct = if vram.total_mb > 0 {
                (vram.used_mb as f64 / vram.total_mb as f64) * 100.0
            } else {
                0.0
            };
            w.queue(SetForegroundColor(Color::Green))?;
            write!(w, " {:<26}", format!("✓ {}", truncate(&vram.gpu_name, 24)))?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {:<16}", format!("{:.0}% used", pct))?;
            w.queue(ResetColor)?;
            write!(w, " {} / {} MB", vram.used_mb, vram.total_mb)?;
        } else {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {:<26} {:<16} —", "· nvidia-smi n/a", "—")?;
            w.queue(ResetColor)?;
        }
        Ok(())
    })?;
    row += 1;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "Discord")?;
        if let Some(disc) = snap.discord_group() {
            w.queue(SetForegroundColor(Color::Green))?;
            write!(w, " {:<26}", format!("✓ {}", truncate(&disc.display_name, 24)))?;
            w.queue(ResetColor)?;
            write!(w, " {:<16}", format!("{} proc", disc.pids.len()))?;
            let exe_hint = disc
                .raw_names
                .iter()
                .next()
                .map(String::as_str)
                .unwrap_or("");
            write!(w, " {} ({})", format_bytes(disc.memory_bytes), exe_hint)?;
        } else {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {:<26} {:<16} —", "· not running", "—")?;
            w.queue(ResetColor)?;
        }
        Ok(())
    })?;
    row += 1;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "Steam")?;
        if let Some(steam) = snap.steam_group() {
            w.queue(SetForegroundColor(Color::Green))?;
            write!(w, " {:<26}", "✓ active")?;
            w.queue(ResetColor)?;
            write!(w, " {:<16}", format!("{} proc", steam.pids.len()))?;
            write!(w, " {}", format_bytes(steam.memory_bytes))?;
        } else {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {:<26} {:<16} —", "· not running", "—")?;
            w.queue(ResetColor)?;
        }
        Ok(())
    })?;
    row += 1;

    let (killable_apps, killable_procs, killable_mem) = snap.killable_summary(whitelist);
    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "Killable Apps")?;
        w.queue(SetForegroundColor(Color::Green))?;
        write!(
            w,
            " {:<26}",
            format!("● {} apps (без WL)", killable_apps)
        )?;
        w.queue(ResetColor)?;
        write!(w, " {:<16}", format!("{} proc", killable_procs))?;
        write!(w, " {} total", format_bytes(killable_mem))?;
        Ok(())
    })?;
    row += 1;

    draw_box_bottom_plain(out, box_w)?;
    row += 1;

    let prefix = " Системные процессы, драйверы и WL защищены.  GitHub: ";
    let col_start = prefix.chars().count() as u16;
    let col_end = col_start + GITHUB_LABEL.chars().count() as u16;
    state.hits.github_link = Some(HitZone {
        row,
        col_start,
        col_end,
        index: 0,
    });

    out.queue(SetForegroundColor(Color::DarkGrey))?;
    write!(out, "{}", prefix)?;
    out.queue(ResetColor)?;
    let link_style = if state.hovered_github {
        "\x1b[97;4m"
    } else {
        "\x1b[36;4m"
    };
    write!(
        out,
        "\x1b]8;;{}\x1b\\{}{}\x1b[0m\x1b]8;;\x1b\\\x1b[K\r\n",
        GITHUB_URL, link_style, GITHUB_LABEL
    )?;
    row += 1;

    if let Some(report) = &state.last_report {
        draw_box_top(out, box_w, "Boost Complete", &report.preset_label)?;
        row += 1;
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Green))?;
            write!(
                w,
                " ✓ Closed {} apps ({} processes) · Freed ~{}",
                report.apps_closed,
                report.procs_killed,
                format_bytes(report.freed_bytes)
            )?;
            if let (Some(before), Some(after)) = (report.vram_before_mb, report.vram_after_mb) {
                let diff = before as i64 - after as i64;
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, " · VRAM: {} -> {} MB ({:+} MB)", before, after, -diff)?;
            }
            w.queue(ResetColor)?;
            Ok(())
        })?;
        row += 1;
        if let Some(opt_note) = &report.mini_opt_note {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, " ✓ {}", truncate(opt_note, box_w.saturating_sub(8)))?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
            row += 1;
        }
        draw_box_bottom_plain(out, box_w)?;
        row += 1;
    } else {
        draw_box_top(out, box_w, "Top Apps", "Active User Processes")?;
        row += 1;
        let preview_count = snap.groups.len().min(5);
        if preview_count == 0 {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " Чисто! Лишних фоновых программ не найдено.")?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
            row += 1;
        } else {
            for g in &snap.groups[..preview_count] {
                let protected = whitelist.is_whitelisted(&g.group_key);
                write_box_line_styled(out, box_w, |w| {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    write!(w, " {:<26}", truncate(&sanitize_ui_text(&g.display_name), 25))?;
                    w.queue(ResetColor)?;
                    write!(w, " {:>3} proc", g.pids.len())?;
                    w.queue(SetForegroundColor(Color::Green))?;
                    write!(w, "  {:>9}", format_bytes(g.memory_bytes))?;
                    w.queue(SetForegroundColor(Color::DarkGrey))?;
                    write!(w, "  {:<15}", g.category.label())?;
                    if protected {
                        w.queue(SetForegroundColor(Color::Yellow))?;
                        write!(w, " [whitelist]")?;
                    }
                    w.queue(ResetColor)?;
                    Ok(())
                })?;
                row += 1;
            }
        }
        draw_box_bottom_plain(out, box_w)?;
        row += 1;
    }

    write!(out, "\x1b[K\r\n")?;
    row += 1;

    out.queue(SetForegroundColor(Color::Cyan))?;
    write!(out, "» ")?;
    out.queue(SetAttribute(Attribute::Bold))?;
    out.queue(SetForegroundColor(Color::White))?;
    write!(out, "Что сделать?")?;
    out.queue(SetAttribute(Attribute::Reset))?;
    write!(out, "\x1b[K\r\n")?;
    row += 1;

    const LABEL_COL_W: usize = 36;

    for (idx, item) in MENU_ITEMS.iter().enumerate() {
        if let Some(cat) = item.category {
            out.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(out, "  ── {} ──\x1b[K\r\n", cat)?;
            out.queue(ResetColor)?;
            row += 1;
        }

        let hint = match item.action {
            MenuAction::Preset(p) => {
                let (count, bytes) = snap.preset_summary(p, whitelist);
                let base = match p {
                    BoostPreset::MaxFps => "Закрыть всё кроме Whitelist · ",
                    BoostPreset::LightClean => "Браузеры, OBS, музыка · ",
                    _ => "",
                };
                if count == 0 {
                    format!("{}Нечего закрывать", base)
                } else {
                    format!("{}{} прог. · ~{}", base, count, format_bytes(bytes))
                }
            }
            MenuAction::OpenPicker => "Ручной выбор программ с поиском".to_string(),
            MenuAction::OpenWhitelist => "Защита запущенных программ от пресетов".to_string(),
            MenuAction::OpenOptimize => "ПК, сеть, автозапуск VBS + бэкапы".to_string(),
            MenuAction::OpenExtras => format!(
                "Zapret, VPN, TgWsProxy · Хоткей: {}",
                state.extras_cfg.hotkey
            ),
            MenuAction::Quit => "Выход из программы (Esc / Q)".to_string(),
        };

        let is_selected = idx == state.menu_idx;
        let is_hovered = state.hovered_row == Some(row);

        state.hits.menu_rows.push(HitZone {
            row,
            col_start: 2,
            col_end: (2 + LABEL_COL_W) as u16,
            index: idx,
        });

        let padded_label = format!("{:<width$}", item.label, width = LABEL_COL_W);

        if is_selected {
            out.queue(SetForegroundColor(Color::Cyan))?;
            write!(out, "» ")?;
            out.queue(SetAttribute(Attribute::Bold))?;
            write!(out, "{}", padded_label)?;
            out.queue(SetAttribute(Attribute::Reset))?;
        } else if is_hovered {
            out.queue(SetForegroundColor(Color::Cyan))?;
            out.queue(SetAttribute(Attribute::Bold))?;
            write!(out, "  {}", padded_label)?;
            out.queue(SetAttribute(Attribute::Reset))?;
        } else {
            write!(out, "  {}", padded_label)?;
        }

        if is_hovered && !is_selected {
            out.queue(SetForegroundColor(Color::Cyan))?;
        } else {
            out.queue(SetForegroundColor(Color::DarkGrey))?;
        }
        write!(out, " {}\x1b[K\r\n", hint)?;
        out.queue(ResetColor)?;
        row += 1;
    }

    if let Some(note) = &state.status_note {
        write!(out, "\x1b[K\r\n")?;
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }

    Ok(())
}

fn render_picker<W: Write>(
    out: &mut W,
    state: &mut AppState,
    snap: &SystemSnapshot,
    whitelist: &WhitelistConfig,
    box_w: usize,
    term_h: usize,
) -> io::Result<()> {
    let filtered = state.filtered_groups(snap);
    if filtered.is_empty() {
        state.picker_idx = 0;
        state.picker_scroll = 0;
    } else if state.picker_idx >= filtered.len() {
        state.picker_idx = filtered.len() - 1;
    }

    let max_rows = term_h.saturating_sub(11).max(6);
    if state.picker_idx < state.picker_scroll {
        state.picker_scroll = state.picker_idx;
    } else if state.picker_idx >= state.picker_scroll + max_rows {
        state.picker_scroll = state.picker_idx + 1 - max_rows;
    }

    draw_box_top(out, box_w, "BoooMar · Выбор программ", "Поштучное закрытие")?;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetAttribute(Attribute::Bold))?;
        write!(
            w,
            "   {:<4} {:<24} {:<6} {:<9} {:<15} {}",
            "Sel", "App", "Proc", "RAM", "Тип", "Описание"
        )?;
        w.queue(SetAttribute(Attribute::Reset))?;
        Ok(())
    })?;

    if filtered.is_empty() {
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " Ничего не найдено.")?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    } else {
        let end = (state.picker_scroll + max_rows).min(filtered.len());
        for (rel_i, g) in filtered[state.picker_scroll..end].iter().enumerate() {
            let abs_i = state.picker_scroll + rel_i;
            let row = 2 + rel_i as u16;
            let name_s = truncate(&sanitize_ui_text(&g.display_name), 23);
            state.hits.picker_rows.push(HitZone {
                row,
                col_start: 4,
                col_end: 50,
                index: abs_i,
            });
            let cursor = abs_i == state.picker_idx;
            let hovered = state.hovered_row == Some(row);
            let checked = state.selected_keys.contains(&g.group_key);
            let is_wl = whitelist.is_whitelisted(&g.group_key);
            let desc_max = box_w.saturating_sub(72);

            write_box_line_styled(out, box_w, |w| {
                if cursor {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    write!(w, " » ")?;
                } else {
                    write!(w, "   ")?;
                }

                if checked {
                    w.queue(SetForegroundColor(Color::Green))?;
                    write!(w, "[✓] ")?;
                } else {
                    w.queue(SetForegroundColor(Color::DarkGrey))?;
                    write!(w, "[ ] ")?;
                }

                if cursor || hovered {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    w.queue(SetAttribute(Attribute::Bold))?;
                } else {
                    w.queue(ResetColor)?;
                }
                write!(w, "{:<24}", name_s)?;
                w.queue(SetAttribute(Attribute::Reset))?;

                write!(w, " {:>3}p  ", g.pids.len())?;
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, "{:>9} ", format_bytes(g.memory_bytes))?;
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, "{:<14} ", truncate(g.category.label(), 14))?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                if is_wl {
                    w.queue(SetForegroundColor(Color::Yellow))?;
                    write!(w, "[wl] ")?;
                    w.queue(SetForegroundColor(Color::DarkGrey))?;
                }
                write!(w, "{}", truncate(&g.description, desc_max))?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
        }
    }

    draw_box_bottom_plain(out, box_w)?;

    if state.search_mode || !state.search_query.is_empty() {
        out.queue(SetForegroundColor(Color::Cyan))?;
        write!(out, " Поиск: ")?;
        out.queue(ResetColor)?;
        write!(out, "{}\x1b[K\r\n", state.search_query)?;
    }

    let sel_count = state.selected_keys.len();
    out.queue(SetForegroundColor(Color::DarkGrey))?;
    if sel_count > 0 {
        write!(
            out,
            " Выбрано программ: {} (Enter — закрыть выбранные)\x1b[K\r\n",
            sel_count
        )?;
    } else {
        write!(
            out,
            " Нажми Space/ЛКМ для отметки нескольких, или Enter чтобы закрыть текущую.\x1b[K\r\n"
        )?;
    }
    out.queue(ResetColor)?;

    Ok(())
}

fn render_whitelist<W: Write>(
    out: &mut W,
    state: &mut AppState,
    snap: &SystemSnapshot,
    whitelist: &WhitelistConfig,
    box_w: usize,
    term_h: usize,
) -> io::Result<()> {
    let running = &snap.groups;

    if running.is_empty() {
        state.whitelist_idx = 0;
        state.whitelist_scroll = 0;
    } else if state.whitelist_idx >= running.len() {
        state.whitelist_idx = running.len() - 1;
    }

    let max_rows = term_h.saturating_sub(11).max(6);
    if state.whitelist_idx < state.whitelist_scroll {
        state.whitelist_scroll = state.whitelist_idx;
    } else if state.whitelist_idx >= state.whitelist_scroll + max_rows {
        state.whitelist_scroll = state.whitelist_idx + 1 - max_rows;
    }
    let max_scroll = running.len().saturating_sub(max_rows);
    state.whitelist_scroll = state.whitelist_scroll.min(max_scroll);

    draw_box_top(
        out,
        box_w,
        "BoooMar · Исключения (Whitelist)",
        "Только запущенные · защита от пресетов",
    )?;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetAttribute(Attribute::Bold))?;
        write!(
            w,
            "   {:<4} {:<26} {:<15} {}",
            "WL", "Приложение", "Тип", "Описание"
        )?;
        w.queue(SetAttribute(Attribute::Reset))?;
        Ok(())
    })?;

    if running.is_empty() {
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " Сейчас нет запущенных пользовательских программ.")?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    } else {
        let end = (state.whitelist_scroll + max_rows).min(running.len());
        let desc_max = box_w.saturating_sub(56);

        for (rel_i, g) in running[state.whitelist_scroll..end].iter().enumerate() {
            let abs_i = state.whitelist_scroll + rel_i;
            let row = 2 + rel_i as u16;
            let name_s = truncate(&sanitize_ui_text(&g.display_name), 25);
            state.hits.whitelist_rows.push(HitZone {
                row,
                col_start: 3,
                col_end: (box_w.saturating_sub(3)) as u16,
                index: abs_i,
            });
            let cursor = abs_i == state.whitelist_idx;
            let hovered = state.hovered_row == Some(row);
            let protected = whitelist.is_whitelisted(&g.group_key);

            write_box_line_styled(out, box_w, |w| {
                if cursor {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    write!(w, " » ")?;
                } else {
                    write!(w, "   ")?;
                }

                if protected {
                    w.queue(SetForegroundColor(Color::Green))?;
                    write!(w, "[✓] ")?;
                } else {
                    w.queue(SetForegroundColor(Color::DarkGrey))?;
                    write!(w, "[ ] ")?;
                }

                if cursor || hovered {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    w.queue(SetAttribute(Attribute::Bold))?;
                } else {
                    w.queue(ResetColor)?;
                }
                write!(w, "{:<26}", name_s)?;
                w.queue(SetAttribute(Attribute::Reset))?;
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, " {:<14}", truncate(g.category.label(), 14))?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " {}", truncate(&g.description, desc_max))?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
        }
    }

    draw_box_bottom_plain(out, box_w)?;

    let inactive_wl: Vec<&str> = whitelist
        .protected_keys
        .iter()
        .filter(|k| !running.iter().any(|g| g.group_key == **k))
        .map(String::as_str)
        .collect();

    out.queue(SetForegroundColor(Color::DarkGrey))?;
    if !running.is_empty() {
        write!(
            out,
            " Показано {}-{} из {} · Space / ЛКМ — защита · Esc / ПКМ — назад\x1b[K\r\n",
            state.whitelist_scroll + 1,
            (state.whitelist_scroll + max_rows).min(running.len()),
            running.len()
        )?;
    }
    if !inactive_wl.is_empty() {
        write!(
            out,
            " Также защищены (не запущены): {}\x1b[K\r\n",
            truncate(&inactive_wl.join(", "), box_w.saturating_sub(34))
        )?;
    }
    out.queue(ResetColor)?;
    Ok(())
}

fn render_optimize<W: Write>(
    out: &mut W,
    state: &mut AppState,
    box_w: usize,
) -> io::Result<()> {
    draw_box_top(
        out,
        box_w,
        "BoooMar · Оптимизация",
        "Пресеты ПК, сети, автозагрузки и бэкапы",
    )?;

    let presets = OptimizePreset::ALL;
    if state.optimize_idx >= presets.len() + 1 {
        state.optimize_idx = presets.len();
    }

    let desc_max = box_w.saturating_sub(54);
    for (i, preset) in presets.iter().enumerate() {
        let row = 1 + i as u16;
        state.hits.optimize_rows.push(HitZone {
            row,
            col_start: 3,
            col_end: (box_w.saturating_sub(3)) as u16,
            index: i,
        });
        let cursor = i == state.optimize_idx;
        let hovered = state.hovered_row == Some(row);

        write_box_line_styled(out, box_w, |w| {
            if cursor || hovered {
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, "{}", if cursor { " » " } else { "   " })?;
                w.queue(SetAttribute(Attribute::Bold))?;
                write!(w, "{:<32}", preset.title())?;
                w.queue(SetAttribute(Attribute::Reset))?;
            } else {
                write!(w, "   {:<32}", preset.title())?;
            }
            if preset.has_backup() {
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, "{:<13}", "✓ бэкап")?;
            } else if *preset == OptimizePreset::CleanJunk {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "{:<13}", "· безопасно")?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "{:<13}", "· нет бэкапа")?;
            }
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", truncate(preset.short_desc(), desc_max))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    }

    let back_idx = presets.len();
    let back_row = 1 + back_idx as u16;
    state.hits.optimize_rows.push(HitZone {
        row: back_row,
        col_start: 3,
        col_end: 30,
        index: back_idx,
    });
    let cursor = state.optimize_idx == back_idx;
    let hovered = state.hovered_row == Some(back_row);
    write_box_line_styled(out, box_w, |w| {
        if cursor || hovered {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, "{}", if cursor { " » " } else { "   " })?;
            w.queue(SetAttribute(Attribute::Bold))?;
            write!(w, "← Назад")?;
            w.queue(SetAttribute(Attribute::Reset))?;
        } else {
            write!(w, "   ← Назад")?;
        }
        Ok(())
    })?;

    draw_box_bottom_plain(out, box_w)?;

    out.queue(SetForegroundColor(Color::DarkGrey))?;
    write!(
        out,
        " Выбери раздел — внутри будет описание «что именно сделает», бэкап и откат.\x1b[K\r\n"
    )?;
    out.queue(ResetColor)?;

    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

fn render_optimize_detail<W: Write>(
    out: &mut W,
    state: &mut AppState,
    box_w: usize,
) -> io::Result<()> {
    let preset = OptimizePreset::ALL
        .get(state.optimize_idx)
        .copied()
        .unwrap_or(OptimizePreset::FastStartupVbs);

    draw_box_top(out, box_w, preset.title(), "Что именно сделает")?;
    let mut row: u16 = 1;

    for line in preset.actions_summary() {
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", truncate(line, box_w.saturating_sub(4)))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
        row += 1;
    }

    if preset == OptimizePreset::FastStartupVbs {
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(
                w,
                " Включено сейчас в автозапуске: {} прог.",
                state.startup_preview.len()
            )?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
        row += 1;
        for entry in state.startup_preview.iter().take(6) {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, "   ✓ ")?;
                w.queue(ResetColor)?;
                write!(w, "{}", truncate(&entry.name, 28))?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "  {}", truncate(&entry.command, box_w.saturating_sub(38)))?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
            row += 1;
        }
        if state.startup_preview.len() > 6 {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "   ... и ещё {}", state.startup_preview.len() - 6)?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
            row += 1;
        }
    }

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(if preset.has_backup() {
            Color::Green
        } else {
            Color::DarkGrey
        }))?;
        write!(w, " {}", truncate(&preset.backup_hint(), box_w.saturating_sub(4)))?;
        w.queue(ResetColor)?;
        Ok(())
    })?;
    row += 1;
    draw_box_bottom_plain(out, box_w)?;
    row += 1;

    let apply_label = if preset == OptimizePreset::FastStartupVbs {
        "Сгенерировать VBS + бэкап"
    } else {
        "Применить + бэкап"
    };
    let actions = [
        ("Создать бэкап", "Сохранить текущее состояние в папку бэкапов"),
        (apply_label, "Сначала делает бэкап, затем применяет изменения"),
        ("Вернуть бэкап", "Откатить настройки обратно из сохранённого файла"),
        ("Открыть папку бэкапов", "Показать файлы бэкапов и VBS в Проводнике"),
        ("← Назад", "Вернуться к списку разделов"),
    ];
    if state.optimize_action_idx >= actions.len() {
        state.optimize_action_idx = actions.len() - 1;
    }

    draw_box_top(out, box_w, "Действия", "Enter / ЛКМ — выполнить")?;
    row += 1;
    for (i, (label, desc)) in actions.iter().enumerate() {
        state.hits.optimize_action_rows.push(HitZone {
            row,
            col_start: 3,
            col_end: (box_w.saturating_sub(3)) as u16,
            index: i,
        });
        let cursor = i == state.optimize_action_idx;
        let hovered = state.hovered_row == Some(row);
        write_box_line_styled(out, box_w, |w| {
            if cursor || hovered {
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, "{}", if cursor { " » " } else { "   " })?;
                w.queue(SetAttribute(Attribute::Bold))?;
                write!(w, "{:<30}", label)?;
                w.queue(SetAttribute(Attribute::Reset))?;
            } else {
                write!(w, "   {:<30}", label)?;
            }
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", truncate(desc, box_w.saturating_sub(38)))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
        row += 1;
    }
    draw_box_bottom_plain(out, box_w)?;

    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

fn render_extras_menu<W: Write>(
    out: &mut W,
    state: &mut AppState,
    box_w: usize,
) -> io::Result<()> {
    draw_box_top(out, box_w, "BoooMar · Дополнительно", "Инструменты, поиск и хоткей")?;

    let mut row: u16 = 1;

    let hk_state = if state.hotkey_busy {
        ("● переключение", Color::Yellow)
    } else if state.extras_cfg.hotkey_enabled {
        ("✓ вкл", Color::Green)
    } else {
        ("· выкл", Color::DarkGrey)
    };
    let daemon_label = if state.extras_cfg.daemon_autostart && state.daemon_running {
        "[ Служба: вкл ]"
    } else if state.extras_cfg.daemon_autostart {
        "[ Служба: авто ]"
    } else {
        "[ Служба: выкл ]"
    };
    let cfg_label = "[ Конфиг ]";
    let scan_label = "[ Поиск по ПК ]";

    let mut cur_col: u16 = 1;
    cur_col += " Хоткей: ".chars().count() as u16;
    cur_col += 8;
    cur_col += 15;
    let cfg_col_start = cur_col;
    let cfg_col_end = cfg_col_start + cfg_label.chars().count() as u16;
    cur_col = cfg_col_end + 2;
    let scan_col_start = cur_col;
    let scan_col_end = scan_col_start + scan_label.chars().count() as u16;
    cur_col = scan_col_end + 2;
    let daemon_col_start = cur_col;
    let daemon_col_end = daemon_col_start + daemon_label.chars().count() as u16;

    state.hits.extras_config_btn = Some(HitZone {
        row,
        col_start: cfg_col_start,
        col_end: cfg_col_end,
        index: 0,
    });
    state.hits.extras_scan_btn = Some(HitZone {
        row,
        col_start: scan_col_start,
        col_end: scan_col_end,
        index: 0,
    });
    state.hits.extras_daemon_btn = Some(HitZone {
        row,
        col_start: daemon_col_start,
        col_end: daemon_col_end,
        index: 0,
    });

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " Хоткей: ")?;
        w.queue(SetAttribute(Attribute::Bold))?;
        w.queue(SetForegroundColor(Color::White))?;
        write!(w, "{:<8}", truncate(&state.extras_cfg.hotkey, 8))?;
        w.queue(SetAttribute(Attribute::Reset))?;
        w.queue(SetForegroundColor(hk_state.1))?;
        write!(w, "{:<15}", hk_state.0)?;
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, "{}", cfg_label)?;
        write!(w, "  ")?;
        w.queue(SetForegroundColor(Color::Green))?;
        write!(w, "{}", scan_label)?;
        write!(w, "  ")?;
        w.queue(SetForegroundColor(if state.extras_cfg.daemon_autostart {
            Color::Green
        } else {
            Color::DarkGrey
        }))?;
        write!(w, "{}", daemon_label)?;
        w.queue(ResetColor)?;
        Ok(())
    })?;
    row += 1;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::DarkGrey))?;
        write!(w, "   {}", "─".repeat(box_w.saturating_sub(8)))?;
        w.queue(ResetColor)?;
        Ok(())
    })?;
    row += 1;

    let desc_max = box_w.saturating_sub(56);

    let zapret_installed = state
        .zapret_status
        .as_ref()
        .and_then(|z| z.root_dir.as_ref())
        .is_some();
    let incy_installed = state
        .vpn_status
        .as_ref()
        .and_then(|v| v.exe_path.as_ref())
        .is_some();
    let tgws_installed = state
        .tgws_status
        .as_ref()
        .and_then(|t| t.exe_path.as_ref())
        .is_some();
    let any_missing = !zapret_installed || !incy_installed || !tgws_installed;
    let has_updates = !state.update_info.updates_available.is_empty();

    let zapret_run = state.zapret_status.as_ref().map(|z| z.is_running).unwrap_or(false);
    let vpn_run = state
        .vpn_status
        .as_ref()
        .map(|v| v.tunnel_running || v.app_running)
        .unwrap_or(false);

    for (i, (kind, base_title, base_desc)) in EXTRAS_MENU_ITEMS.iter().enumerate() {
        if matches!(kind, ExtrasMenuItem::CheckAndInstall) {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "   {}", "─".repeat(box_w.saturating_sub(8)))?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
            row += 1;
        }

        let (title, desc) = match kind {
            ExtrasMenuItem::CheckAndInstall => {
                if any_missing {
                    (
                        "Скачать программы",
                        "Не все программы установлены · загрузка".to_string(),
                    )
                } else if has_updates {
                    (
                        "Обновить программы",
                        format!(
                            "Доступны обновления: {}",
                            state.update_info.updates_available.join(", ")
                        ),
                    )
                } else {
                    (
                        "Проверка программ",
                        "Все программы установлены и актуальны".to_string(),
                    )
                }
            }
            _ => (*base_title, (*base_desc).to_string()),
        };

        let (status_txt, status_col) = match kind {
            ExtrasMenuItem::Zapret => {
                if !zapret_installed {
                    ("· Не установл.".to_string(), Color::DarkGrey)
                } else if zapret_run {
                    ("✓ Активен".to_string(), Color::Green)
                } else {
                    ("· Выключен".to_string(), Color::DarkGrey)
                }
            }
            ExtrasMenuItem::Vpn => {
                if !incy_installed {
                    ("· Не установл.".to_string(), Color::DarkGrey)
                } else {
                    match &state.vpn_status {
                        Some(v) if v.tunnel_running => ("✓ Подключён".to_string(), Color::Green),
                        Some(v) if v.app_running => ("● Запущен".to_string(), Color::Yellow),
                        _ => ("· Выключен".to_string(), Color::DarkGrey),
                    }
                }
            }
            ExtrasMenuItem::TgWsProxy => {
                if !tgws_installed {
                    ("· Не установл.".to_string(), Color::DarkGrey)
                } else {
                    match &state.tgws_status {
                        Some(t) if t.is_running => ("✓ Активен".to_string(), Color::Green),
                        _ => ("· Выключен".to_string(), Color::DarkGrey),
                    }
                }
            }
            ExtrasMenuItem::CheckAndInstall => {
                if any_missing {
                    ("↓ Скачать".to_string(), Color::Yellow)
                } else if has_updates {
                    ("↑ Обновить".to_string(), Color::Yellow)
                } else {
                    ("✓ Актуально".to_string(), Color::Green)
                }
            }
            ExtrasMenuItem::Back => (String::new(), Color::DarkGrey),
        };

        state.hits.extras_menu_rows.push(HitZone {
            row,
            col_start: 3,
            col_end: (box_w.saturating_sub(3)) as u16,
            index: i,
        });

        let cursor = i == state.extras_menu_idx;
        let hovered = state.hovered_row == Some(row);

        write_box_line_styled(out, box_w, |w| {
            if cursor || hovered {
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, "{}", if cursor { " » " } else { "   " })?;
                w.queue(SetAttribute(Attribute::Bold))?;
                write!(w, "{:<31}", title)?;
                w.queue(SetAttribute(Attribute::Reset))?;
            } else {
                write!(w, "   {:<31}", title)?;
            }

            w.queue(SetForegroundColor(status_col))?;
            write!(w, "{:<15}", status_txt)?;

            if hovered && !cursor {
                w.queue(SetForegroundColor(Color::Cyan))?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
            }
            write!(w, " {}", truncate(&desc, desc_max))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
        row += 1;
    }

    draw_box_bottom_plain(out, box_w)?;

    if zapret_run && vpn_run {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(
            out,
            "\x1b[K\r\n  ⚠ Не рекомендуется включать VPN и Zapret одновременно.\x1b[K\r\n"
        )?;
        out.queue(ResetColor)?;
    }

    if let Some(disc) = &state.discovered_summary {
        out.queue(SetForegroundColor(Color::Cyan))?;
        write!(out, "\x1b[K\r\n  {}\x1b[K\r\n", disc)?;
        out.queue(ResetColor)?;
    }

    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

fn render_zapret<W: Write>(
    out: &mut W,
    state: &mut AppState,
    box_w: usize,
    term_h: usize,
) -> io::Result<()> {
    draw_box_top(out, box_w, "BoooMar · Zapret", "Обход блокировок")?;

    if let Some(z) = &state.zapret_status {
        let dir_str = z
            .root_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "не найден (нажми Поиск по ПК)".to_string());

        let toggle_label = if z.is_running {
            "[ Выключить Zapret ]"
        } else {
            "[ Включить Zapret ]"
        };
        let toggle_col_start: u16 = 45;
        state.hits.zapret_toggle_btn = Some(HitZone {
            row: 1,
            col_start: toggle_col_start,
            col_end: toggle_col_start + toggle_label.chars().count() as u16,
            index: 0,
        });

        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, " {:<16}", "Статус")?;
            if z.is_running {
                w.queue(SetForegroundColor(Color::Green))?;
                let pid_txt = z.pid.map(|p| format!("PID {}", p)).unwrap_or_default();
                write!(w, " {:<26}", format!("✓ Активен ({})", pid_txt))?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " {:<26}", "· Выключен")?;
            }
            if z.is_running {
                w.queue(SetForegroundColor(Color::Red))?;
            } else {
                w.queue(SetForegroundColor(Color::Green))?;
            }
            write!(w, "{}", toggle_label)?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(
                w,
                "  winws: {}",
                if z.service_running { "да" } else { "нет" }
            )?;
            w.queue(ResetColor)?;
            Ok(())
        })?;

        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, " {:<16}", "Пресет / .bat")?;
            w.queue(ResetColor)?;
            let preset_txt = z
                .active_preset
                .as_deref()
                .or(z.saved_preset.as_deref())
                .unwrap_or("—");
            write!(w, " {:<26}", truncate(preset_txt, 25))?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", truncate(&dir_str, box_w.saturating_sub(48)))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;

        draw_box_bottom_plain(out, box_w)?;

        let preset_count = z.presets.len();
        let extra_stop = if z.is_running { 1 } else { 0 };
        let total_items = preset_count + extra_stop;

        if total_items == 0 {
            state.zapret_idx = 0;
            state.zapret_scroll = 0;
        } else if state.zapret_idx >= total_items {
            state.zapret_idx = total_items - 1;
        }

        let max_rows = term_h.saturating_sub(11).max(6);
        if state.zapret_idx < state.zapret_scroll {
            state.zapret_scroll = state.zapret_idx;
        } else if state.zapret_idx >= state.zapret_scroll + max_rows {
            state.zapret_scroll = state.zapret_idx + 1 - max_rows;
        }

        draw_box_top(out, box_w, "Пресеты", "Enter / ЛКМ — вкл или выкл")?;
        let base_row: u16 = 5;

        if total_items == 0 {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " Пресеты в папке presets/ не найдены.")?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
        } else {
            let end = (state.zapret_scroll + max_rows).min(total_items);
            for (rel_i, abs_i) in (state.zapret_scroll..end).enumerate() {
                let row = base_row + rel_i as u16;
                state.hits.zapret_rows.push(HitZone {
                    row,
                    col_start: 4,
                    col_end: (box_w / 2).max(32) as u16,
                    index: abs_i,
                });
                let cursor = abs_i == state.zapret_idx;
                let hovered = state.hovered_row == Some(row);

                if z.is_running && abs_i == 0 {
                    write_box_line_styled(out, box_w, |w| {
                        if cursor {
                            w.queue(SetForegroundColor(Color::Cyan))?;
                            write!(w, " » ")?;
                        } else {
                            write!(w, "   ")?;
                        }
                        w.queue(SetForegroundColor(Color::Red))?;
                        write!(w, "✖ ")?;
                        if cursor || hovered {
                            w.queue(SetAttribute(Attribute::Bold))?;
                        }
                        write!(w, "Выключить Zapret")?;
                        w.queue(SetAttribute(Attribute::Reset))?;
                        Ok(())
                    })?;
                    continue;
                }

                let preset_i = abs_i - extra_stop;
                let name = &z.presets[preset_i];
                let name_s = truncate(name, box_w.saturating_sub(10));
                let is_active = z
                    .active_preset
                    .as_deref()
                    .map(|a| a.eq_ignore_ascii_case(name))
                    .unwrap_or(false);

                write_box_line_styled(out, box_w, |w| {
                    if cursor {
                        w.queue(SetForegroundColor(Color::Cyan))?;
                        write!(w, " » ")?;
                    } else {
                        write!(w, "   ")?;
                    }
                    if is_active {
                        w.queue(SetForegroundColor(Color::Green))?;
                        write!(w, "✓ ")?;
                    } else {
                        w.queue(SetForegroundColor(Color::DarkGrey))?;
                        write!(w, "· ")?;
                    }
                    if cursor || hovered {
                        w.queue(SetForegroundColor(Color::Cyan))?;
                        w.queue(SetAttribute(Attribute::Bold))?;
                    } else {
                        w.queue(ResetColor)?;
                    }
                    write!(w, "{}", name_s)?;
                    w.queue(SetAttribute(Attribute::Reset))?;
                    Ok(())
                })?;
            }
        }
        draw_box_bottom_plain(out, box_w)?;
    } else {
        draw_box_bottom_plain(out, box_w)?;
    }

    if state.vpn_status.as_ref().map(|v| v.tunnel_running || v.app_running).unwrap_or(false) {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(
            out,
            "\x1b[K\r\n  ⚠ VPN (INCY) сейчас включён — не рекомендуется запускать Zapret одновременно с VPN.\x1b[K\r\n"
        )?;
        out.queue(ResetColor)?;
    }

    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

fn render_vpn<W: Write>(
    out: &mut W,
    state: &mut AppState,
    box_w: usize,
    term_h: usize,
) -> io::Result<()> {
    draw_box_top(out, box_w, "BoooMar · INCY VPN", "Серверы и пинг")?;

    let (app_run, tun_run, active_name, total_srv) = if let Some(v) = &state.vpn_status {
        (
            v.app_running,
            v.tunnel_running,
            v.active_server_name
                .as_deref()
                .map(format_server_name)
                .unwrap_or_else(|| "—".to_string()),
            v.servers.len(),
        )
    } else {
        (false, false, "—".to_string(), 0)
    };

    let toggle_label = if tun_run || app_run {
        "[ Выключить VPN ]"
    } else {
        "[ Включить VPN ]"
    };
    let toggle_col_start: u16 = 45;
    state.hits.vpn_toggle_btn = Some(HitZone {
        row: 1,
        col_start: toggle_col_start,
        col_end: toggle_col_start + toggle_label.chars().count() as u16,
        index: 0,
    });

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "Статус")?;
        if tun_run {
            w.queue(SetForegroundColor(Color::Green))?;
            write!(w, " {:<26}", "✓ Подключён (TUN)")?;
        } else if app_run {
            w.queue(SetForegroundColor(Color::Yellow))?;
            write!(w, " {:<26}", "● Запущен (ожидает)")?;
        } else {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {:<26}", "· Выключен")?;
        }
        if state.hovered_vpn_toggle {
            w.queue(SetForegroundColor(Color::Cyan))?;
            w.queue(SetAttribute(Attribute::Bold))?;
        } else if tun_run || app_run {
            w.queue(SetForegroundColor(Color::Red))?;
        } else {
            w.queue(SetForegroundColor(Color::Green))?;
        }
        write!(w, "{}", toggle_label)?;
        w.queue(SetAttribute(Attribute::Reset))?;
        w.queue(SetForegroundColor(Color::DarkGrey))?;
        write!(w, "  серверов: {}", total_srv)?;
        w.queue(ResetColor)?;
        Ok(())
    })?;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "Сервер")?;
        w.queue(ResetColor)?;
        write!(w, " {}", truncate(&active_name, box_w.saturating_sub(22)))?;
        Ok(())
    })?;

    draw_box_bottom_plain(out, box_w)?;

    let filtered = state.filtered_vpn_indices();
    if filtered.is_empty() {
        state.vpn_idx = 0;
        state.vpn_scroll = 0;
    } else if state.vpn_idx >= filtered.len() {
        state.vpn_idx = filtered.len() - 1;
    }

    let max_rows = term_h.saturating_sub(15).max(6);
    if state.vpn_idx < state.vpn_scroll {
        state.vpn_scroll = state.vpn_idx;
    } else if state.vpn_idx >= state.vpn_scroll + max_rows {
        state.vpn_scroll = state.vpn_idx + 1 - max_rows;
    }

    draw_box_top(out, box_w, "Серверы INCY", "Enter / ЛКМ — выбрать")?;
    write_box_line_styled(out, box_w, |w| {
        w.queue(SetAttribute(Attribute::Bold))?;
        write!(w, "     {:<56} {:<8} {}", "Сервер", "Прот.", "Пинг")?;
        w.queue(SetAttribute(Attribute::Reset))?;
        Ok(())
    })?;
    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::DarkGrey))?;
        write!(w, "   {}", "─".repeat(box_w.saturating_sub(8)))?;
        w.queue(ResetColor)?;
        Ok(())
    })?;

    let base_row: u16 = 7;
    if filtered.is_empty() {
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " Серверы не найдены.")?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    } else if let Some(v) = &state.vpn_status {
        let end = (state.vpn_scroll + max_rows).min(filtered.len());
        let dots = match state.ping_anim_frame % 3 {
            0 => ".  ",
            1 => ".. ",
            _ => "...",
        };
        for (rel_i, &srv_idx) in filtered[state.vpn_scroll..end].iter().enumerate() {
            let abs_i = state.vpn_scroll + rel_i;
            let row = base_row + rel_i as u16;
            let srv = &v.servers[srv_idx];
            let clean_name = truncate(&format_server_name(&srv.name), 55);
            state.hits.vpn_rows.push(HitZone {
                row,
                col_start: 4,
                col_end: 62,
                index: abs_i,
            });
            let cursor = abs_i == state.vpn_idx;
            let hovered = state.hovered_row == Some(row);

            write_box_line_styled(out, box_w, |w| {
                if cursor {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    write!(w, " » ")?;
                } else {
                    write!(w, "   ")?;
                }
                if srv.is_active {
                    w.queue(SetForegroundColor(Color::Green))?;
                    write!(w, "✓ ")?;
                } else {
                    w.queue(SetForegroundColor(Color::DarkGrey))?;
                    write!(w, "· ")?;
                }
                if cursor || hovered {
                    w.queue(SetForegroundColor(Color::Cyan))?;
                    w.queue(SetAttribute(Attribute::Bold))?;
                } else {
                    w.queue(ResetColor)?;
                }
                write!(w, "{:<56}", clean_name)?;
                w.queue(SetAttribute(Attribute::Reset))?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " {:<8}", truncate(&sanitize_ui_text(&srv.protocol), 7))?;

                match srv.ping {
                    PingState::Pending => {
                        w.queue(SetForegroundColor(Color::Cyan))?;
                        write!(w, " {:<8}", dots)?;
                    }
                    PingState::Ok(ms) => {
                        let col = if ms <= 80 {
                            Color::Green
                        } else if ms <= 180 {
                            Color::Yellow
                        } else {
                            Color::Red
                        };
                        w.queue(SetForegroundColor(col))?;
                        write!(w, " {:<8}", format!("{} ms", ms))?;
                    }
                    PingState::Na => {
                        w.queue(SetForegroundColor(Color::Red))?;
                        write!(w, " {:<8}", "n/a")?;
                    }
                }
                w.queue(ResetColor)?;
                Ok(())
            })?;
        }
    }

    draw_box_bottom_plain(out, box_w)?;

    if state.vpn_search_mode || !state.vpn_search_query.is_empty() {
        out.queue(SetForegroundColor(Color::Cyan))?;
        write!(out, " Поиск: ")?;
        out.queue(ResetColor)?;
        write!(out, "{}\x1b[K\r\n", state.vpn_search_query)?;
    }
    if state.zapret_status.as_ref().map(|z| z.is_running).unwrap_or(false) {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(
            out,
            "\x1b[K\r\n  ⚠ Zapret сейчас включён — не рекомендуется включать VPN одновременно с Zapret.\x1b[K\r\n"
        )?;
        out.queue(ResetColor)?;
    }
    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

pub fn format_server_name(raw: &str) -> String {
    sanitize_ui_text(raw)
}

pub fn sanitize_ui_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut pending_ri: Option<char> = None;

    for ch in raw.chars() {
        if ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch) {
            let letter = ((ch as u32 - 0x1F1E6) as u8 + b'A') as char;
            if let Some(first) = pending_ri.take() {
                out.push('[');
                out.push(first);
                out.push(letter);
                out.push(']');
            } else {
                pending_ri = Some(letter);
            }
            continue;
        }
        if let Some(first) = pending_ri.take() {
            out.push(first);
        }
        if is_emoji_or_wide_symbol(ch) {
            continue;
        }
        out.push(ch);
    }
    if let Some(first) = pending_ri {
        out.push(first);
    }

    let mut clean = String::with_capacity(out.len());
    let mut prev_space = false;
    for ch in out.trim().chars() {
        if ch == ' ' {
            if !prev_space {
                clean.push(' ');
            }
            prev_space = true;
        } else {
            prev_space = false;
            clean.push(ch);
        }
    }
    clean
}

fn is_emoji_or_wide_symbol(ch: char) -> bool {
    let c = ch as u32;
    matches!(
        c,
        0x200D
        | 0xFE0E..=0xFE0F
        | 0x2600..=0x27BF
        | 0x1F000..=0x1FAFF
    )
}

fn render_tgws<W: Write>(out: &mut W, state: &mut AppState, box_w: usize) -> io::Result<()> {
    draw_box_top(out, box_w, "BoooMar · TgWsProxy", "WS-прокси для Telegram")?;

    let is_running = state.tgws_status.as_ref().map(|t| t.is_running).unwrap_or(false);

    if let Some(t) = &state.tgws_status {
        let toggle_btn = if t.is_running {
            "[ Выключить Proxy ]"
        } else {
            "[ Включить Proxy ]"
        };
        let toggle_col_start: u16 = 45;
        state.hits.tgws_toggle_btn = Some(HitZone {
            row: 1,
            col_start: toggle_col_start,
            col_end: toggle_col_start + toggle_btn.chars().count() as u16,
            index: 0,
        });

        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, " {:<16}", "Статус")?;
            if t.is_running {
                w.queue(SetForegroundColor(Color::Green))?;
                let pid_txt = t.pid.map(|p| format!("PID {}", p)).unwrap_or_default();
                write!(w, " {:<26}", format!("✓ Активен ({})", pid_txt))?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " {:<26}", "· Выключен")?;
            }
            if t.is_running {
                w.queue(SetForegroundColor(Color::Red))?;
            } else {
                w.queue(SetForegroundColor(Color::Green))?;
            }
            write!(w, "{}", toggle_btn)?;
            w.queue(SetForegroundColor(if t.port_open {
                Color::Green
            } else {
                Color::DarkGrey
            }))?;
            write!(
                w,
                "  {}",
                if t.port_open { "✓ порт открыт" } else { "· порт закрыт" }
            )?;
            w.queue(ResetColor)?;
            Ok(())
        })?;

        let endpoint = t
            .config
            .as_ref()
            .map(|c| format!("{}:{}", c.host, c.port))
            .unwrap_or_else(|| "127.0.0.1:1443".to_string());
        let cf_txt = t
            .config
            .as_ref()
            .map(|c| {
                format!(
                    "cfproxy: {} · autostart: {}",
                    if c.cfproxy { "вкл" } else { "выкл" },
                    if c.autostart { "вкл" } else { "выкл" }
                )
            })
            .unwrap_or_else(|| "config.json не найден".to_string());

        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, " {:<16}", "Адрес")?;
            w.queue(ResetColor)?;
            write!(w, " {:<26}", endpoint)?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", cf_txt)?;
            w.queue(ResetColor)?;
            Ok(())
        })?;

        let exe_txt = t
            .exe_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "не найден (можно скачать в Дополнительно)".to_string());
        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, " {:<16}", "Файл")?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", truncate(&exe_txt, box_w.saturating_sub(22)))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    }

    draw_box_bottom_plain(out, box_w)?;

    let toggle_lbl = if is_running {
        "Выключить TgWsProxy"
    } else {
        "Включить TgWsProxy"
    };
    let actions = [
        (toggle_lbl, "Запуск / остановка прокси (T)"),
        ("Подключить в Telegram", "Открыть прокси сразу в Telegram (C)"),
        ("← Назад", "Вернуться в Дополнительно"),
    ];

    if state.tgws_idx >= actions.len() {
        state.tgws_idx = actions.len() - 1;
    }

    draw_box_top(out, box_w, "Управление", "Enter / ЛКМ — выполнить")?;
    let base_row: u16 = 6;
    for (i, (label, desc)) in actions.iter().enumerate() {
        let row = base_row + i as u16;
        state.hits.tgws_rows.push(HitZone {
            row,
            col_start: 4,
            col_end: 36,
            index: i,
        });
        let cursor = i == state.tgws_idx;
        let hovered = state.hovered_row == Some(row);
        write_box_line_styled(out, box_w, |w| {
            if cursor || hovered {
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, "{}", if cursor { " » " } else { "   " })?;
                w.queue(SetAttribute(Attribute::Bold))?;
                write!(w, "{:<30}", label)?;
                w.queue(SetAttribute(Attribute::Reset))?;
            } else {
                write!(w, "   {:<30}", label)?;
            }
            if hovered && !cursor {
                w.queue(SetForegroundColor(Color::Cyan))?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
            }
            write!(w, " {}", desc)?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    }
    draw_box_bottom_plain(out, box_w)?;

    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

fn render_extras<W: Write>(out: &mut W, state: &mut AppState, box_w: usize) -> io::Result<()> {
    let shared_dir = shared_apps_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "%LOCALAPPDATA%\\MarLanLan\\Booomar".to_string());

    draw_box_top(
        out,
        box_w,
        "BoooMar · Проверка и загрузка",
        "Менеджер инструментов",
    )?;
    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<18}", "Общая папка")?;
        w.queue(ResetColor)?;
        write!(w, " {}", truncate(&shared_dir, box_w.saturating_sub(24)))?;
        Ok(())
    })?;
    draw_box_bottom_plain(out, box_w)?;

    draw_box_top(out, box_w, "Программы", "Enter / ЛКМ — скачать в общую папку")?;
    let base_row: u16 = 4;

    if !state.extras_tools.is_empty() && state.extras_idx >= state.extras_tools.len() {
        state.extras_idx = state.extras_tools.len() - 1;
    }

    for (i, tool) in state.extras_tools.iter().enumerate() {
        let row = base_row + i as u16;
        state.hits.extras_install_rows.push(HitZone {
            row,
            col_start: 4,
            col_end: 24,
            index: i,
        });
        let cursor = i == state.extras_idx;
        let hovered = state.hovered_row == Some(row);

        write_box_line_styled(out, box_w, |w| {
            if cursor {
                w.queue(SetForegroundColor(Color::Cyan))?;
                write!(w, " » ")?;
            } else {
                write!(w, "   ")?;
            }
            if tool.installed_path.is_some() {
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, "✓ ")?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "· ")?;
            }
            if cursor || hovered {
                w.queue(SetForegroundColor(Color::Cyan))?;
                w.queue(SetAttribute(Attribute::Bold))?;
            } else {
                w.queue(ResetColor)?;
            }
            write!(w, "{:<18}", tool.name)?;
            w.queue(SetAttribute(Attribute::Reset))?;

            if let Some(path) = &tool.installed_path {
                if tool.has_update {
                    w.queue(SetForegroundColor(Color::Yellow))?;
                    let tag = tool.latest_tag.as_deref().unwrap_or("обнова");
                    write!(w, " {:<16}", format!("↑ Обновить ({})", truncate(tag, 7)))?;
                } else {
                    w.queue(SetForegroundColor(Color::Green))?;
                    write!(w, " {:<16}", "✓ Установлен")?;
                }
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(
                    w,
                    " {}",
                    truncate(&path.display().to_string(), box_w.saturating_sub(44))
                )?;
            } else {
                w.queue(SetForegroundColor(Color::Yellow))?;
                write!(w, " {:<20}", "Не найден [скачать]")?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " {}", truncate(tool.description, box_w.saturating_sub(48)))?;
            }
            w.queue(ResetColor)?;
            Ok(())
        })?;
    }

    draw_box_bottom_plain(out, box_w)?;

    if let Some(note) = &state.status_note {
        out.queue(SetForegroundColor(Color::Yellow))?;
        write!(out, "\x1b[K\r\n  ● {}\x1b[K\r\n", note)?;
        out.queue(ResetColor)?;
    }
    Ok(())
}

fn draw_box_top<W: Write>(out: &mut W, box_w: usize, left: &str, right: &str) -> io::Result<()> {
    let title = format!(" {} · {} ", left, right);
    let inner = box_w.saturating_sub(2);
    let title_len = title.chars().count();
    let left_dashes = inner.saturating_sub(title_len) / 2;
    let right_dashes = inner.saturating_sub(title_len).saturating_sub(left_dashes);

    out.queue(SetForegroundColor(Color::Cyan))?;
    write!(out, "╭{}", "─".repeat(left_dashes))?;
    out.queue(SetForegroundColor(Color::White))?;
    out.queue(SetAttribute(Attribute::Bold))?;
    write!(out, " {} ", left)?;
    out.queue(SetAttribute(Attribute::Reset))?;
    out.queue(SetForegroundColor(Color::Cyan))?;
    write!(out, "· {} ", right)?;
    write!(out, "{}╮\x1b[K\r\n", "─".repeat(right_dashes))?;
    out.queue(ResetColor)?;
    Ok(())
}

fn draw_box_bottom_plain<W: Write>(out: &mut W, box_w: usize) -> io::Result<()> {
    let inner = box_w.saturating_sub(2);
    out.queue(SetForegroundColor(Color::Cyan))?;
    write!(out, "╰{}╯\x1b[K\r\n", "─".repeat(inner))?;
    out.queue(ResetColor)?;
    Ok(())
}

fn write_box_line_styled<W, F>(out: &mut W, box_w: usize, draw_inner: F) -> io::Result<()>
where
    W: Write,
    F: FnOnce(&mut Vec<u8>) -> io::Result<()>,
{
    let mut buf = Vec::with_capacity(128);
    draw_inner(&mut buf)?;
    let rendered = String::from_utf8_lossy(&buf);
    let visible_len = visible_char_len(&rendered);
    let inner_w = box_w.saturating_sub(2);
    let pad = inner_w.saturating_sub(visible_len);

    out.queue(SetForegroundColor(Color::Cyan))?;
    write!(out, "│")?;
    out.queue(ResetColor)?;
    out.write_all(&buf)?;
    write!(out, "{}", " ".repeat(pad))?;
    out.queue(SetForegroundColor(Color::Cyan))?;
    write!(out, "│\x1b[K\r\n")?;
    out.queue(ResetColor)?;
    Ok(())
}

fn render_mini_bar(pct: f64, width: usize) -> String {
    let clamped = pct.clamp(0.0, 100.0);
    let filled = ((clamped / 100.0) * width as f64).round() as usize;
    let empty = width.saturating_sub(filled);
    format!("[{}{}]", "█".repeat(filled), "░".repeat(empty))
}

fn visible_char_len(s: &str) -> usize {
    let mut count = 0usize;
    let mut in_esc = false;
    for ch in s.chars() {
        if in_esc {
            if ch == 'm' || ch == '\\' {
                in_esc = false;
            }
            continue;
        }
        if ch == '\x1b' {
            in_esc = true;
            continue;
        }
        count += 1;
    }
    count
}

fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 1 {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    } else {
        s.chars().take(max_chars).collect()
    }
}

pub fn restore_terminal() {
    let mut stdout = io::stdout();
    let _ = stdout.queue(Show);
    let _ = stdout.queue(ResetColor);
    let _ = stdout.flush();
    let _ = terminal::disable_raw_mode();
}
