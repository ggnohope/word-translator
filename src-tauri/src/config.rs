use std::path::Path;

use serde::{Deserialize, Serialize};

const KEYRING_SERVICE: &str = "com.hoalam.wordtranslator";
const KEYRING_ACCOUNT: &str = "anthropic-api-key";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub hotkey: String,
    pub model: String,
    pub theme: Theme,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: "Alt+D".into(),
            model: "claude-haiku-4-5".into(),
            theme: Theme::Dark,
        }
    }
}

impl Config {
    /// Load config from `path`; return defaults if the file is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)
    }
}

/// Read the Anthropic API key from the OS keychain. Ok(None) if unset.
pub fn get_api_key() -> Result<Option<String>, String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT).map_err(|e| e.to_string())?;
    match entry.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn set_api_key(key: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT).map_err(|e| e.to_string())?;
    entry.set_password(key).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_haiku_and_alt_d() {
        let c = Config::default();
        assert_eq!(c.hotkey, "Alt+D");
        assert_eq!(c.model, "claude-haiku-4-5");
        assert_eq!(c.theme, Theme::Dark);
    }

    #[test]
    fn load_returns_default_when_missing() {
        let c = Config::load(Path::new("/nonexistent/path/config.json"));
        assert_eq!(c, Config::default());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = std::env::temp_dir().join("wt-test-config");
        let path = dir.join("config.json");
        let _ = std::fs::remove_file(&path);
        let mut c = Config::default();
        c.theme = Theme::System;
        c.hotkey = "Alt+T".into();
        c.save(&path).unwrap();
        let loaded = Config::load(&path);
        assert_eq!(loaded, c);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
