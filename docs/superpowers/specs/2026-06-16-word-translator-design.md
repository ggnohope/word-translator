# Word Translator — Design Spec

**Date:** 2026-06-16
**Status:** Approved (brainstorming complete)
**Platform:** macOS

## Goal

A desktop app running on macOS: when the user selects an English word or sentence in any
application and presses a global hotkey, a popup appears at the cursor position, translating it
into Vietnamese along with the different senses and examples across multiple contexts.

## Decisions

| Question | Choice |
|--------|----------|
| Trigger | Global hotkey (default `⌥+D`), works in every app |
| Translation engine | Claude API (LLM), with a local cache |
| Popup content | Primary translation + multiple senses/nuances + multi-context examples |
| Layout | Layout A — a scrollable vertical card, dark mode (with an option to follow the system theme) |
| Tech stack | Tauri (Rust backend + web UI) |
| Word vs sentence | Auto-detected from the selection length |

> Out of scope for v1 (YAGNI): IPA transcription, text-to-speech, cloud sync, cross-platform
> (Windows/Linux). May be added later.

## 1. Architecture

The Tauri app runs in the background as a **menu bar app** (hidden from the Dock), with 3 parts:

- **Rust backend (core)** — registers the global hotkey, captures the selection, calls the Claude
  API, and manages the cache (SQLite) and config.
- **Web frontend (popup)** — a borderless, always-on-top, transparent window; renders the result
  using Layout A; closes itself when clicked outside or when `Esc` is pressed.
- **Menu bar icon** — opens Settings (hotkey, API key, model, theme), toggles on/off, quits.

Each unit has a single clear responsibility and communicates through a predefined interface:
- `selection_capture` — reads the currently selected text, returns a `String`.
- `translator` — takes `(text, mode)`, returns a `TranslationResult` (via cache or Claude).
- `cache` — get/put by cache key.
- `claude_client` — calls the API, parses structured output (can be mocked in tests).
- popup frontend — receives a `TranslationResult` and renders it.

## 2. Data flow

```
Select text → press hotkey (⌥+D)
  → Rust: save the current clipboard → send Cmd+C → read the new clipboard → RESTORE the old clipboard
  → Detect mode: 1–3 words = "word mode"; longer = "sentence mode"
  → Check cache (SQLite). Hit → render immediately. Miss → call the Claude API
  → Claude returns structured JSON → save to cache → render the popup at the cursor position
```

**Technical note:** Reading the selection across apps on macOS uses the **simulated Cmd+C**
approach and then reads the clipboard (more reliable than the Accessibility API for text
selection). The user's original clipboard must be restored after reading. The app needs the
**Accessibility** permission to send keystrokes — there is onboarding to guide granting the
permission on first run.

## 3. Claude API integration

- **Default model:** `claude-haiku-4-5` (fast, cheap, suited to short text, target < 2s). Allow
  switching to Sonnet/Opus in Settings.
- **Structured output** via tool use / JSON schema, guaranteeing the correct structure:

```json
{
  "mode": "word | sentence",
  "primary": "primary translation (context-appropriate)",
  "senses": [
    { "pos": "n.", "vi": "địa chỉ", "note": "residence / email" }
  ],
  "examples": [
    { "en": "We must address this issue.", "vi": "Ta phải giải quyết vấn đề này.", "context": "work" }
  ]
}
```

- **Streaming** enabled so the popup reveals the result progressively, reducing the sense of waiting.
- **Two separate system prompts:** word-mode (prioritizes senses + examples) and sentence-mode
  (prioritizes a natural verbatim translation + highlights a few hard phrases with their meanings).

## 4. Local cache (SQLite)

Table:

```sql
translations(
  text_hash   TEXT PRIMARY KEY,   -- hash(source_text + mode + model)
  source_text TEXT,
  mode        TEXT,
  result_json TEXT,
  created_at  INTEGER,
  hit_count   INTEGER DEFAULT 0
)
```

- Cache hit → returned instantly, 0 tokens; increments `hit_count`.
- Cache miss → call the API, store the result.
- This is the foundation for future features: reviewing looked-up words, statistics on
  frequently-looked-up words.

## 5. Config & security

- **API key** stored in the **macOS Keychain** (not stored in plaintext).
- Other config (hotkey, model, theme `light|dark|system`) stored in a JSON file in the app data dir.
- A minimal **Settings window**: enter the API key, change the hotkey, choose the model, choose the theme.

## 6. Error handling

| Situation | Behavior |
|------------|---------|
| No API key yet | Popup prompts to open Settings |
| No network / API error | A concise error message + a "Retry" button, no crash |
| Empty clipboard (nothing selected) | A small popup "Chưa chọn text nào" ("No text selected") |
| Accessibility not granted yet | Onboarding guides opening System Settings |
| Rate limit / timeout | A clear message; the user's original clipboard is always kept intact |

## 7. Testing

- **Rust unit tests:** word/sentence detection logic, cache-key creation, JSON response parsing,
  clipboard restoration.
- **Mock Claude client:** test the cache hit/miss flow and error handling, without spending real tokens.
- **Frontend tests:** render the popup with sample responses (multiple senses, single sense, long
  sentence, error).
- **Manual smoke test:** a checklist trying the hotkey + popup on a browser, Notes, and a PDF reader.

## Future extensions (out of scope, noted)

- IPA transcription + pronunciation (TTS).
- History / vocabulary review based on the cache.
- Windows/Linux support (Tauri is cross-platform by nature).
- Reverse translation Vietnamese → English.
