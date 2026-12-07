const MAX_COMMENT_CHARS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    ThumbsUp,
    ThumbsDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackTag {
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

impl FeedbackTag {
    pub fn rating(self) -> Rating {
        match self {
            Self::AccurateReliable
            | Self::CreativeSolution
            | Self::ClearWellWritten
            | Self::AttentionToDetail => Rating::ThumbsUp,
            Self::NotMatched
            | Self::Inaccurate
            | Self::BadStyle
            | Self::MissingImage
            | Self::UnjustifiedRefusal
            | Self::NotHelpful
            | Self::Other => Rating::ThumbsDown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feedback {
    rating: Rating,
    tag: FeedbackTag,
    comment: Option<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FeedbackError {
    #[error("feedback tag does not belong to the rating")]
    TagMismatch,
    #[error("feedback comment is longer than {MAX_COMMENT_CHARS} characters")]
    CommentTooLong,
}

impl Feedback {
    pub fn new(rating: Rating, tag: FeedbackTag, comment: Option<&str>) -> Result<Self, FeedbackError> {
        if tag.rating() != rating {
            return Err(FeedbackError::TagMismatch);
        }
        let comment = comment.map(str::trim).filter(|c| !c.is_empty());
        if comment.is_some_and(|c| c.chars().count() > MAX_COMMENT_CHARS) {
            return Err(FeedbackError::CommentTooLong);
        }
        Ok(Self {
            rating,
            tag,
            comment: comment.map(str::to_owned),
        })
    }

    pub fn rating(&self) -> Rating {
        self.rating
    }

    pub fn tag(&self) -> FeedbackTag {
        self.tag
    }

    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_must_belong_to_the_rating() {
        assert!(Feedback::new(Rating::ThumbsUp, FeedbackTag::AccurateReliable, None).is_ok());
        assert_eq!(
            Feedback::new(Rating::ThumbsUp, FeedbackTag::Inaccurate, None),
            Err(FeedbackError::TagMismatch)
        );
    }

    #[test]
    fn a_blank_comment_is_none_and_a_long_one_is_refused() {
        let feedback = Feedback::new(Rating::ThumbsDown, FeedbackTag::Other, Some("   ")).unwrap();
        assert_eq!(feedback.comment(), None);
        assert_eq!(
            Feedback::new(Rating::ThumbsDown, FeedbackTag::Other, Some(&"a".repeat(1025))),
            Err(FeedbackError::CommentTooLong)
        );
    }
}
