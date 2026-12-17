use std::collections::BTreeSet;
use std::io::{self, BufWriter, Write};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    style::{Attribute, Color, ResetColor, SetAttribute, SetForegroundColor},
    terminal::{self, Clear, ClearType},
    QueueableCommand,
};

use crate::config::WhitelistConfig;
use crate::extras::{shared_apps_dir, ExtraToolEntry};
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
    pub extras_menu_rows: Vec<HitZone>,
    pub zapret_rows: Vec<HitZone>,
    pub vpn_rows: Vec<HitZone>,
    pub extras_install_rows: Vec<HitZone>,
}

impl HitZones {
    pub fn clear(&mut self) {
        self.github_link = None;
        self.menu_rows.clear();
        self.picker_rows.clear();
        self.whitelist_rows.clear();
        self.extras_menu_rows.clear();
        self.zapret_rows.clear();
        self.vpn_rows.clear();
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
    pub extras_menu_idx: usize,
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
    pub extras_tools: Vec<ExtraToolEntry>,
    pub extras_idx: usize,
    pub last_report: Option<KillReport>,
    pub status_note: Option<String>,
    pub hovered_github: bool,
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
            extras_menu_idx: 0,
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
            extras_tools: Vec::new(),
            extras_idx: 0,
            last_report: None,
            status_note: None,
            hovered_github: false,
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

    // ── Top Box: System & Key Apps ──────────────────────────────────────────
    draw_box_top(out, box_w, "BoooMar", "Game Booster & Process Manager")?;
    row += 1;

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetAttribute(Attribute::Bold))?;
        write!(
            w,
            " {:<16} {:<26} {:<16} {}",
            "Resource", "Status", "Processes", "Details"
        )?;
        w.queue(SetAttribute(Attribute::Reset))?;
        Ok(())
    })?;
    row += 1;

    // RAM row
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

    // GPU VRAM row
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

    // Discord row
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

    // Steam row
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

    // Killable summary row (excludes whitelisted apps!)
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

    // ── Muted Info + Clickable GitHub Link ──────────────────────────────────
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

    // ── Second Box: Last Boost Report OR Top Active Consumers ───────────────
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

    // ── Spacer before Action Menu ───────────────────────────────────────────
    write!(out, "\x1b[K\r\n")?;
    row += 1;

    // ── Action Menu (with mini-categories and right-aligned hints) ──────────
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
            MenuAction::OpenWhitelist => "Защита программ от пресетов".to_string(),
            MenuAction::OpenExtras => "Zapret, VPN (INCY), TgWsProxy, загрузки".to_string(),
            MenuAction::Quit => "Выход из программы (Esc / Q)".to_string(),
        };

        let is_selected = idx == state.menu_idx;
        let is_hovered = state.hovered_row == Some(row);

        // Hit zone covers the entire left label column without touching the description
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

    // ── Bottom Notification Area ────────────────────────────────────────────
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
            "   {:<4} {:<27} {:<8} {:<10} {}",
            "Sel", "App", "Procs", "RAM", "Category"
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
            let name_s = truncate(&sanitize_ui_text(&g.display_name), 26);
            state.hits.picker_rows.push(HitZone {
                row,
                col_start: 4,
                col_end: 35,
                index: abs_i,
            });
            let cursor = abs_i == state.picker_idx;
            let hovered = state.hovered_row == Some(row);
            let checked = state.selected_keys.contains(&g.group_key);
            let is_wl = whitelist.is_whitelisted(&g.group_key);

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
                write!(w, "{:<27}", name_s)?;
                w.queue(SetAttribute(Attribute::Reset))?;

                write!(w, " {:>3} pr  ", g.pids.len())?;
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, "{:>9} ", format_bytes(g.memory_bytes))?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " {}", g.category.label())?;
                if is_wl {
                    w.queue(SetForegroundColor(Color::Yellow))?;
                    write!(w, " [wl]")?;
                }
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
    let mut keys: Vec<(String, String)> = snap
        .groups
        .iter()
        .map(|g| (g.group_key.clone(), g.display_name.clone()))
        .collect();
    for saved in &whitelist.protected_keys {
        if !keys.iter().any(|(k, _)| k == saved) {
            keys.push((saved.clone(), saved.clone()));
        }
    }

    if keys.is_empty() {
        state.whitelist_idx = 0;
    } else if state.whitelist_idx >= keys.len() {
        state.whitelist_idx = keys.len() - 1;
    }

    draw_box_top(out, box_w, "BoooMar · Исключения (Whitelist)", "Защита от пресетов")?;

    let max_rows = term_h.saturating_sub(9).max(6);
    let start = state.whitelist_idx.saturating_sub(max_rows / 2);
    let end = (start + max_rows).min(keys.len());

    for (rel_i, (key, name)) in keys[start..end].iter().enumerate() {
        let abs_i = start + rel_i;
        let row = 1 + rel_i as u16;
        let name_s = truncate(&sanitize_ui_text(name), 31);
        state.hits.whitelist_rows.push(HitZone {
            row,
            col_start: 4,
            col_end: 40,
            index: abs_i,
        });
        let cursor = abs_i == state.whitelist_idx;
        let hovered = state.hovered_row == Some(row);
        let protected = whitelist.is_whitelisted(key);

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
            write!(w, "{:<32}", name_s)?;
            w.queue(SetAttribute(Attribute::Reset))?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " ({})", key)?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
    }

    draw_box_bottom_plain(out, box_w)?;
    Ok(())
}

fn render_extras_menu<W: Write>(
    out: &mut W,
    state: &mut AppState,
    box_w: usize,
) -> io::Result<()> {
    draw_box_top(out, box_w, "BoooMar · Дополнительно", "Инструменты и проверки")?;

    let mut row: u16 = 1;
    let desc_max = box_w.saturating_sub(56);

    for (i, (kind, title, desc)) in EXTRAS_MENU_ITEMS.iter().enumerate() {
        // Divider row between the 3 apps and Check/Back
        if matches!(kind, ExtrasMenuItem::CheckAndInstall) {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, "   {}", "─".repeat(box_w.saturating_sub(8)))?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
            row += 1;
        }

        let (status_txt, status_col) = match kind {
            ExtrasMenuItem::Zapret => match &state.zapret_status {
                Some(z) if z.is_running => ("✓ Активен".to_string(), Color::Green),
                _ => ("· Выключен".to_string(), Color::DarkGrey),
            },
            ExtrasMenuItem::Vpn => match &state.vpn_status {
                Some(v) if v.tunnel_running => ("✓ Подключён".to_string(), Color::Green),
                Some(v) if v.app_running => ("● Запущен".to_string(), Color::Yellow),
                _ => ("· Выключен".to_string(), Color::DarkGrey),
            },
            ExtrasMenuItem::TgWsProxy => match &state.tgws_status {
                Some(t) if t.is_running => ("✓ Активен".to_string(), Color::Green),
                _ => ("· Выключен".to_string(), Color::DarkGrey),
            },
            ExtrasMenuItem::CheckAndInstall => ("● Проверка".to_string(), Color::Cyan),
            ExtrasMenuItem::Back => (String::new(), Color::DarkGrey),
        };

        state.hits.extras_menu_rows.push(HitZone {
            row,
            col_start: 3,
            col_end: 35,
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
            write!(w, "{:<14}", status_txt)?;

            if hovered && !cursor {
                w.queue(SetForegroundColor(Color::Cyan))?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
            }
            write!(w, " {}", truncate(desc, desc_max))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;
        row += 1;
    }

    draw_box_bottom_plain(out, box_w)?;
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
            .unwrap_or_else(|| "не найден в C:\\Games\\My".to_string());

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
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(
                w,
                " Служба winws2: {}",
                if z.service_running { "да" } else { "нет" }
            )?;
            w.queue(ResetColor)?;
            Ok(())
        })?;

        write_box_line_styled(out, box_w, |w| {
            w.queue(SetForegroundColor(Color::Cyan))?;
            write!(w, " {:<16}", "Пресет")?;
            w.queue(ResetColor)?;
            let preset_txt = z.active_preset.as_deref().unwrap_or("—");
            write!(w, " {:<26}", truncate(preset_txt, 25))?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {}", truncate(&dir_str, box_w.saturating_sub(48)))?;
            w.queue(ResetColor)?;
            Ok(())
        })?;

        draw_box_bottom_plain(out, box_w)?;

        let preset_count = z.presets.len();
        if preset_count == 0 {
            state.zapret_idx = 0;
            state.zapret_scroll = 0;
        } else if state.zapret_idx >= preset_count {
            state.zapret_idx = preset_count - 1;
        }

        let max_rows = term_h.saturating_sub(11).max(6);
        if state.zapret_idx < state.zapret_scroll {
            state.zapret_scroll = state.zapret_idx;
        } else if state.zapret_idx >= state.zapret_scroll + max_rows {
            state.zapret_scroll = state.zapret_idx + 1 - max_rows;
        }

        draw_box_top(out, box_w, "Пресеты", "Enter / ЛКМ — запустить")?;
        let base_row: u16 = 5;

        if preset_count == 0 {
            write_box_line_styled(out, box_w, |w| {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " Пресеты в папке presets/ не найдены.")?;
                w.queue(ResetColor)?;
                Ok(())
            })?;
        } else {
            let end = (state.zapret_scroll + max_rows).min(preset_count);
            for (rel_i, name) in z.presets[state.zapret_scroll..end].iter().enumerate() {
                let abs_i = state.zapret_scroll + rel_i;
                let row = base_row + rel_i as u16;
                let name_s = truncate(name, box_w.saturating_sub(10));
                state.hits.zapret_rows.push(HitZone {
                    row,
                    col_start: 4,
                    col_end: (box_w / 2).max(32) as u16,
                    index: abs_i,
                });
                let cursor = abs_i == state.zapret_idx;
                let hovered = state.hovered_row == Some(row);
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

    write_box_line_styled(out, box_w, |w| {
        w.queue(SetForegroundColor(Color::Cyan))?;
        write!(w, " {:<16}", "Статус")?;
        if tun_run {
            w.queue(SetForegroundColor(Color::Green))?;
            write!(w, " {:<26}", "✓ Подключён (TUN)")?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " 127.0.0.1:10808 · серверов: {}", total_srv)?;
        } else if app_run {
            w.queue(SetForegroundColor(Color::Yellow))?;
            write!(w, " {:<26}", "● Запущен (ожидает)")?;
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " серверов: {}", total_srv)?;
        } else {
            w.queue(SetForegroundColor(Color::DarkGrey))?;
            write!(w, " {:<26}", "· Выключен")?;
            write!(w, " серверов: {}", total_srv)?;
        }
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

/// Convert regional indicator flags to `[XX]`, strip all emojis/pictographs/variation
/// selectors so terminal column widths never drift, and collapse double spaces.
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

    // Collapse multiple spaces created by removed emojis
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
        0x200D          // ZWJ
        | 0xFE0E..=0xFE0F // variation selectors
        | 0x2600..=0x27BF // dingbats / misc symbols (⚡, ❄, etc.)
        | 0x1F000..=0x1FAFF // all emoji & pictograph blocks
    )
}

fn render_tgws<W: Write>(out: &mut W, state: &AppState, box_w: usize) -> io::Result<()> {
    draw_box_top(out, box_w, "BoooMar · TgWsProxy", "WS-прокси для Telegram")?;

    if let Some(t) = &state.tgws_status {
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
            if t.port_open {
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, " ✓ Порт слушает")?;
            } else {
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(w, " · Порт не активен")?;
            }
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
                w.queue(SetForegroundColor(Color::Green))?;
                write!(w, " {:<14}", "Установлен")?;
                w.queue(SetForegroundColor(Color::DarkGrey))?;
                write!(
                    w,
                    " {}",
                    truncate(&path.display().to_string(), box_w.saturating_sub(42))
                )?;
            } else {
                w.queue(SetForegroundColor(Color::Yellow))?;
                let action_lbl = if tool.can_auto_install {
                    "Не найден [скачать]"
                } else {
                    "Не установлен"
                };
                write!(w, " {:<20}", action_lbl)?;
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

// ── Box Drawing Helpers (agy-manager aesthetic) ─────────────────────────────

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
