use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::apps::{
    identify_app, is_shell_boundary, is_standalone_known_app, is_system_protected, AppCategory,
    AppIdentity,
};
use crate::config::WhitelistConfig;

#[derive(Debug, Clone)]
pub struct AppGroup {
    pub group_key: String,
    pub display_name: String,
    pub description: String,
    pub category: AppCategory,
    pub raw_names: BTreeSet<String>,
    pub pids: Vec<Pid>,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct VramInfo {
    pub gpu_name: String,
    pub used_mb: u64,
    pub total_mb: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoostPreset {
    AllExceptDiscordAndSteam,
    AllExceptDiscord,
    MaxFps,
    LightClean,
}

impl BoostPreset {
    pub fn title(self) -> &'static str {
        match self {
            Self::AllExceptDiscordAndSteam => "Всё кроме Discord и Steam",
            Self::AllExceptDiscord => "Всё кроме Discord",
            Self::MaxFps => "Закрыть всё (кроме Whitelist)",
            Self::LightClean => "Лёгкая очистка (браузеры + OBS + музыка)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct KillReport {
    pub preset_label: String,
    pub apps_closed: usize,
    pub procs_killed: usize,
    pub freed_bytes: u64,
    pub vram_before_mb: Option<u64>,
    pub vram_after_mb: Option<u64>,
    pub mini_opt_note: Option<String>,
}

struct ProcNode<'a> {
    raw_name: Cow<'a, str>,
    parent: Option<Pid>,
    exe: Option<&'a Path>,
    memory: u64,
}

pub struct SystemSnapshot {
    pub sys: System,
    pub total_ram: u64,
    pub used_ram: u64,
    pub groups: Vec<AppGroup>,
    pub vram: Option<VramInfo>,
    /// Processes/groups that Windows protected (e.g. PPL) and cannot be terminated.
    pub unkillable_keys: HashSet<String>,
}

impl SystemSnapshot {
    pub fn new() -> Self {
        let sys = System::new();
        let mut snap = Self {
            sys,
            total_ram: 0,
            used_ram: 0,
            groups: Vec::new(),
            vram: None,
            unkillable_keys: HashSet::new(),
        };
        snap.refresh(true);
        snap
    }

    pub fn refresh_ram_only(&mut self) {
        self.sys.refresh_memory();
        self.total_ram = self.sys.total_memory();
        self.used_ram = self.sys.used_memory();
    }

    pub fn refresh(&mut self, refresh_external: bool) {
        self.sys.refresh_memory();
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_memory()
                .with_exe(UpdateKind::OnlyIfNotSet),
        );

        self.total_ram = self.sys.total_memory();
        self.used_ram = self.sys.used_memory();
        if refresh_external {
            self.vram = query_nvidia_vram();
        }

        let self_pid = Pid::from_u32(std::process::id());
        let mut nodes: HashMap<Pid, ProcNode> = HashMap::with_capacity(self.sys.processes().len());

        for (pid, proc_) in self.sys.processes() {
            nodes.insert(
                *pid,
                ProcNode {
                    raw_name: proc_.name().to_string_lossy(),
                    parent: proc_.parent(),
                    exe: proc_.exe(),
                    memory: proc_.memory(),
                },
            );
        }

        let mut map: BTreeMap<String, AppGroup> = BTreeMap::new();

        for (&pid, node) in &nodes {
            if pid == self_pid {
                continue;
            }
            if is_system_protected(node.raw_name.as_ref(), node.exe) {
                continue;
            }

            let id = resolve_group_identity(pid, &nodes);
            let entry = map.entry(id.group_key.clone()).or_insert_with(|| AppGroup {
                group_key: id.group_key,
                display_name: id.display_name,
                description: id.description,
                category: id.category,
                raw_names: BTreeSet::new(),
                pids: Vec::new(),
                memory_bytes: 0,
            });

            entry.raw_names.insert(node.raw_name.to_string());
            entry.pids.push(pid);
            entry.memory_bytes = entry.memory_bytes.saturating_add(node.memory);
        }

        drop(nodes);
        let mut groups: Vec<AppGroup> = map.into_values().collect();
        groups.sort_by(|a, b| {
            b.memory_bytes
                .cmp(&a.memory_bytes)
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        groups.shrink_to_fit();
        self.groups = groups;
        trim_self_working_set();
    }

    pub fn discord_group(&self) -> Option<&AppGroup> {
        self.groups
            .iter()
            .find(|g| g.category == AppCategory::Discord)
    }

    pub fn steam_group(&self) -> Option<&AppGroup> {
        self.groups.iter().find(|g| g.category == AppCategory::Steam)
    }

    /// Count only non-whitelisted, killable app groups.
    pub fn killable_summary(&self, whitelist: &WhitelistConfig) -> (usize, usize, u64) {
        let mut apps = 0usize;
        let mut procs = 0usize;
        let mut bytes = 0u64;
        for g in &self.groups {
            if whitelist.is_whitelisted(&g.group_key) || self.unkillable_keys.contains(&g.group_key) {
                continue;
            }
            apps += 1;
            procs += g.pids.len();
            bytes = bytes.saturating_add(g.memory_bytes);
        }
        (apps, procs, bytes)
    }

    pub fn targets_for_preset(&self, preset: BoostPreset, whitelist: &WhitelistConfig) -> Vec<String> {
        self.groups
            .iter()
            .filter(|g| {
                if whitelist.is_whitelisted(&g.group_key)
                    || self.unkillable_keys.contains(&g.group_key)
                {
                    return false;
                }
                match preset {
                    BoostPreset::AllExceptDiscordAndSteam => {
                        g.category != AppCategory::Discord && g.category != AppCategory::Steam
                    }
                    BoostPreset::AllExceptDiscord => g.category != AppCategory::Discord,
                    BoostPreset::MaxFps => true,
                    BoostPreset::LightClean => matches!(
                        g.category,
                        AppCategory::Browser | AppCategory::Overlay | AppCategory::Media
                    ),
                }
            })
            .map(|g| g.group_key.clone())
            .collect()
    }

    pub fn preset_summary(&self, preset: BoostPreset, whitelist: &WhitelistConfig) -> (usize, u64) {
        let targets: BTreeSet<String> = self
            .targets_for_preset(preset, whitelist)
            .into_iter()
            .collect();
        let mut count = 0usize;
        let mut bytes = 0u64;
        for g in &self.groups {
            if targets.contains(&g.group_key) {
                count += 1;
                bytes = bytes.saturating_add(g.memory_bytes);
            }
        }
        (count, bytes)
    }

    /// Terminate all processes belonging to the given `group_keys` plus any live descendants.
    /// Whitelisted groups are always protected.
    pub fn kill_groups(
        &mut self,
        group_keys: &[String],
        whitelist: &WhitelistConfig,
        label: &str,
    ) -> KillReport {
        self.kill_groups_with_opt(group_keys, whitelist, label, false)
    }

    /// Same as `kill_groups`, optionally running a safe mini-optimization (RAM trim + DNS flush + temp cleanup).
    pub fn kill_groups_with_opt(
        &mut self,
        group_keys: &[String],
        whitelist: &WhitelistConfig,
        label: &str,
        run_mini_opt: bool,
    ) -> KillReport {
        let vram_before_mb = self.vram.as_ref().map(|v| v.used_mb);
        let key_set: BTreeSet<&str> = group_keys
            .iter()
            .map(String::as_str)
            .filter(|k| !whitelist.is_whitelisted(k))
            .collect();

        let mut apps_closed = 0usize;
        let mut target_pids: BTreeSet<Pid> = BTreeSet::new();

        for group in &self.groups {
            if key_set.contains(group.group_key.as_str()) {
                apps_closed += 1;
                for pid in &group.pids {
                    target_pids.insert(*pid);
                }
            }
        }

        let mut all_pids_to_kill = expand_descendants(&self.sys, &target_pids);
        all_pids_to_kill.sort_by_key(|pid| !target_pids.contains(pid));

        let mut procs_killed = 0usize;
        let mut freed_bytes = 0u64;
        let mut fallback_pids = Vec::new();
        for pid in &all_pids_to_kill {
            if let Some(proc_) = self.sys.process(*pid) {
                let mem = proc_.memory();
                if proc_.kill() {
                    procs_killed += 1;
                    freed_bytes = freed_bytes.saturating_add(mem);
                } else {
                    fallback_pids.push((*pid, mem));
                }
            }
        }

        for (pid, mem) in fallback_pids {
            let status = hidden_command("taskkill")
                .args(["/F", "/T", "/PID", &pid.as_u32().to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if matches!(status, Ok(s) if s.success()) {
                procs_killed += 1;
                freed_bytes = freed_bytes.saturating_add(mem);
            }
        }

        if procs_killed > 0 {
            for _ in 0..5 {
                std::thread::sleep(std::time::Duration::from_millis(90));
                self.sys.refresh_processes_specifics(
                    ProcessesToUpdate::All,
                    true,
                    ProcessRefreshKind::nothing(),
                );
                let any_alive = all_pids_to_kill
                    .iter()
                    .any(|p| self.sys.process(*p).is_some());
                if !any_alive {
                    break;
                }
            }
        }

        let mini_opt_note = if run_mini_opt {
            Some(crate::optimize::run_mini_optimization())
        } else {
            None
        };

        self.refresh(true);

        for key in key_set {
            if self.groups.iter().any(|g| g.group_key == key) {
                self.unkillable_keys.insert(key.to_string());
            }
        }
        let vram_after_mb = self.vram.as_ref().map(|v| v.used_mb);

        KillReport {
            preset_label: label.to_string(),
            apps_closed,
            procs_killed,
            freed_bytes,
            vram_before_mb,
            vram_after_mb,
            mini_opt_note,
        }
    }
}

/// Walk up the parent chain (stopping at shell boundaries or standalone known apps)
/// so helper/engine children like `Lively.exe -> mpv.exe` inherit the parent group,
/// while independent apps like `Discord.exe -> Telegram.exe` remain separate.
fn resolve_group_identity(pid: Pid, nodes: &HashMap<Pid, ProcNode<'_>>) -> AppIdentity {
    if let Some(node) = nodes.get(&pid) {
        if is_standalone_known_app(node.raw_name.as_ref()) {
            return identify_app(node.raw_name.as_ref(), node.exe);
        }
    }

    let mut root_pid = pid;
    let mut cur = pid;
    let mut visited: HashSet<Pid> = HashSet::new();

    for _ in 0..12 {
        if !visited.insert(cur) {
            break;
        }
        let Some(node) = nodes.get(&cur) else {
            break;
        };
        let Some(parent_pid) = node.parent else {
            break;
        };
        if parent_pid == cur {
            break;
        }
        let Some(parent_node) = nodes.get(&parent_pid) else {
            break;
        };

        if is_shell_boundary(parent_node.raw_name.as_ref())
            || is_system_protected(parent_node.raw_name.as_ref(), parent_node.exe)
        {
            break;
        }

        root_pid = parent_pid;
        cur = parent_pid;
    }

    if let Some(chosen) = nodes.get(&root_pid) {
        identify_app(chosen.raw_name.as_ref(), chosen.exe)
    } else {
        identify_app("", None)
    }
}

fn expand_descendants(sys: &System, seeds: &BTreeSet<Pid>) -> Vec<Pid> {
    let mut all = seeds.clone();
    let mut changed = true;
    while changed {
        changed = false;
        for (pid, proc_) in sys.processes() {
            if let Some(parent) = proc_.parent() {
                if all.contains(&parent) && !all.contains(pid) {
                    all.insert(*pid);
                    changed = true;
                }
            }
        }
    }
    all.into_iter().collect()
}

pub fn hidden_command(program: &str) -> Command {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    cmd
}

fn query_nvidia_vram() -> Option<VramInfo> {
    let mut cmd = hidden_command("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.used,memory.total",
        "--format=csv,noheader,nounits",
    ]);

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next()?.trim();
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return None;
    }

    let gpu_name = parts[0]
        .strip_prefix("NVIDIA GeForce ")
        .unwrap_or(parts[0])
        .to_string();
    let used_mb = parts[1].parse::<u64>().ok()?;
    let total_mb = parts[2].parse::<u64>().ok()?;

    Some(VramInfo {
        gpu_name,
        used_mb,
        total_mb,
    })
}

/// Ask Windows to trim unused pages from BoooMar's own working set so RAM stays minimal (~1-3 MB).
#[cfg(target_os = "windows")]
pub fn trim_self_working_set() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(
            h_process: isize,
            dw_minimum_working_set_size: usize,
            dw_maximum_working_set_size: usize,
        ) -> i32;
    }
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn trim_self_working_set() {}

pub fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else {
        format!("{:.0} MB", b / MB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_process_inherits_lively_but_not_explorer() {
        let mut nodes = HashMap::new();
        let p_explorer = Pid::from_u32(100);
        let p_lively = Pid::from_u32(200);
        let p_mpv_lively = Pid::from_u32(201);
        let p_mpv_standalone = Pid::from_u32(301);

        nodes.insert(
            p_explorer,
            ProcNode {
                raw_name: "explorer.exe".into(),
                parent: None,
                exe: None,
                memory: 100,
            },
        );
        nodes.insert(
            p_lively,
            ProcNode {
                raw_name: "Lively.exe".into(),
                parent: Some(p_explorer),
                exe: None,
                memory: 100,
            },
        );
        nodes.insert(
            p_mpv_lively,
            ProcNode {
                raw_name: "mpv.exe".into(),
                parent: Some(p_lively),
                exe: None,
                memory: 100,
            },
        );
        nodes.insert(
            p_mpv_standalone,
            ProcNode {
                raw_name: "mpv.exe".into(),
                parent: Some(p_explorer),
                exe: None,
                memory: 100,
            },
        );

        let inherited = resolve_group_identity(p_mpv_lively, &nodes);
        assert_eq!(inherited.group_key, "lively");
        assert_eq!(inherited.display_name, "Lively Wallpaper");

        let standalone = resolve_group_identity(p_mpv_standalone, &nodes);
        assert_eq!(standalone.group_key, "mpv");
        assert_eq!(standalone.display_name, "MPV Player");
    }
}
