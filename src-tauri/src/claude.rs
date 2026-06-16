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

#[async_trait]
impl TranslationProvider for Box<dyn TranslationProvider> {
    async fn translate(&self, text: &str, mode: Mode) -> Result<TranslationResult, TranslateError> {
        (**self).translate(text, mode).await
    }
}

pub(crate) fn system_prompt(mode: Mode) -> &'static str {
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

pub(crate) fn output_schema() -> Value {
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
