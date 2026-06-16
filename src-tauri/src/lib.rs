mod cache;
mod claude;
mod config;
mod detect;
mod error;
mod gemini;
mod models;
mod ollama;
mod selection;
mod translator;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager, PhysicalPosition};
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
    engine: String,
    ollama_model: String,
    gemini_model: String,
}

#[tauri::command]
async fn get_config(state: tauri::State<'_, AppState>) -> Result<ConfigDto, String> {
    let cfg = state.config.lock().await.clone();
    let theme = match cfg.theme {
        config::Theme::Light => "light",
        config::Theme::Dark => "dark",
        config::Theme::System => "system",
    };
    let engine = match cfg.engine {
        config::Engine::Claude => "claude",
        config::Engine::Ollama => "ollama",
        config::Engine::Gemini => "gemini",
    };
    let has_api_key = match cfg.engine {
        config::Engine::Claude => config::get_api_key().ok().flatten().is_some(),
        config::Engine::Gemini => config::get_gemini_api_key().ok().flatten().is_some(),
        config::Engine::Ollama => false,
    };
    Ok(ConfigDto {
        hotkey: cfg.hotkey,
        model: cfg.model,
        theme: theme.into(),
        has_api_key,
        engine: engine.into(),
        ollama_model: cfg.ollama_model,
        gemini_model: cfg.gemini_model,
    })
}

#[tauri::command]
async fn save_settings(
    state: tauri::State<'_, AppState>,
    model: String,
    theme: String,
    api_key: Option<String>,
    engine: String,
    ollama_model: String,
    gemini_model: String,
) -> Result<(), String> {
    let mut cfg = state.config.lock().await;
    cfg.model = model;
    cfg.theme = match theme.as_str() {
        "light" => config::Theme::Light,
        "system" => config::Theme::System,
        _ => config::Theme::Dark,
    };
    cfg.engine = match engine.as_str() {
        "claude" => config::Engine::Claude,
        "gemini" => config::Engine::Gemini,
        _ => config::Engine::Ollama,
    };
    cfg.ollama_model = ollama_model;
    cfg.gemini_model = gemini_model;
    cfg.save(&state.config_path).map_err(|e| e.to_string())?;
    if let Some(key) = api_key {
        let key = key.trim();
        if !key.is_empty() {
            match cfg.engine {
                config::Engine::Claude => config::set_api_key(key)?,
                config::Engine::Gemini => config::set_gemini_api_key(key)?,
                config::Engine::Ollama => {} // no key needed
            }
        }
    }
    Ok(())
}

async fn handle_hotkey(app: tauri::AppHandle) {
    let popup = match app.get_webview_window("popup") {
        Some(w) => w,
        None => return,
    };
    if let mouse_position::mouse_position::Mouse::Position { x, y } =
        mouse_position::mouse_position::Mouse::get_mouse_position()
    {
        let _ = popup.set_position(PhysicalPosition::new(x + 12, y + 12));
    }
    let _ = popup.show();
    let _ = app.emit_to("popup", "translation-loading", ());

    let state = app.state::<AppState>();
    let cfg = state.config.lock().await.clone();

    let (provider, active_model): (Box<dyn claude::TranslationProvider>, String) =
        match cfg.engine {
            config::Engine::Claude => {
                let api_key = match config::get_api_key() {
                    Ok(Some(k)) => k,
                    _ => {
                        let _ =
                            app.emit_to("popup", "translation-error", TranslateError::NoApiKey);
                        return;
                    }
                };
                (
                    Box::new(ClaudeClient::new(api_key, cfg.model.clone())),
                    cfg.model.clone(),
                )
            }
            config::Engine::Gemini => {
                let api_key = match config::get_gemini_api_key() {
                    Ok(Some(k)) => k,
                    _ => {
                        let _ =
                            app.emit_to("popup", "translation-error", TranslateError::NoApiKey);
                        return;
                    }
                };
                (
                    Box::new(gemini::GeminiProvider::new(api_key, cfg.gemini_model.clone())),
                    cfg.gemini_model.clone(),
                )
            }
            config::Engine::Ollama => (
                Box::new(ollama::OllamaProvider::new(cfg.ollama_model.clone())),
                cfg.ollama_model.clone(),
            ),
        };

    // enigo's macOS keystroke synthesis calls HIToolbox/TSM APIs (keycode lookup
    // for the current keyboard layout) that ASSERT they run on the main thread —
    // calling them from a background thread aborts the process with SIGTRAP via
    // `dispatch_assert_queue`. So run the whole clipboard + ⌘C capture on the main
    // thread. `capture_selection` sleeps ~120ms internally; that briefly blocks the
    // UI thread, which is acceptable for a one-shot lookup.
    let (tx, rx) = tokio::sync::oneshot::channel();
    if app
        .run_on_main_thread(move || {
            let _ = tx.send(selection::capture_selection());
        })
        .is_err()
    {
        let _ = app.emit_to(
            "popup",
            "translation-error",
            TranslateError::Network("could not dispatch to the main thread".into()),
        );
        return;
    }
    let selection = match rx.await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            let _ = app.emit_to("popup", "translation-error", TranslateError::Network(e));
            return;
        }
        Err(_) => {
            let _ = app.emit_to(
                "popup",
                "translation-error",
                TranslateError::Network("selection capture was cancelled".into()),
            );
            return;
        }
    };

    // `Cache` wraps a `rusqlite::Connection`, which is `Send` but not `Sync`.
    // `Translator::translate` holds `&self` across an `.await`, so its future is
    // not `Send` and cannot run on `tauri::async_runtime::spawn` (which requires
    // `Send`). We therefore own the whole pipeline on a single blocking thread and
    // drive it with a current-thread runtime, keeping the non-`Sync` value pinned
    // to that thread. We must not change the tested `translator`/`cache` modules.
    let cache_path = state.cache_path.clone();
    let outcome: Result<TranslationResult, TranslateError> =
        tokio::task::spawn_blocking(move || {
            let cache = Cache::open(&cache_path)
                .map_err(|e| TranslateError::Network(e.to_string()))?;
            let translator = Translator::new(cache, provider, active_model);
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| TranslateError::Network(e.to_string()))?;
            rt.block_on(translator.translate(&selection))
        })
        .await
        .unwrap_or_else(|e| Err(TranslateError::Network(e.to_string())));

    match outcome {
        Ok(result) => {
            let _ = app.emit_to("popup", "translation-result", result);
        }
        Err(e) => {
            let _ = app.emit_to("popup", "translation-error", e);
        }
    }
}

fn parse_shortcut(hotkey: &str) -> Shortcut {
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
        'A' => Code::KeyA,
        'B' => Code::KeyB,
        'C' => Code::KeyC,
        'D' => Code::KeyD,
        'E' => Code::KeyE,
        'F' => Code::KeyF,
        'G' => Code::KeyG,
        'H' => Code::KeyH,
        'I' => Code::KeyI,
        'J' => Code::KeyJ,
        'K' => Code::KeyK,
        'L' => Code::KeyL,
        'M' => Code::KeyM,
        'N' => Code::KeyN,
        'O' => Code::KeyO,
        'P' => Code::KeyP,
        'Q' => Code::KeyQ,
        'R' => Code::KeyR,
        'S' => Code::KeyS,
        'T' => Code::KeyT,
        'U' => Code::KeyU,
        'V' => Code::KeyV,
        'W' => Code::KeyW,
        'X' => Code::KeyX,
        'Y' => Code::KeyY,
        'Z' => Code::KeyZ,
        _ => return None,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let app_dir = app.path().app_data_dir().expect("app data dir");
            std::fs::create_dir_all(&app_dir).ok();
            let config_path = app_dir.join("config.json");
            let cache_path = app_dir.join("cache.sqlite");
            let cfg = Config::load(&config_path);

            let shortcut = parse_shortcut(&cfg.hotkey);
            let handle = app.handle().clone();
            app.global_shortcut()
                .on_shortcut(shortcut, move |_app, _sc, event| {
                    if event.state() == ShortcutState::Pressed {
                        let h = handle.clone();
                        tauri::async_runtime::spawn(handle_hotkey(h));
                    }
                })?;

            let settings_item =
                MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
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
