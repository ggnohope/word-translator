# Word Translator Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a macOS menu-bar app (Tauri) that, on a global hotkey, reads the currently-selected English text, translates it to Vietnamese with senses + multi-context examples via the Claude API, and shows the result in a borderless popup at the cursor.

**Architecture:** Tauri 2 app. Rust backend owns: global hotkey registration, selection capture (simulated ⌘C + clipboard), a `TranslationProvider` trait with a `ClaudeClient` (raw HTTP via `reqwest`) and a mock, a SQLite cache, and config/Keychain. A vanilla-TS web frontend renders the popup (Layout A, dark mode) and a settings window. The hotkey handler captures the selection, translates (cache → Claude), positions the popup at the cursor, and emits the result to the frontend over Tauri events.

**Tech Stack:** Rust, Tauri 2, `tauri-plugin-global-shortcut`, `reqwest`, `rusqlite` (bundled), `arboard`, `enigo`, `mouse_position`, `keyring`, `sha2`, `serde`/`serde_json`, `thiserror`, `async-trait`; TypeScript + Vite (`@tauri-apps/api`).

**Spec:** `docs/superpowers/specs/2026-06-16-word-translator-design.md`

**Scope note / deviation from spec:** Spec §3 lists streaming. v1 uses a **non-streaming** Claude request (Haiku + short text is fast, and structured-output JSON parses cleanly only when complete). Streaming is deferred to a documented future task (Task 14). The popup shows a loading state instead.

---

## File Structure

```
word-translator/
├── src-tauri/
│   ├── Cargo.toml                  # Rust deps + lib/bin config
│   ├── tauri.conf.json             # Tauri app config (windows, tray, bundle)
│   ├── build.rs                    # Tauri build script (scaffold default)
│   ├── capabilities/default.json   # Tauri permissions
│   └── src/
│       ├── main.rs                 # bin entry → calls lib run()
│       ├── lib.rs                  # app builder, state, setup, hotkey, commands
│       ├── models.rs               # shared types: Mode, Sense, Example, TranslationResult
│       ├── error.rs                # TranslateError
│       ├── detect.rs               # word/sentence detection (pure)
│       ├── cache.rs                # SQLite cache + cache_key
│       ├── claude.rs               # TranslationProvider trait, ClaudeClient, MockProvider, parsing
│       ├── translator.rs           # orchestration: cache → provider → cache
│       ├── config.rs               # Config JSON + Keychain API-key access
│       └── selection.rs            # capture selection via simulated ⌘C
├── src/                            # frontend
│   ├── popup.html                  # popup window document
│   ├── popup.ts                    # render TranslationResult (Layout A)
│   ├── settings.html               # settings window document
│   ├── settings.ts                 # settings form logic
│   └── styles.css                  # shared dark-mode styles
├── package.json
├── vite.config.ts
└── docs/superpowers/...            # spec + this plan
```

Each Rust module has one responsibility and a small surface. The testable core (`models`, `detect`, `cache`, `claude` parsing, `translator`, `config`) is unit-tested with TDD. Tauri glue (`selection`, hotkey, tray, windows) is verified with a manual smoke checklist because it depends on the OS event loop and Accessibility permissions.

---

### Task 1: Scaffold the Tauri project

**Files:**
- Create: whole `src-tauri/` + `src/` skeleton via the scaffolder, then trim to our structure.

- [ ] **Step 1: Scaffold with the Tauri CLI**

Run from the project root (`/Users/hoalam/Codes/word-translator`):

```bash
cd /Users/hoalam/Codes/word-translator
npm create tauri-app@latest . -- --template vanilla-ts --manager npm --identifier com.hoalam.wordtranslator --yes
npm install
npm install @tauri-apps/api@^2
npm install -D @tauri-apps/cli@^2
```

If the scaffolder refuses because the directory is non-empty, scaffold into a temp dir and copy `src-tauri/`, `src/`, `index.html`, `package.json`, `vite.config.ts`, `tsconfig.json` over, preserving the existing `.gitignore`, `docs/`, and `.git`.

- [ ] **Step 2: Verify it builds and runs in dev**

Run:

```bash
npm run tauri dev
```

Expected: a window opens showing the default Tauri starter page; terminal shows no Rust compile errors. Close the window to stop.

- [ ] **Step 3: Add the Rust dependencies**

Edit `src-tauri/Cargo.toml` — add under `[dependencies]` (keep the existing `tauri`, `serde`, `serde_json` lines the scaffolder added):

```toml
tauri-plugin-global-shortcut = "2"
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }
rusqlite = { version = "0.32", features = ["bundled"] }
arboard = "3"
enigo = "0.3"
mouse_position = "0.1"
keyring = "3"
sha2 = "0.10"
thiserror = "2"
async-trait = "0.1"
tokio = { version = "1", features = ["time"] }
```

- [ ] **Step 4: Verify dependencies resolve**

Run:

```bash
cargo build --manifest-path src-tauri/Cargo.toml
```

Expected: PASS (downloads + compiles all crates, no errors).

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "chore: scaffold Tauri vanilla-ts project with dependencies"
```

---

### Task 2: Shared domain types (`models.rs`)

**Files:**
- Create: `src-tauri/src/models.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod models;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/models.rs`:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Word,
    Sentence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sense {
    pub pos: String,
    pub vi: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub en: String,
    pub vi: String,
    pub context: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslationResult {
    pub mode: Mode,
    pub primary: String,
    pub senses: Vec<Sense>,
    pub examples: Vec<Example>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_result_round_trips_through_json() {
        let original = TranslationResult {
            mode: Mode::Word,
            primary: "địa chỉ".into(),
            senses: vec![Sense {
                pos: "n.".into(),
                vi: "địa chỉ".into(),
                note: "nơi cư trú".into(),
            }],
            examples: vec![Example {
                en: "We must address this.".into(),
                vi: "Ta phải giải quyết việc này.".into(),
                context: "công việc".into(),
            }],
        };
        let json = serde_json::to_string(&original).unwrap();
        let parsed: TranslationResult = serde_json::from_str(&json).unwrap();
        assert_eq!(original, parsed);
    }

    #[test]
    fn mode_serializes_lowercase() {
        assert_eq!(serde_json::to_string(&Mode::Sentence).unwrap(), "\"sentence\"");
    }
}
```

Add to the top of `src-tauri/src/lib.rs` (above the existing `run` function / `#[cfg_attr(...)]`):

```rust
mod models;
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml models::`
Expected: FAILS to compile only if `mod models;` is missing; otherwise the tests run. (If it compiles and passes immediately, that's acceptable — the type definitions and tests were written together. Proceed.)

- [ ] **Step 3: (implementation already in Step 1)**

The type definitions are the implementation. No further code needed.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml models::`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/models.rs src-tauri/src/lib.rs
git commit -m "feat: add shared domain types (TranslationResult, Mode, Sense, Example)"
```

---

### Task 3: Error type (`error.rs`)

**Files:**
- Create: `src-tauri/src/error.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod error;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/error.rs`:

```rust
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error, Serialize, Clone, PartialEq)]
#[serde(tag = "kind", content = "message")]
pub enum TranslateError {
    #[error("no API key configured")]
    NoApiKey,
    #[error("nothing selected")]
    EmptySelection,
    #[error("network error: {0}")]
    Network(String),
    #[error("API error ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("could not parse model response: {0}")]
    Parse(String),
    #[error("request was refused")]
    Refusal,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_with_kind_tag() {
        let json = serde_json::to_string(&TranslateError::NoApiKey).unwrap();
        assert!(json.contains("\"kind\":\"NoApiKey\""), "got {json}");
    }

    #[test]
    fn api_error_carries_status() {
        let err = TranslateError::Api { status: 429, message: "rate limited".into() };
        assert_eq!(err.to_string(), "API error (429): rate limited");
    }
}
```

Add `mod error;` to `src-tauri/src/lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml error::`
Expected: compiles and runs (definitions + tests written together). If a compile error about `serde(tag...)` on a non-struct-variant appears, note that `#[serde(tag, content)]` is valid for this mixed enum — verify the `Api` variant uses named fields as written.

- [ ] **Step 3: (implementation in Step 1)**

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml error::`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/error.rs src-tauri/src/lib.rs
git commit -m "feat: add TranslateError type"
```

---

### Task 4: Word/sentence detection (`detect.rs`)

**Files:**
- Create: `src-tauri/src/detect.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod detect;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/detect.rs`:

```rust
use crate::models::Mode;

/// A selection of 1–3 whitespace-separated tokens is treated as a "word lookup";
/// anything longer is a "sentence". Caller must ensure `text` is non-empty (trimmed).
pub fn detect_mode(text: &str) -> Mode {
    match text.split_whitespace().count() {
        0..=3 => Mode::Word,
        _ => Mode::Sentence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_word_is_word_mode() {
        assert_eq!(detect_mode("address"), Mode::Word);
    }

    #[test]
    fn short_phrase_is_word_mode() {
        assert_eq!(detect_mode("take care of"), Mode::Word);
    }

    #[test]
    fn long_text_is_sentence_mode() {
        assert_eq!(detect_mode("We must address this issue now."), Mode::Sentence);
    }

    #[test]
    fn extra_whitespace_does_not_change_mode() {
        assert_eq!(detect_mode("  hello   world  "), Mode::Word);
    }
}
```

Add `mod detect;` to `src-tauri/src/lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml detect::`
Expected: compiles and runs. (Logic + tests written together.)

- [ ] **Step 3: (implementation in Step 1)**

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml detect::`
Expected: PASS (4 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/detect.rs src-tauri/src/lib.rs
git commit -m "feat: add word/sentence mode detection"
```

---

### Task 5: SQLite cache (`cache.rs`)

**Files:**
- Create: `src-tauri/src/cache.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod cache;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/cache.rs`:

```rust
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
        // created_at is provided by the caller-free SQLite strftime to avoid
        // pulling a clock dependency into this module.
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
```

Add `mod cache;` to `src-tauri/src/lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml cache::`
Expected: compiles and runs (implementation + tests written together).

- [ ] **Step 3: (implementation in Step 1)**

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml cache::`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/cache.rs src-tauri/src/lib.rs
git commit -m "feat: add SQLite translation cache with stable cache key"
```

---

### Task 6: Claude provider — request build + response parse + mock (`claude.rs`)

**Files:**
- Create: `src-tauri/src/claude.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod claude;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/claude.rs`:

```rust
use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::TranslateError;
use crate::models::{Mode, TranslationResult};

pub const ANTHROPIC_URL: &str = "https://api.anthropic.com/v1/messages";
pub const ANTHROPIC_VERSION: &str = "2023-06-01";

#[async_trait]
pub trait TranslationProvider: Send + Sync {
    async fn translate(&self, text: &str, mode: Mode) -> Result<TranslationResult, TranslateError>;
}

fn system_prompt(mode: Mode) -> &'static str {
    match mode {
        Mode::Word => "You are an English→Vietnamese dictionary. The user selected a short English \
word or phrase. Return its most natural Vietnamese translation, all distinct senses (each with a \
part of speech like \"n.\"/\"v.\"/\"adj.\" and a short Vietnamese note), and 2-4 example sentences, \
each in a DIFFERENT context (e.g. formal, everyday, technical). Always answer in the required JSON \
schema. Vietnamese output must use correct diacritics.",
        Mode::Sentence => "You are an English→Vietnamese translator. The user selected an English \
sentence or passage. Return a natural, fluent Vietnamese translation as `primary`. In `senses`, \
list a few difficult words or phrases from the text (pos may be empty), each with its Vietnamese \
meaning in `vi` and the original English term in `note`. In `examples`, you may give 0-2 example \
sentences. Always answer in the required JSON schema, with correct Vietnamese diacritics.",
    }
}

fn output_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "mode": { "type": "string", "enum": ["word", "sentence"] },
            "primary": { "type": "string" },
            "senses": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "pos": { "type": "string" },
                        "vi": { "type": "string" },
                        "note": { "type": "string" }
                    },
                    "required": ["pos", "vi", "note"]
                }
            },
            "examples": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "en": { "type": "string" },
                        "vi": { "type": "string" },
                        "context": { "type": "string" }
                    },
                    "required": ["en", "vi", "context"]
                }
            }
        },
        "required": ["mode", "primary", "senses", "examples"]
    })
}

/// Build the JSON request body for the Messages API with structured output.
pub fn build_request_body(text: &str, mode: Mode, model: &str) -> Value {
    json!({
        "model": model,
        "max_tokens": 1024,
        "system": system_prompt(mode),
        "output_config": { "format": { "type": "json_schema", "schema": output_schema() } },
        "messages": [{ "role": "user", "content": text }]
    })
}

/// Parse a full Messages API response body into a TranslationResult.
pub fn parse_response(body: &Value) -> Result<TranslationResult, TranslateError> {
    match body.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => return Err(TranslateError::Refusal),
        Some("max_tokens") => {
            return Err(TranslateError::Parse("response truncated (max_tokens)".into()))
        }
        _ => {}
    }
    let text = body
        .get("content")
        .and_then(Value::as_array)
        .and_then(|blocks| blocks.iter().find(|b| b.get("type").and_then(Value::as_str) == Some("text")))
        .and_then(|b| b.get("text"))
        .and_then(Value::as_str)
        .ok_or_else(|| TranslateError::Parse("no text block in response".into()))?;
    serde_json::from_str::<TranslationResult>(text)
        .map_err(|e| TranslateError::Parse(format!("invalid JSON in text block: {e}")))
}

pub struct ClaudeClient {
    api_key: String,
    model: String,
    http: reqwest::Client,
}

impl ClaudeClient {
    pub fn new(api_key: String, model: String) -> Self {
        ClaudeClient { api_key, model, http: reqwest::Client::new() }
    }
}

#[async_trait]
impl TranslationProvider for ClaudeClient {
    async fn translate(&self, text: &str, mode: Mode) -> Result<TranslationResult, TranslateError> {
        let body = build_request_body(text, mode, &self.model);
        let resp = self
            .http
            .post(ANTHROPIC_URL)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| TranslateError::Network(e.to_string()))?;
        let status = resp.status();
        let json: Value = resp
            .json()
            .await
            .map_err(|e| TranslateError::Network(e.to_string()))?;
        if !status.is_success() {
            let message = json
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            return Err(TranslateError::Api { status: status.as_u16(), message });
        }
        parse_response(&json)
    }
}

#[cfg(test)]
pub struct MockProvider {
    pub result: TranslationResult,
}

#[cfg(test)]
#[async_trait]
impl TranslationProvider for MockProvider {
    async fn translate(&self, _text: &str, _mode: Mode) -> Result<TranslationResult, TranslateError> {
        Ok(self.result.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_body_has_model_schema_and_user_text() {
        let body = build_request_body("address", Mode::Word, "claude-haiku-4-5");
        assert_eq!(body["model"], "claude-haiku-4-5");
        assert_eq!(body["messages"][0]["content"], "address");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
    }

    #[test]
    fn parse_response_extracts_translation_from_text_block() {
        let inner = r#"{"mode":"word","primary":"địa chỉ","senses":[{"pos":"n.","vi":"địa chỉ","note":"nơi cư trú"}],"examples":[{"en":"x","vi":"y","context":"z"}]}"#;
        let body = json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": inner }]
        });
        let result = parse_response(&body).unwrap();
        assert_eq!(result.primary, "địa chỉ");
        assert_eq!(result.senses.len(), 1);
    }

    #[test]
    fn parse_response_maps_refusal() {
        let body = json!({ "stop_reason": "refusal", "content": [] });
        assert_eq!(parse_response(&body), Err(TranslateError::Refusal));
    }

    #[test]
    fn parse_response_errors_on_non_json_text() {
        let body = json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "not json" }]
        });
        assert!(matches!(parse_response(&body), Err(TranslateError::Parse(_))));
    }
}
```

Add `mod claude;` to `src-tauri/src/lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml claude::`
Expected: compiles and runs (implementation + tests written together).

- [ ] **Step 3: (implementation in Step 1)**

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml claude::`
Expected: PASS (4 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/claude.rs src-tauri/src/lib.rs
git commit -m "feat: add Claude provider (request build, response parse, mock)"
```

---

### Task 7: Translator orchestration (`translator.rs`)

**Files:**
- Create: `src-tauri/src/translator.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod translator;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/translator.rs`:

```rust
use crate::cache::{cache_key, Cache};
use crate::claude::TranslationProvider;
use crate::detect::detect_mode;
use crate::error::TranslateError;
use crate::models::TranslationResult;

pub struct Translator<P: TranslationProvider> {
    cache: Cache,
    provider: P,
    model: String,
}

impl<P: TranslationProvider> Translator<P> {
    pub fn new(cache: Cache, provider: P, model: String) -> Self {
        Translator { cache, provider, model }
    }

    /// Translate a raw selection: detect mode, check cache, fall back to provider,
    /// then persist. Returns EmptySelection if the trimmed text is empty.
    pub async fn translate(&self, raw: &str) -> Result<TranslationResult, TranslateError> {
        let text = raw.trim();
        if text.is_empty() {
            return Err(TranslateError::EmptySelection);
        }
        let mode = detect_mode(text);
        let key = cache_key(text, &mode, &self.model);

        if let Ok(Some(hit)) = self.cache.get(&key) {
            return Ok(hit);
        }
        let result = self.provider.translate(text, mode.clone()).await?;
        // Best-effort cache write; a cache failure must not fail the translation.
        let _ = self.cache.put(&key, text, &mode, &result);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::MockProvider;
    use crate::models::{Example, Mode, Sense};

    fn sample() -> TranslationResult {
        TranslationResult {
            mode: Mode::Word,
            primary: "địa chỉ".into(),
            senses: vec![Sense { pos: "n.".into(), vi: "địa chỉ".into(), note: "".into() }],
            examples: vec![Example { en: "x".into(), vi: "y".into(), context: "z".into() }],
        }
    }

    #[tokio::test]
    async fn empty_selection_is_rejected() {
        let t = Translator::new(
            Cache::in_memory().unwrap(),
            MockProvider { result: sample() },
            "claude-haiku-4-5".into(),
        );
        assert_eq!(t.translate("   ").await, Err(TranslateError::EmptySelection));
    }

    #[tokio::test]
    async fn miss_calls_provider_then_caches() {
        let t = Translator::new(
            Cache::in_memory().unwrap(),
            MockProvider { result: sample() },
            "claude-haiku-4-5".into(),
        );
        let first = t.translate("address").await.unwrap();
        assert_eq!(first, sample());
        // Second call must hit the cache and return the same value.
        let second = t.translate("address").await.unwrap();
        assert_eq!(second, sample());
    }
}
```

The `#[tokio::test]` macro requires the `macros` and `rt` features. Update `src-tauri/Cargo.toml` `tokio` line to:

```toml
tokio = { version = "1", features = ["time", "macros", "rt", "rt-multi-thread"] }
```

Add `mod translator;` to `src-tauri/src/lib.rs`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml translator::`
Expected: compiles and runs.

- [ ] **Step 3: (implementation in Step 1)**

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml translator::`
Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/translator.rs src-tauri/src/lib.rs src-tauri/Cargo.toml
git commit -m "feat: add Translator orchestration (cache-miss → provider → cache)"
```

---

### Task 8: Config + Keychain (`config.rs`)

**Files:**
- Create: `src-tauri/src/config.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod config;`)

- [ ] **Step 1: Write the failing test**

Create `src-tauri/src/config.rs`:

```rust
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
```

Add `mod config;` to `src-tauri/src/lib.rs`.

> Note: the keychain functions (`get_api_key`/`set_api_key`) touch the real OS keychain, so they are **not** unit-tested here — they are exercised in the Task 13 manual smoke test. Only the pure `Config` serde logic is tested.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config::`
Expected: compiles and runs.

- [ ] **Step 3: (implementation in Step 1)**

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config::`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/config.rs src-tauri/src/lib.rs
git commit -m "feat: add Config (JSON) and Keychain API-key access"
```

---

### Task 9: Selection capture (`selection.rs`)

**Files:**
- Create: `src-tauri/src/selection.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod selection;`)

> This module drives the OS (simulated ⌘C + clipboard) and cannot be meaningfully unit-tested; it is verified in the Task 13 smoke test. Implement it directly with complete code.

- [ ] **Step 1: Write the implementation**

Create `src-tauri/src/selection.rs`:

```rust
use std::time::Duration;

use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

/// Capture the currently-selected text in the frontmost app by:
/// 1. saving the current clipboard, 2. sending ⌘C, 3. reading the new clipboard,
/// 4. restoring the original clipboard. Returns the captured selection (may be empty).
///
/// Requires macOS Accessibility permission (to synthesize the keystroke).
pub fn capture_selection() -> Result<String, String> {
    let mut clipboard = Clipboard::new().map_err(|e| e.to_string())?;
    let saved = clipboard.get_text().ok();

    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    enigo.key(Key::Meta, Direction::Press).map_err(|e| e.to_string())?;
    enigo.key(Key::Unicode('c'), Direction::Click).map_err(|e| e.to_string())?;
    enigo.key(Key::Meta, Direction::Release).map_err(|e| e.to_string())?;

    // Give the frontmost app time to write the selection to the clipboard.
    std::thread::sleep(Duration::from_millis(120));

    let captured = clipboard.get_text().unwrap_or_default();

    // Restore the user's original clipboard contents.
    if let Some(prev) = saved {
        let _ = clipboard.set_text(prev);
    }

    Ok(captured)
}
```

Add `mod selection;` to `src-tauri/src/lib.rs`.

- [ ] **Step 2: Verify it compiles**

Run: `cargo build --manifest-path src-tauri/Cargo.toml`
Expected: PASS (no errors). Behavior is verified later in Task 13.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/selection.rs src-tauri/src/lib.rs
git commit -m "feat: add selection capture via simulated Cmd+C + clipboard restore"
```

---

### Task 10: App state, Tauri commands, hotkey, tray, windows (`lib.rs` + `tauri.conf.json`)

**Files:**
- Modify: `src-tauri/src/lib.rs` (wire everything together)
- Modify: `src-tauri/tauri.conf.json` (popup + settings windows, tray, macOS activation policy)
- Modify: `src-tauri/capabilities/default.json` (permissions)

> Glue layer — verified in Task 13.

- [ ] **Step 1: Configure windows and tray in `tauri.conf.json`**

Replace the `app` section of `src-tauri/tauri.conf.json` with (keep `productName`, `version`, `identifier`, `build`, `bundle` keys that the scaffolder generated; only the `app` block changes):

```json
{
  "app": {
    "windows": [
      {
        "label": "popup",
        "url": "popup.html",
        "title": "Translation",
        "width": 360,
        "height": 420,
        "resizable": false,
        "decorations": false,
        "transparent": true,
        "alwaysOnTop": true,
        "visible": false,
        "skipTaskbar": true,
        "focus": false
      },
      {
        "label": "settings",
        "url": "settings.html",
        "title": "Word Translator — Settings",
        "width": 420,
        "height": 360,
        "resizable": false,
        "visible": false
      }
    ],
    "macOSPrivateApi": true,
    "trayIcon": {
      "iconPath": "icons/icon.png",
      "iconAsTemplate": true
    },
    "security": { "csp": null }
  }
}
```

Add to the top level of `tauri.conf.json` so the app does not appear in the Dock:

```json
"plugins": {},
```

(The macOS `ActivationPolicy::Accessory` is set in Rust in Step 3.)

- [ ] **Step 2: Grant permissions in `capabilities/default.json`**

Ensure `src-tauri/capabilities/default.json` `permissions` array includes:

```json
[
  "core:default",
  "core:window:allow-show",
  "core:window:allow-hide",
  "core:window:allow-set-position",
  "core:window:allow-set-focus",
  "core:event:default",
  "global-shortcut:allow-register",
  "global-shortcut:allow-unregister"
]
```

Also set the capability `windows` field to `["popup", "settings", "main"]` (or `["*"]`) so it applies to all our windows.

- [ ] **Step 3: Wire `lib.rs`**

Replace the body of `src-tauri/src/lib.rs`'s `run()` (keep the `mod ...;` lines added in earlier tasks at the top) with:

```rust
mod cache;
mod claude;
mod config;
mod detect;
mod error;
mod models;
mod selection;
mod translator;

use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager, PhysicalPosition};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tokio::sync::Mutex;

use cache::Cache;
use claude::ClaudeClient;
use config::Config;
use error::TranslateError;
use models::TranslationResult;
use translator::Translator;

struct AppState {
    config: Mutex<Config>,
    config_path: std::path::PathBuf,
    cache_path: std::path::PathBuf,
}

#[derive(Serialize, Clone)]
struct ConfigDto {
    hotkey: String,
    model: String,
    theme: String,
    has_api_key: bool,
}

#[tauri::command]
async fn get_config(state: tauri::State<'_, AppState>) -> Result<ConfigDto, String> {
    let cfg = state.config.lock().await.clone();
    let theme = match cfg.theme {
        config::Theme::Light => "light",
        config::Theme::Dark => "dark",
        config::Theme::System => "system",
    };
    Ok(ConfigDto {
        hotkey: cfg.hotkey,
        model: cfg.model,
        theme: theme.into(),
        has_api_key: config::get_api_key().ok().flatten().is_some(),
    })
}

#[tauri::command]
async fn save_settings(
    state: tauri::State<'_, AppState>,
    model: String,
    theme: String,
    api_key: Option<String>,
) -> Result<(), String> {
    let mut cfg = state.config.lock().await;
    cfg.model = model;
    cfg.theme = match theme.as_str() {
        "light" => config::Theme::Light,
        "system" => config::Theme::System,
        _ => config::Theme::Dark,
    };
    cfg.save(&state.config_path).map_err(|e| e.to_string())?;
    if let Some(key) = api_key {
        if !key.trim().is_empty() {
            config::set_api_key(key.trim())?;
        }
    }
    Ok(())
}

/// Run on the hotkey: capture selection, translate, position + show popup, emit result.
async fn handle_hotkey(app: tauri::AppHandle) {
    let popup = match app.get_webview_window("popup") {
        Some(w) => w,
        None => return,
    };

    // Position the popup near the cursor.
    if let mouse_position::mouse_position::Mouse::Position { x, y } =
        mouse_position::mouse_position::Mouse::get_mouse_position()
    {
        let _ = popup.set_position(PhysicalPosition::new(x + 12, y + 12));
    }
    let _ = popup.show();
    let _ = app.emit_to("popup", "translation-loading", ());

    let state = app.state::<AppState>();
    let cfg = state.config.lock().await.clone();

    let api_key = match config::get_api_key() {
        Ok(Some(k)) => k,
        _ => {
            let _ = app.emit_to("popup", "translation-error", TranslateError::NoApiKey);
            return;
        }
    };

    // Capture must run off the async reactor (it sleeps + touches the clipboard).
    let selection = tokio::task::spawn_blocking(selection::capture_selection)
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    let selection = match selection {
        Ok(s) => s,
        Err(e) => {
            let _ = app.emit_to("popup", "translation-error", TranslateError::Network(e));
            return;
        }
    };

    let cache = match Cache::open(&state.cache_path) {
        Ok(c) => c,
        Err(e) => {
            let _ = app.emit_to("popup", "translation-error", TranslateError::Network(e.to_string()));
            return;
        }
    };
    let provider = ClaudeClient::new(api_key, cfg.model.clone());
    let translator = Translator::new(cache, provider, cfg.model.clone());

    match translator.translate(&selection).await {
        Ok(result) => {
            let _ = app.emit_to::<TranslationResult>("popup", "translation-result", result);
        }
        Err(e) => {
            let _ = app.emit_to("popup", "translation-error", e);
        }
    }
}

fn parse_shortcut(hotkey: &str) -> Shortcut {
    // Minimal parser for "Alt+D"-style strings; falls back to Alt+D.
    let mut mods = Modifiers::empty();
    let mut code = Code::KeyD;
    for part in hotkey.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "alt" | "option" => mods |= Modifiers::ALT,
            "cmd" | "command" | "super" | "meta" => mods |= Modifiers::META,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            other if other.len() == 1 => {
                if let Some(c) = char_to_code(other.chars().next().unwrap()) {
                    code = c;
                }
            }
            _ => {}
        }
    }
    Shortcut::new(Some(mods), code)
}

fn char_to_code(c: char) -> Option<Code> {
    Some(match c.to_ascii_uppercase() {
        'A' => Code::KeyA, 'B' => Code::KeyB, 'C' => Code::KeyC, 'D' => Code::KeyD,
        'E' => Code::KeyE, 'F' => Code::KeyF, 'G' => Code::KeyG, 'H' => Code::KeyH,
        'I' => Code::KeyI, 'J' => Code::KeyJ, 'K' => Code::KeyK, 'L' => Code::KeyL,
        'M' => Code::KeyM, 'N' => Code::KeyN, 'O' => Code::KeyO, 'P' => Code::KeyP,
        'Q' => Code::KeyQ, 'R' => Code::KeyR, 'S' => Code::KeyS, 'T' => Code::KeyT,
        'U' => Code::KeyU, 'V' => Code::KeyV, 'W' => Code::KeyW, 'X' => Code::KeyX,
        'Y' => Code::KeyY, 'Z' => Code::KeyZ,
        _ => return None,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let app_dir = app.path().app_data_dir().expect("app data dir");
            let config_path = app_dir.join("config.json");
            let cache_path = app_dir.join("cache.sqlite");
            let cfg = Config::load(&config_path);

            // Register the global shortcut.
            let shortcut = parse_shortcut(&cfg.hotkey);
            let handle = app.handle().clone();
            app.global_shortcut().on_shortcut(shortcut, move |_app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    let h = handle.clone();
                    tauri::async_runtime::spawn(handle_hotkey(h));
                }
            })?;

            // Tray with Settings / Quit.
            let settings_item = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&settings_item, &quit_item])?;
            TrayIconBuilder::new()
                .menu(&menu)
                .icon(app.default_window_icon().unwrap().clone())
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "settings" => {
                        if let Some(w) = app.get_webview_window("settings") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            app.manage(AppState {
                config: Mutex::new(cfg),
                config_path,
                cache_path,
            });

            // Hide the popup whenever it loses focus.
            if let Some(popup) = app.get_webview_window("popup") {
                let p = popup.clone();
                popup.on_window_event(move |event| {
                    if let tauri::WindowEvent::Focused(false) = event {
                        let _ = p.hide();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_config, save_settings])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

- [ ] **Step 2: Verify it compiles**

Run: `cargo build --manifest-path src-tauri/Cargo.toml`
Expected: PASS. If `mouse_position` API names differ, adjust the `Mouse::get_mouse_position()` / `Mouse::Position { x, y }` calls to match the crate's docs (the crate exposes a `Mouse` enum with `Position { x, y }` and `Error` variants).

- [ ] **Step 3: Commit**

```bash
git add src-tauri/src/lib.rs src-tauri/tauri.conf.json src-tauri/capabilities/default.json
git commit -m "feat: wire hotkey, tray, popup/settings windows, and translate commands"
```

---

### Task 11: Popup frontend (`popup.html`, `popup.ts`, `styles.css`)

**Files:**
- Create: `src/popup.html`, `src/popup.ts`, `src/styles.css`
- Modify: `vite.config.ts` (multi-page input)

- [ ] **Step 1: Add shared dark-mode styles**

Create `src/styles.css`:

```css
:root {
  --bg: #26263a;
  --bg-section: #2c2c44;
  --border: #383850;
  --fg: #eeeeee;
  --muted: #8a8aa0;
  --accent: #8ab4f8;
  --pos: #c3a6ff;
  --vi: #7fd88f;
  font-family: -apple-system, BlinkMacSystemFont, sans-serif;
}
* { box-sizing: border-box; }
body { margin: 0; color: var(--fg); background: transparent; }

#card {
  background: var(--bg);
  border-radius: 10px;
  box-shadow: 0 8px 30px rgba(0, 0, 0, 0.45);
  overflow: hidden;
  max-height: 100vh;
  display: flex;
  flex-direction: column;
}
.head { padding: 12px 14px; border-bottom: 1px solid var(--border); }
.head .primary { font-size: 18px; font-weight: 700; }
.head .sub { font-size: 14px; color: var(--accent); margin-top: 2px; }
.section { padding: 10px 14px; }
.section + .section { border-top: 1px solid var(--border); }
.label { font-size: 11px; text-transform: uppercase; color: var(--muted); letter-spacing: 0.5px; margin-bottom: 6px; }
.scroll { overflow-y: auto; }
.sense { font-size: 13px; margin-bottom: 5px; }
.sense .pos { color: var(--pos); font-weight: 700; margin-right: 4px; }
.example { font-size: 12px; color: #cccccc; margin-bottom: 8px; }
.example .vi { color: var(--vi); display: block; }
.example .ctx { color: var(--muted); font-size: 10px; text-transform: uppercase; }
.state { padding: 24px 14px; text-align: center; color: var(--muted); font-size: 13px; }
.error { color: #ff8a8a; }
```

- [ ] **Step 2: Create the popup document**

Create `src/popup.html`:

```html
<!DOCTYPE html>
<html lang="vi">
  <head>
    <meta charset="UTF-8" />
    <link rel="stylesheet" href="/styles.css" />
    <title>Translation</title>
  </head>
  <body>
    <div id="card">
      <div id="content" class="state">Đang dịch…</div>
    </div>
    <script type="module" src="/popup.ts"></script>
  </body>
</html>
```

- [ ] **Step 3: Render results from events**

Create `src/popup.ts`:

```ts
import { listen } from "@tauri-apps/api/event";

type Sense = { pos: string; vi: string; note: string };
type Example = { en: string; vi: string; context: string };
type TranslationResult = {
  mode: "word" | "sentence";
  primary: string;
  senses: Sense[];
  examples: Example[];
};
type TranslateError = { kind: string; message?: string };

const content = document.getElementById("content") as HTMLDivElement;

function esc(s: string): string {
  const d = document.createElement("div");
  d.textContent = s;
  return d.innerHTML;
}

function renderLoading() {
  content.className = "state";
  content.textContent = "Đang dịch…";
}

function renderError(err: TranslateError) {
  content.className = "state error";
  const map: Record<string, string> = {
    NoApiKey: "Chưa có API key — mở Settings ở menu bar để nhập.",
    EmptySelection: "Chưa chọn text nào.",
    Refusal: "Yêu cầu bị từ chối.",
  };
  content.textContent = map[err.kind] ?? `Lỗi: ${err.message ?? err.kind}`;
}

function renderResult(r: TranslationResult) {
  content.className = "";
  const senses = r.senses
    .map(
      (s) =>
        `<div class="sense"><span class="pos">${esc(s.pos)}</span>${esc(s.vi)}${
          s.note ? ` — <span style="color:var(--muted)">${esc(s.note)}</span>` : ""
        }</div>`,
    )
    .join("");
  const examples = r.examples
    .map(
      (e) =>
        `<div class="example">${
          e.context ? `<span class="ctx">${esc(e.context)}</span> ` : ""
        }${esc(e.en)}<span class="vi">${esc(e.vi)}</span></div>`,
    )
    .join("");

  content.innerHTML = `
    <div class="head">
      <div class="primary">${esc(r.primary)}</div>
    </div>
    ${senses ? `<div class="section"><div class="label">Các nghĩa</div>${senses}</div>` : ""}
    ${examples ? `<div class="section scroll"><div class="label">Ví dụ</div>${examples}</div>` : ""}
  `;
}

await listen("translation-loading", renderLoading);
await listen<TranslationResult>("translation-result", (e) => renderResult(e.payload));
await listen<TranslateError>("translation-error", (e) => renderError(e.payload));

// Esc closes the popup.
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    import("@tauri-apps/api/webviewWindow").then(({ getCurrentWebviewWindow }) =>
      getCurrentWebviewWindow().hide(),
    );
  }
});
```

- [ ] **Step 4: Register both HTML entry points with Vite**

Edit `vite.config.ts` to add multi-page input (merge into the existing `defineConfig`):

```ts
import { resolve } from "path";

export default defineConfig({
  // ...existing Tauri config the scaffolder added...
  build: {
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        popup: resolve(__dirname, "popup.html"),
        settings: resolve(__dirname, "settings.html"),
      },
    },
  },
});
```

If `vite.config.ts` already defines `build`, merge the `rollupOptions.input` keys rather than overwriting.

- [ ] **Step 5: Verify the frontend builds**

Run: `npm run build`
Expected: PASS — Vite emits `popup.html` and `settings.html` (settings.html created in Task 12; if it errors here that `settings.html` is missing, temporarily create an empty `src/settings.html` with a `<!DOCTYPE html><html></html>` stub, then complete it in Task 12).

- [ ] **Step 6: Commit**

```bash
git add src/popup.html src/popup.ts src/styles.css vite.config.ts
git commit -m "feat: add popup frontend (Layout A) rendering translation events"
```

---

### Task 12: Settings frontend (`settings.html`, `settings.ts`)

**Files:**
- Create: `src/settings.html`, `src/settings.ts`

- [ ] **Step 1: Create the settings document**

Create `src/settings.html`:

```html
<!DOCTYPE html>
<html lang="vi">
  <head>
    <meta charset="UTF-8" />
    <link rel="stylesheet" href="/styles.css" />
    <title>Settings</title>
    <style>
      body { background: var(--bg); padding: 16px; }
      label { display: block; font-size: 12px; color: var(--muted); margin: 12px 0 4px; }
      input, select { width: 100%; padding: 6px 8px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-section); color: var(--fg); }
      button { margin-top: 16px; padding: 8px 14px; border: 0; border-radius: 6px; background: var(--accent); color: #1a1a2a; font-weight: 600; cursor: pointer; }
      .status { font-size: 12px; color: var(--vi); margin-top: 10px; min-height: 16px; }
    </style>
  </head>
  <body>
    <label>Anthropic API key</label>
    <input id="apiKey" type="password" placeholder="sk-ant-… (để trống nếu không đổi)" />
    <label>Model</label>
    <select id="model">
      <option value="claude-haiku-4-5">Haiku 4.5 (nhanh, rẻ)</option>
      <option value="claude-sonnet-4-6">Sonnet 4.6 (cân bằng)</option>
      <option value="claude-opus-4-8">Opus 4.8 (chất lượng cao)</option>
    </select>
    <label>Theme</label>
    <select id="theme">
      <option value="dark">Dark</option>
      <option value="light">Light</option>
      <option value="system">System</option>
    </select>
    <button id="save">Lưu</button>
    <div id="status" class="status"></div>
    <script type="module" src="/settings.ts"></script>
  </body>
</html>
```

- [ ] **Step 2: Wire the form to the Rust commands**

Create `src/settings.ts`:

```ts
import { invoke } from "@tauri-apps/api/core";

type ConfigDto = { hotkey: string; model: string; theme: string; has_api_key: boolean };

const apiKey = document.getElementById("apiKey") as HTMLInputElement;
const model = document.getElementById("model") as HTMLSelectElement;
const theme = document.getElementById("theme") as HTMLSelectElement;
const status = document.getElementById("status") as HTMLDivElement;
const save = document.getElementById("save") as HTMLButtonElement;

const cfg = await invoke<ConfigDto>("get_config");
model.value = cfg.model;
theme.value = cfg.theme;
apiKey.placeholder = cfg.has_api_key ? "•••••• (đã lưu — để trống nếu giữ nguyên)" : "sk-ant-…";

save.addEventListener("click", async () => {
  status.textContent = "Đang lưu…";
  try {
    await invoke("save_settings", {
      model: model.value,
      theme: theme.value,
      apiKey: apiKey.value.trim() === "" ? null : apiKey.value.trim(),
    });
    apiKey.value = "";
    status.textContent = "Đã lưu. Khởi động lại app nếu bạn đổi hotkey.";
  } catch (e) {
    status.textContent = `Lỗi: ${String(e)}`;
  }
});
```

- [ ] **Step 3: Verify the full build**

Run: `npm run build`
Expected: PASS — all three HTML entries emit cleanly.

- [ ] **Step 4: Commit**

```bash
git add src/settings.html src/settings.ts
git commit -m "feat: add settings window (API key, model, theme)"
```

---

### Task 13: End-to-end manual smoke test

**Files:** none (verification only).

> This task verifies the OS-dependent glue that unit tests can't cover. Record the result of each check.

- [ ] **Step 1: Build and launch**

Run: `npm run tauri dev`
Expected: no window appears in the Dock; a tray icon appears in the macOS menu bar.

- [ ] **Step 2: Configure the API key**

Click the tray icon → Settings. Enter a real Anthropic API key, leave model = Haiku 4.5, click Lưu. Expected: status shows "Đã lưu". Confirm the key was stored in Keychain (Keychain Access → search `com.hoalam.wordtranslator`).

- [ ] **Step 3: Grant Accessibility permission**

The first time the hotkey fires, macOS prompts for Accessibility permission (needed to synthesize ⌘C). Grant it in System Settings → Privacy & Security → Accessibility, then restart the app.

- [ ] **Step 4: Word lookup**

In any app (e.g. Notes or a browser), select the single word `address`. Press `⌥+D`. Expected: a borderless dark popup appears near the cursor, shows "Đang dịch…", then renders the Vietnamese primary translation, multiple senses, and example sentences. The clipboard still contains whatever it held before (verify with ⌘V elsewhere).

- [ ] **Step 5: Sentence translation**

Select a full sentence (e.g. `We must address this issue before the deadline.`). Press `⌥+D`. Expected: popup shows a fluent Vietnamese translation as the headline; senses list a few hard terms.

- [ ] **Step 6: Cache hit**

Repeat Step 4 with the same word. Expected: popup renders near-instantly (served from SQLite cache; no network latency).

- [ ] **Step 7: Error states**

(a) Quit, remove the key from Keychain, relaunch, press the hotkey → expect the "Chưa có API key" message. (b) Re-add the key, disable Wi-Fi, press the hotkey → expect a network error message, app does not crash. (c) Press the hotkey with nothing selected → expect "Chưa chọn text nào". (d) Press `Esc` with the popup open → it hides.

- [ ] **Step 8: Record results & commit notes**

If all checks pass, the app is functionally complete. Document any deviations found (e.g. `mouse_position` API tweaks, permission quirks) in `docs/superpowers/specs/2026-06-16-word-translator-design.md` under a new "Implementation notes" section, then commit:

```bash
git add docs/superpowers/specs/2026-06-16-word-translator-design.md
git commit -m "docs: record implementation notes from smoke test"
```

---

### Task 14 (future / optional): Streaming responses

**Files:** `src-tauri/src/claude.rs`, `src/popup.ts`

Deferred from v1. When desired: switch `build_request_body` to `"stream": true`, parse the SSE `content_block_delta` events server-side, and emit incremental `translation-partial` events to the popup. Because structured-output JSON is only valid when complete, the simplest streaming UX is to stream the model's text into a buffer and parse once on `message_stop` — i.e. the user-visible win is a faster perceived start, not incremental field rendering. Evaluate whether the added complexity is worth it after measuring real Haiku latency in Task 13.

---

## Self-Review

**Spec coverage:**
- Trigger = global hotkey → Tasks 10 (registration), 9 (capture). ✓
- Engine = Claude API → Task 6 (`ClaudeClient`, raw HTTP). ✓
- Content = primary + senses + examples → Task 2 (types), 6 (schema + prompts), 11 (render). ✓
- Layout A, dark mode → Task 11. ✓
- Tauri stack → Task 1. ✓
- Word vs sentence auto-detect → Task 4 + mode-specific prompts in Task 6. ✓
- Menu-bar app, popup at cursor, Esc/blur to close → Task 10. ✓
- Cache (SQLite) → Task 5, used in Task 7/10. ✓
- API key in Keychain; config JSON; settings window → Tasks 8, 12. ✓
- Error handling (no key / network / empty / refusal / accessibility) → Task 3 (types), 10 (emit), 11 (render), 13 (verify). ✓
- Testing: Rust unit tests (detect, cache, claude parse, translator, config) + mock provider + manual smoke checklist → Tasks 2–8, 13. ✓
- Streaming → explicitly deferred (Task 14) with rationale; matches the documented deviation. ✓

**Placeholder scan:** No TBD/TODO; every code step contains complete code. ✓

**Type consistency:** `TranslationResult`/`Mode`/`Sense`/`Example` defined once (Task 2) and referenced unchanged in Tasks 5–11. `TranslateError` variants (Task 3) match the names emitted in Task 10 and handled in `popup.ts` (Task 11). `cache_key`, `Cache::open`/`get`/`put`, `Translator::new`/`translate`, `TranslationProvider::translate`, `Config`/`get_api_key`/`set_api_key`, commands `get_config`/`save_settings` — all names are used consistently across tasks. ✓
