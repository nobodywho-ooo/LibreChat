use chat_domain::{Feedback, FeedbackError, FeedbackTag, Rating};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum RatingJson {
    ThumbsUp,
    ThumbsDown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TagJson {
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
pub(crate) struct FeedbackJson {
    rating: RatingJson,
    tag: TagJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

impl From<&Feedback> for FeedbackJson {
    fn from(feedback: &Feedback) -> Self {
        Self {
            rating: match feedback.rating() {
                Rating::ThumbsUp => RatingJson::ThumbsUp,
                Rating::ThumbsDown => RatingJson::ThumbsDown,
            },
            tag: match feedback.tag() {
                FeedbackTag::NotMatched => TagJson::NotMatched,
                FeedbackTag::Inaccurate => TagJson::Inaccurate,
                FeedbackTag::BadStyle => TagJson::BadStyle,
                FeedbackTag::MissingImage => TagJson::MissingImage,
                FeedbackTag::UnjustifiedRefusal => TagJson::UnjustifiedRefusal,
                FeedbackTag::NotHelpful => TagJson::NotHelpful,
                FeedbackTag::Other => TagJson::Other,
                FeedbackTag::AccurateReliable => TagJson::AccurateReliable,
                FeedbackTag::CreativeSolution => TagJson::CreativeSolution,
                FeedbackTag::ClearWellWritten => TagJson::ClearWellWritten,
                FeedbackTag::AttentionToDetail => TagJson::AttentionToDetail,
            },
            text: feedback.comment().map(str::to_owned),
        }
    }
}

impl TryFrom<FeedbackJson> for Feedback {
    type Error = FeedbackError;

    fn try_from(json: FeedbackJson) -> Result<Self, Self::Error> {
        let rating = match json.rating {
            RatingJson::ThumbsUp => Rating::ThumbsUp,
            RatingJson::ThumbsDown => Rating::ThumbsDown,
        };
        let tag = match json.tag {
            TagJson::NotMatched => FeedbackTag::NotMatched,
            TagJson::Inaccurate => FeedbackTag::Inaccurate,
            TagJson::BadStyle => FeedbackTag::BadStyle,
            TagJson::MissingImage => FeedbackTag::MissingImage,
            TagJson::UnjustifiedRefusal => FeedbackTag::UnjustifiedRefusal,
            TagJson::NotHelpful => FeedbackTag::NotHelpful,
            TagJson::Other => FeedbackTag::Other,
            TagJson::AccurateReliable => FeedbackTag::AccurateReliable,
            TagJson::CreativeSolution => FeedbackTag::CreativeSolution,
            TagJson::ClearWellWritten => FeedbackTag::ClearWellWritten,
            TagJson::AttentionToDetail => FeedbackTag::AttentionToDetail,
        };
        Feedback::new(rating, tag, json.text.as_deref())
    }
}
