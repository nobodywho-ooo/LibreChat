use chat_domain::{Feedback, FeedbackTag, Rating};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SerializedRating {
    ThumbsUp,
    ThumbsDown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SerializedTag {
    NotMatched,
    Inaccurate,
    BadStyle,
    MissingImage,
    UnjustifiedRefusal,
    NotHelpful,
    Other,
    AccurateReliable,
    CreativeSolution,
    ClearWellWritten,
    AttentionToDetail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SerializedFeedback {
    rating: SerializedRating,
    tag: SerializedTag,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid feedback")]
pub(crate) struct InvalidFeedback;

pub(crate) struct FeedbackSerializer;

impl FeedbackSerializer {
    pub(crate) fn serialize(feedback: &Feedback) -> Value {
        json!(SerializedFeedback {
            rating: match feedback.rating() {
                Rating::ThumbsUp => SerializedRating::ThumbsUp,
                Rating::ThumbsDown => SerializedRating::ThumbsDown,
            },
            tag: match feedback.tag() {
                FeedbackTag::NotMatched => SerializedTag::NotMatched,
                FeedbackTag::Inaccurate => SerializedTag::Inaccurate,
                FeedbackTag::BadStyle => SerializedTag::BadStyle,
                FeedbackTag::MissingImage => SerializedTag::MissingImage,
                FeedbackTag::UnjustifiedRefusal => SerializedTag::UnjustifiedRefusal,
                FeedbackTag::NotHelpful => SerializedTag::NotHelpful,
                FeedbackTag::Other => SerializedTag::Other,
                FeedbackTag::AccurateReliable => SerializedTag::AccurateReliable,
                FeedbackTag::CreativeSolution => SerializedTag::CreativeSolution,
                FeedbackTag::ClearWellWritten => SerializedTag::ClearWellWritten,
                FeedbackTag::AttentionToDetail => SerializedTag::AttentionToDetail,
            },
            text: feedback.comment().map(str::to_owned),
        })
    }

    pub(crate) fn deserialize(value: Value) -> Result<Feedback, InvalidFeedback> {
        let serialized: SerializedFeedback = serde_json::from_value(value).map_err(|_| InvalidFeedback)?;
        let rating = match serialized.rating {
            SerializedRating::ThumbsUp => Rating::ThumbsUp,
            SerializedRating::ThumbsDown => Rating::ThumbsDown,
        };
        let tag = match serialized.tag {
            SerializedTag::NotMatched => FeedbackTag::NotMatched,
            SerializedTag::Inaccurate => FeedbackTag::Inaccurate,
            SerializedTag::BadStyle => FeedbackTag::BadStyle,
            SerializedTag::MissingImage => FeedbackTag::MissingImage,
            SerializedTag::UnjustifiedRefusal => FeedbackTag::UnjustifiedRefusal,
            SerializedTag::NotHelpful => FeedbackTag::NotHelpful,
            SerializedTag::Other => FeedbackTag::Other,
            SerializedTag::AccurateReliable => FeedbackTag::AccurateReliable,
            SerializedTag::CreativeSolution => FeedbackTag::CreativeSolution,
            SerializedTag::ClearWellWritten => FeedbackTag::ClearWellWritten,
            SerializedTag::AttentionToDetail => FeedbackTag::AttentionToDetail,
        };
        Feedback::new(rating, tag, serialized.text.as_deref()).map_err(|_| InvalidFeedback)
    }
}
