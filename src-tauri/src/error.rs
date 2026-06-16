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
