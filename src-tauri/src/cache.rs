use std::path::Path;

use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::models::{Mode, TranslationResult};

pub struct Cache {
    conn: Connection,
}

/// Stable cache key for a (text, mode, model) triple.
pub fn cache_key(text: &str, mode: &Mode, model: &str) -> String {
    let mode_str = match mode {
        Mode::Word => "word",
        Mode::Sentence => "sentence",
    };
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher.update(b"\x00");
    hasher.update(mode_str.as_bytes());
    hasher.update(b"\x00");
    hasher.update(model.as_bytes());
    format!("{:x}", hasher.finalize())
}

impl Cache {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        let cache = Cache { conn };
        cache.init()?;
        Ok(cache)
    }

    #[cfg(test)]
    pub fn in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        let cache = Cache { conn };
        cache.init()?;
        Ok(cache)
    }

    fn init(&self) -> rusqlite::Result<()> {
        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS translations (
                text_hash   TEXT PRIMARY KEY,
                source_text TEXT NOT NULL,
                mode        TEXT NOT NULL,
                result_json TEXT NOT NULL,
                created_at  INTEGER NOT NULL,
                hit_count   INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )?;
        Ok(())
    }

    /// Returns the cached result if present, incrementing `hit_count`.
    pub fn get(&self, key: &str) -> rusqlite::Result<Option<TranslationResult>> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT result_json FROM translations WHERE text_hash = ?1",
                [key],
                |row| row.get(0),
            )
            .ok();
        match json {
            Some(j) => {
                self.conn.execute(
                    "UPDATE translations SET hit_count = hit_count + 1 WHERE text_hash = ?1",
                    [key],
                )?;
                let result = serde_json::from_str(&j)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                Ok(Some(result))
            }
            None => Ok(None),
        }
    }

    pub fn put(
        &self,
        key: &str,
        source_text: &str,
        mode: &Mode,
        result: &TranslationResult,
    ) -> rusqlite::Result<()> {
        let mode_str = match mode {
            Mode::Word => "word",
            Mode::Sentence => "sentence",
        };
        let json = serde_json::to_string(result)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO translations
               (text_hash, source_text, mode, result_json, created_at, hit_count)
             VALUES (?1, ?2, ?3, ?4, CAST(strftime('%s','now') AS INTEGER), 0)",
            rusqlite::params![key, source_text, mode_str, json],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Example, Sense};

    fn sample() -> TranslationResult {
        TranslationResult {
            mode: Mode::Word,
            primary: "địa chỉ".into(),
            senses: vec![Sense { pos: "n.".into(), vi: "địa chỉ".into(), note: "".into() }],
            examples: vec![Example {
                en: "x".into(),
                vi: "y".into(),
                context: "z".into(),
            }],
        }
    }

    #[test]
    fn cache_key_is_stable_and_mode_sensitive() {
        let a = cache_key("address", &Mode::Word, "claude-haiku-4-5");
        let b = cache_key("address", &Mode::Word, "claude-haiku-4-5");
        let c = cache_key("address", &Mode::Sentence, "claude-haiku-4-5");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn get_returns_none_on_miss() {
        let cache = Cache::in_memory().unwrap();
        assert!(cache.get("missing").unwrap().is_none());
    }

    #[test]
    fn put_then_get_round_trips() {
        let cache = Cache::in_memory().unwrap();
        let key = cache_key("address", &Mode::Word, "claude-haiku-4-5");
        cache.put(&key, "address", &Mode::Word, &sample()).unwrap();
        let got = cache.get(&key).unwrap();
        assert_eq!(got, Some(sample()));
    }
}
