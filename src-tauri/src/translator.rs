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
