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
