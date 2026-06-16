use async_trait::async_trait;
use serde_json::{json, Value};

use crate::claude::{output_schema, system_prompt, TranslationProvider};
use crate::error::TranslateError;
use crate::models::{Mode, TranslationResult};

pub const OLLAMA_URL: &str = "http://localhost:11434/api/chat";

/// Build the JSON request body for Ollama's /api/chat with structured output.
pub fn build_ollama_request_body(text: &str, mode: Mode, model: &str) -> Value {
    json!({
        "model": model,
        "stream": false,
        "format": output_schema(),
        "messages": [
            { "role": "system", "content": system_prompt(mode) },
            { "role": "user", "content": text }
        ]
    })
}

/// Parse an Ollama /api/chat (non-stream) response into a TranslationResult.
/// Ollama returns `{ "message": { "role": "assistant", "content": "<json>" }, ... }`.
pub fn parse_ollama_response(body: &Value) -> Result<TranslationResult, TranslateError> {
    let content = body
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .ok_or_else(|| TranslateError::Parse("no message.content in Ollama response".into()))?;
    serde_json::from_str::<TranslationResult>(content)
        .map_err(|e| TranslateError::Parse(format!("invalid JSON from Ollama: {e}")))
}

pub struct OllamaProvider {
    model: String,
    http: reqwest::Client,
}

impl OllamaProvider {
    pub fn new(model: String) -> Self {
        OllamaProvider { model, http: reqwest::Client::new() }
    }
}

#[async_trait]
impl TranslationProvider for OllamaProvider {
    async fn translate(&self, text: &str, mode: Mode) -> Result<TranslationResult, TranslateError> {
        let body = build_ollama_request_body(text, mode, &self.model);
        let resp = self
            .http
            .post(OLLAMA_URL)
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                TranslateError::Network(format!(
                    "không kết nối được Ollama (đã chạy `ollama serve` chưa?): {e}"
                ))
            })?;
        let status = resp.status();
        let json: Value = resp
            .json()
            .await
            .map_err(|e| TranslateError::Network(e.to_string()))?;
        if !status.is_success() {
            let message = json
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            return Err(TranslateError::Api { status: status.as_u16(), message });
        }
        parse_ollama_response(&json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_body_has_model_format_and_messages() {
        let body = build_ollama_request_body("address", Mode::Word, "qwen2.5:7b");
        assert_eq!(body["model"], "qwen2.5:7b");
        assert_eq!(body["stream"], false);
        assert!(body["format"].is_object()); // the JSON schema
        assert_eq!(body["messages"][1]["content"], "address");
        assert_eq!(body["messages"][1]["role"], "user");
        assert_eq!(body["messages"][0]["role"], "system");
    }

    #[test]
    fn parse_ollama_response_extracts_translation() {
        let inner = r#"{"mode":"word","primary":"địa chỉ","senses":[{"pos":"n.","vi":"địa chỉ","note":"nơi cư trú"}],"examples":[{"en":"x","vi":"y","context":"z"}]}"#;
        let body = json!({ "message": { "role": "assistant", "content": inner }, "done": true });
        let result = parse_ollama_response(&body).unwrap();
        assert_eq!(result.primary, "địa chỉ");
        assert_eq!(result.senses.len(), 1);
    }

    #[test]
    fn parse_ollama_response_errors_on_bad_json() {
        let body = json!({ "message": { "role": "assistant", "content": "not json" } });
        assert!(matches!(parse_ollama_response(&body), Err(TranslateError::Parse(_))));
    }
}
