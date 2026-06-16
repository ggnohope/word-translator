use std::path::Path;

use serde::{Deserialize, Serialize};

const KEYRING_SERVICE: &str = "com.hoalam.wordtranslator";
const KEYRING_ACCOUNT: &str = "anthropic-api-key";
const KEYRING_GEMINI_ACCOUNT: &str = "gemini-api-key";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Claude,
    Ollama,
    Gemini,
}

fn default_engine() -> Engine {
    Engine::Ollama
}

fn default_ollama_model() -> String {
    "qwen2.5:7b".into()
}

fn default_gemini_model() -> String {
    "gemini-2.0-flash".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub hotkey: String,
    pub model: String,
    pub theme: Theme,
    #[serde(default = "default_engine")]
    pub engine: Engine,
    #[serde(default = "default_ollama_model")]
    pub ollama_model: String,
    #[serde(default = "default_gemini_model")]
    pub gemini_model: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: "Alt+D".into(),
            model: "claude-haiku-4-5".into(),
            theme: Theme::Dark,
            engine: Engine::Ollama,
            ollama_model: "qwen2.5:7b".into(),
            gemini_model: "gemini-2.0-flash".into(),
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

/// Read the Gemini API key from the OS keychain. Ok(None) if unset.
pub fn get_gemini_api_key() -> Result<Option<String>, String> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_GEMINI_ACCOUNT).map_err(|e| e.to_string())?;
    match entry.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn set_gemini_api_key(key: &str) -> Result<(), String> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_GEMINI_ACCOUNT).map_err(|e| e.to_string())?;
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
    fn default_engine_is_ollama() {
        let c = Config::default();
        assert_eq!(c.engine, Engine::Ollama);
        assert_eq!(c.ollama_model, "qwen2.5:7b");
    }

    #[test]
    fn old_config_without_engine_fields_loads_with_defaults() {
        // Simulate a config.json written before the engine fields existed.
        let dir = std::env::temp_dir().join("wt-test-config-legacy");
        let path = dir.join("config.json");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(
            &path,
            r#"{"hotkey":"Alt+D","model":"claude-haiku-4-5","theme":"dark"}"#,
        )
        .unwrap();
        let loaded = Config::load(&path);
        assert_eq!(loaded.engine, Engine::Ollama); // from serde default
        assert_eq!(loaded.ollama_model, "qwen2.5:7b"); // from serde default
        assert_eq!(loaded.hotkey, "Alt+D");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_gemini_model_is_flash() {
        assert_eq!(Config::default().gemini_model, "gemini-2.0-flash");
    }

    #[test]
    fn old_config_without_gemini_model_loads_with_default() {
        let dir = std::env::temp_dir().join("wt-test-config-gemini");
        let path = dir.join("config.json");
        let _ = std::fs::create_dir_all(&dir);
        // legacy config that predates the gemini_model field (and engine fields)
        std::fs::write(
            &path,
            r#"{"hotkey":"Alt+D","model":"claude-haiku-4-5","theme":"dark"}"#,
        )
        .unwrap();
        let loaded = Config::load(&path);
        assert_eq!(loaded.gemini_model, "gemini-2.0-flash");
        let _ = std::fs::remove_dir_all(&dir);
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
