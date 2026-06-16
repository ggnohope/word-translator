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
