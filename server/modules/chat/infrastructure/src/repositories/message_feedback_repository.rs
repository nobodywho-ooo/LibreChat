use chat_application::MessageFeedbackRepository;
use chat_domain::{ConversationId, Feedback, FeedbackTag, MessageId, Rating};
use shared_application::{DbError, Tx};
use shared_domain::UserId;
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgMessageFeedbackRepository;

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "feedback_rating", rename_all = "snake_case")]
enum RatingRow {
    ThumbsUp,
    ThumbsDown,
}

impl From<Rating> for RatingRow {
    fn from(rating: Rating) -> Self {
        match rating {
            Rating::ThumbsUp => Self::ThumbsUp,
            Rating::ThumbsDown => Self::ThumbsDown,
        }
    }
}

impl From<RatingRow> for Rating {
    fn from(rating: RatingRow) -> Self {
        match rating {
            RatingRow::ThumbsUp => Self::ThumbsUp,
            RatingRow::ThumbsDown => Self::ThumbsDown,
        }
    }
}

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "feedback_tag", rename_all = "snake_case")]
enum TagRow {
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

impl From<FeedbackTag> for TagRow {
    fn from(tag: FeedbackTag) -> Self {
        match tag {
            FeedbackTag::NotMatched => Self::NotMatched,
            FeedbackTag::Inaccurate => Self::Inaccurate,
            FeedbackTag::BadStyle => Self::BadStyle,
            FeedbackTag::MissingImage => Self::MissingImage,
            FeedbackTag::UnjustifiedRefusal => Self::UnjustifiedRefusal,
            FeedbackTag::NotHelpful => Self::NotHelpful,
            FeedbackTag::Other => Self::Other,
            FeedbackTag::AccurateReliable => Self::AccurateReliable,
            FeedbackTag::CreativeSolution => Self::CreativeSolution,
            FeedbackTag::ClearWellWritten => Self::ClearWellWritten,
            FeedbackTag::AttentionToDetail => Self::AttentionToDetail,
        }
    }
}

impl From<TagRow> for FeedbackTag {
    fn from(tag: TagRow) -> Self {
        match tag {
            TagRow::NotMatched => Self::NotMatched,
            TagRow::Inaccurate => Self::Inaccurate,
            TagRow::BadStyle => Self::BadStyle,
            TagRow::MissingImage => Self::MissingImage,
            TagRow::UnjustifiedRefusal => Self::UnjustifiedRefusal,
            TagRow::NotHelpful => Self::NotHelpful,
            TagRow::Other => Self::Other,
            TagRow::AccurateReliable => Self::AccurateReliable,
            TagRow::CreativeSolution => Self::CreativeSolution,
            TagRow::ClearWellWritten => Self::ClearWellWritten,
            TagRow::AttentionToDetail => Self::AttentionToDetail,
        }
    }
}

struct FeedbackRow {
    message_id: Uuid,
    rating: RatingRow,
    tag: TagRow,
    comment: Option<String>,
}

impl TryFrom<FeedbackRow> for (MessageId, Feedback) {
    type Error = DbError;

    fn try_from(row: FeedbackRow) -> Result<Self, Self::Error> {
        let feedback = Feedback::new(row.rating.into(), row.tag.into(), row.comment.as_deref())
            .map_err(|err| sqlx::Error::Decode(err.into()))?;
        Ok((MessageId(row.message_id), feedback))
    }
}

impl MessageFeedbackRepository for PgMessageFeedbackRepository {
    async fn upsert(
        &self,
        tx: &mut Tx,
        message_id: MessageId,
        user: UserId,
        feedback: &Feedback,
    ) -> Result<(), DbError> {
        sqlx::query!(
            "INSERT INTO message_feedback (message_id, user_id, rating, tag, comment)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (message_id, user_id) DO UPDATE
             SET rating = EXCLUDED.rating, tag = EXCLUDED.tag, comment = EXCLUDED.comment",
            message_id.0,
            user.0,
            RatingRow::from(feedback.rating()) as RatingRow,
            TagRow::from(feedback.tag()) as TagRow,
            feedback.comment(),
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn delete(&self, tx: &mut Tx, message_id: MessageId, user: UserId) -> Result<(), DbError> {
        sqlx::query!(
            "DELETE FROM message_feedback WHERE message_id = $1 AND user_id = $2",
            message_id.0,
            user.0,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn list_by_conversation_and_user(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        user: UserId,
    ) -> Result<Vec<(MessageId, Feedback)>, DbError> {
        let rows = sqlx::query_as!(
            FeedbackRow,
            r#"SELECT f.message_id,
                      f.rating AS "rating: RatingRow",
                      f.tag AS "tag: TagRow",
                      f.comment
               FROM message_feedback f
               JOIN messages m ON m.id = f.message_id
               WHERE m.conversation_id = $1 AND f.user_id = $2"#,
            conversation_id.0,
            user.0,
        )
        .fetch_all(tx.conn())
        .await?;
        rows.into_iter().map(<(MessageId, Feedback)>::try_from).collect()
    }
}
