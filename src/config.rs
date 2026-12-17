use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// Stores user-configured protected app group keys (`whitelist.txt` in `%APPDATA%\BoooMar`).
pub struct WhitelistConfig {
    pub protected_keys: BTreeSet<String>,
    path: PathBuf,
}

impl WhitelistConfig {
    pub fn load() -> Self {
        let path = config_file_path();
        let mut protected_keys = BTreeSet::new();

        if let Ok(contents) = fs::read_to_string(&path) {
            for line in contents.lines() {
                let key = line.trim().to_ascii_lowercase();
                if !key.is_empty() && !key.starts_with('#') {
                    protected_keys.insert(key);
                }
            }
            // Ensure Zapret & TgWsProxy are protected by default if not yet configured
            let mut updated = false;
            for core_net in ["tgwsproxy", "zapret"] {
                if protected_keys.insert(core_net.to_string()) {
                    updated = true;
                }
            }
            let cfg = Self {
                protected_keys,
                path,
            };
            if updated {
                let _ = cfg.save();
            }
            return cfg;
        } else {
            // Sensible defaults on first launch: protect VPN/Proxy/Zapret tools
            for default_key in ["tgwsproxy", "zapret", "amnezia", "proxy_client", "incy"] {
                protected_keys.insert(default_key.to_string());
            }
        }

        Self {
            protected_keys,
            path,
        }
    }

    pub fn is_whitelisted(&self, group_key: &str) -> bool {
        self.protected_keys.contains(group_key)
    }

    pub fn toggle(&mut self, group_key: &str) {
        if self.protected_keys.contains(group_key) {
            self.protected_keys.remove(group_key);
        } else {
            self.protected_keys.insert(group_key.to_string());
        }
        let _ = self.save();
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = String::from("# BoooMar protected apps (one group_key per line)\n");
        for key in &self.protected_keys {
            out.push_str(key);
            out.push('\n');
        }
        fs::write(&self.path, out)
    }
}

fn config_file_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("BoooMar").join("whitelist.txt")
    } else {
        PathBuf::from("boooomar_whitelist.txt")
    }
}
