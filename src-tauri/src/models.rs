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
