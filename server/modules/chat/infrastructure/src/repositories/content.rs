use chat_domain::ContentPart;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ContentPartJson {
    Text { text: String },
    Think { think: String },
    Error { error: String },
}

impl From<&ContentPart> for ContentPartJson {
    fn from(part: &ContentPart) -> Self {
        match part {
            ContentPart::Text(text) => Self::Text { text: text.clone() },
            ContentPart::Think(think) => Self::Think { think: think.clone() },
            ContentPart::Error(error) => Self::Error { error: error.clone() },
        }
    }
}

impl From<ContentPartJson> for ContentPart {
    fn from(part: ContentPartJson) -> Self {
        match part {
            ContentPartJson::Text { text } => Self::Text(text),
            ContentPartJson::Think { think } => Self::Think(think),
            ContentPartJson::Error { error } => Self::Error(error),
        }
    }
}
