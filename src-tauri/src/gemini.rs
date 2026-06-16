use async_trait::async_trait;
use serde_json::{json, Value};

use crate::claude::{system_prompt, TranslationProvider};
use crate::error::TranslateError;
use crate::models::{Mode, TranslationResult};

fn endpoint(model: &str) -> String {
    format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent")
}

/// Gemini `responseSchema` (OpenAPI subset — no `additionalProperties`).
fn gemini_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "mode": { "type": "string", "enum": ["word", "sentence"] },
            "primary": { "type": "string" },
            "senses": {
                "type": "array",
                "items": {
                    "type": "object",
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

/// Build the JSON request body for Gemini's generateContent with structured output.
pub fn build_gemini_request_body(text: &str, mode: Mode) -> Value {
    json!({
        "systemInstruction": { "parts": [ { "text": system_prompt(mode) } ] },
        "contents": [ { "role": "user", "parts": [ { "text": text } ] } ],
        "generationConfig": {
            "responseMimeType": "application/json",
            "responseSchema": gemini_schema()
        }
    })
}

/// Parse a Gemini generateContent response into a TranslationResult.
pub fn parse_gemini_response(body: &Value) -> Result<TranslationResult, TranslateError> {
    // Prompt-level block (safety) → no candidates.
    if body
        .get("promptFeedback")
        .and_then(|f| f.get("blockReason"))
        .is_some()
    {
        return Err(TranslateError::Refusal);
    }
    let text = body
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .and_then(|p| p.first())
        .and_then(|p| p.get("text"))
        .and_then(Value::as_str)
        .ok_or_else(|| TranslateError::Parse("no candidate text in Gemini response".into()))?;
    serde_json::from_str::<TranslationResult>(text)
        .map_err(|e| TranslateError::Parse(format!("invalid JSON from Gemini: {e}")))
}

pub struct GeminiProvider {
    api_key: String,
    model: String,
    http: reqwest::Client,
}

impl GeminiProvider {
    pub fn new(api_key: String, model: String) -> Self {
        GeminiProvider { api_key, model, http: reqwest::Client::new() }
    }
}

#[async_trait]
impl TranslationProvider for GeminiProvider {
    async fn translate(&self, text: &str, mode: Mode) -> Result<TranslationResult, TranslateError> {
        let body = build_gemini_request_body(text, mode);
        let resp = self
            .http
            .post(endpoint(&self.model))
            .header("x-goog-api-key", &self.api_key)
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
        parse_gemini_response(&json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_body_has_system_user_and_schema() {
        let body = build_gemini_request_body("address", Mode::Word);
        assert_eq!(body["contents"][0]["parts"][0]["text"], "address");
        assert_eq!(body["contents"][0]["role"], "user");
        assert!(body["systemInstruction"]["parts"][0]["text"].is_string());
        assert_eq!(body["generationConfig"]["responseMimeType"], "application/json");
        assert!(body["generationConfig"]["responseSchema"].is_object());
        // Gemini schema must NOT contain additionalProperties.
        assert!(body["generationConfig"]["responseSchema"]
            .to_string()
            .find("additionalProperties")
            .is_none());
    }

    #[test]
    fn parse_gemini_response_extracts_translation() {
        let inner = r#"{"mode":"word","primary":"địa chỉ","senses":[{"pos":"n.","vi":"địa chỉ","note":"nơi cư trú"}],"examples":[{"en":"x","vi":"y","context":"z"}]}"#;
        let body = json!({
            "candidates": [ { "content": { "parts": [ { "text": inner } ], "role": "model" }, "finishReason": "STOP" } ]
        });
        let result = parse_gemini_response(&body).unwrap();
        assert_eq!(result.primary, "địa chỉ");
        assert_eq!(result.senses.len(), 1);
    }

    #[test]
    fn parse_gemini_response_maps_block_to_refusal() {
        let body = json!({ "promptFeedback": { "blockReason": "SAFETY" } });
        assert_eq!(parse_gemini_response(&body), Err(TranslateError::Refusal));
    }

    #[test]
    fn parse_gemini_response_errors_on_bad_json() {
        let body = json!({ "candidates": [ { "content": { "parts": [ { "text": "not json" } ] } } ] });
        assert!(matches!(parse_gemini_response(&body), Err(TranslateError::Parse(_))));
    }
}
