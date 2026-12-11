use std::convert::Infallible;

use axum::extract::{FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, KeepAliveStream, Sse};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chat_application::{
    ConversationCursor, DeleteConversationError, GetConversationError, ListConversationsError,
    RenameConversationError, SetFeedbackError, StartTurn, StartTurnError,
};
use chat_domain::{ConversationId, MessageId, MessageText, Title};
use chrono::DateTime;
use futures::StreamExt;
use futures::stream::BoxStream;
use serde::Deserialize;
use serde_json::{Value, json};
use shared_application::{Committed, Db};
use shared_domain::UserId;
use shared_infrastructure::{ApiError, Authenticator, CurrentActor};
use uuid::Uuid;

use crate::project_endpoints::ProjectEndpoints;
use crate::serializers::{ConversationSerializer, FeedbackSerializer, MessageSerializer, ToolSerializer};
use crate::{Chat, UserEvent};

const DEFAULT_PAGE_SIZE: u32 = 25;
const MAX_PAGE_SIZE: u32 = 100;

pub struct ChatEndpoints;

#[derive(Deserialize)]
struct ListQuery {
    cursor: Option<String>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct RenameBody {
    title: String,
}

#[derive(Deserialize)]
struct FeedbackBody {
    #[serde(default)]
    feedback: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartTurnBody {
    conversation_id: Option<Uuid>,
    message_id: Uuid,
    parent_message_id: Option<Uuid>,
    text: String,
    #[serde(default)]
    tools: Vec<String>,
}

type EventStream = Sse<KeepAliveStream<BoxStream<'static, Result<Event, Infallible>>>>;

impl ChatEndpoints {
    pub fn build_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Chat: FromRef<S>,
    {
        Router::new()
            .merge(ProjectEndpoints::build_router())
            .route("/conversations", get(Self::list_conversations))
            .route(
                "/conversations/{id}",
                get(Self::show_conversation)
                    .patch(Self::rename_conversation)
                    .delete(Self::delete_conversation),
            )
            .route(
                "/conversations/{id}/generation",
                get(Self::stream_generation).delete(Self::abort_generation),
            )
            .route(
                "/conversations/{conversation_id}/messages/{message_id}/feedback",
                put(Self::set_feedback),
            )
            .route("/turns", post(Self::start_turn))
            .route("/events", get(Self::stream_events))
    }

    async fn list_conversations(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Query(query): Query<ListQuery>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let after = query.cursor.as_deref().map(Self::parse_cursor).transpose()?;
        let limit = query.limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
        let mut tx = db.read(actor).await?;
        let mut page = chat
            .conversations
            .list(&mut tx, after, limit + 1)
            .await
            .map_err(|err| match err {
                ListConversationsError::Forbidden => ApiError::Forbidden,
                ListConversationsError::Database(err) => err.into(),
            })?;
        let has_more = page.len() > limit as usize;
        page.truncate(limit as usize);
        let next_cursor = has_more
            .then(|| page.last().map(|c| Self::format_cursor(c.to_cursor())))
            .flatten();
        let conversations: Vec<Value> = page
            .iter()
            .map(|c| ConversationSerializer::serialize(c, chat.generations.is_running(c.id)))
            .collect();
        Ok(tx
            .commit(Json(
                json!({ "conversations": conversations, "nextCursor": next_cursor }),
            ))
            .await?)
    }

    async fn show_conversation(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let id = ConversationId(id);
        let mut tx = db.read(actor).await?;
        let detail = chat
            .conversations
            .get_detail(&mut tx, id)
            .await
            .map_err(|err| match err {
                GetConversationError::NotFound => ApiError::NotFound,
                GetConversationError::Database(err) => err.into(),
            })?;
        let messages: Vec<Value> = detail
            .messages
            .iter()
            .map(|m| MessageSerializer::serialize(&m.message, detail.feedback.get(&m.message.id())))
            .collect();
        let body = json!({
            "conversation": ConversationSerializer::serialize(
                &detail.conversation,
                chat.generations.is_running(id),
            ),
            "messages": messages,
        });
        Ok(tx.commit(Json(body)).await?)
    }

    async fn rename_conversation(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Json(body): Json<RenameBody>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let title = Title::parse(&body.title).map_err(|_| ApiError::BadRequest {
            code: "invalid_title",
        })?;
        let mut tx = db.write(actor).await?;
        let conversation = chat
            .conversations
            .rename(&mut tx, ConversationId(id), title.clone())
            .await
            .map_err(|err| match err {
                RenameConversationError::NotFound => ApiError::NotFound,
                RenameConversationError::Database(err) => err.into(),
            })?;
        let committed = tx
            .commit(Json(json!({ "conversationId": id, "title": title.as_str() })))
            .await?;
        chat.events.publish(
            conversation.participants(),
            &UserEvent::TitleSet {
                conversation_id: id,
                title: title.as_str().to_owned(),
            },
        );
        Ok(committed)
    }

    async fn set_feedback(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path((_conversation_id, message_id)): Path<(Uuid, Uuid)>,
        Json(body): Json<FeedbackBody>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let feedback = body
            .feedback
            .map(FeedbackSerializer::deserialize)
            .transpose()
            .map_err(|_| ApiError::BadRequest {
                code: "invalid_feedback",
            })?;
        let mut tx = db.write(actor).await?;
        let rated = chat
            .feedback
            .set_feedback(&mut tx, MessageId(message_id), feedback)
            .await
            .map_err(|err| match err {
                SetFeedbackError::NotFound => ApiError::NotFound,
                SetFeedbackError::NotRateable => ApiError::BadRequest {
                    code: "message_not_rateable",
                },
                SetFeedbackError::Database(err) => err.into(),
            })?;
        let body = json!({
            "conversationId": rated.conversation_id.to_string(),
            "messageId": rated.message_id.to_string(),
            "feedback": rated.feedback.as_ref().map(FeedbackSerializer::serialize),
        });
        Ok(tx.commit(Json(body)).await?)
    }

    async fn delete_conversation(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let mut tx = db.write(actor).await?;
        let conversation = chat
            .conversations
            .delete(&mut tx, ConversationId(id))
            .await
            .map_err(|err| match err {
                DeleteConversationError::NotFound => ApiError::NotFound,
                DeleteConversationError::Forbidden => ApiError::Forbidden,
                DeleteConversationError::Database(err) => err.into(),
            })?;
        let committed = tx.commit(StatusCode::NO_CONTENT).await?;
        if let Some(generation) = chat.generations.get(ConversationId(id)) {
            generation.cancel();
        }
        chat.events.publish(
            conversation.participants(),
            &UserEvent::ConversationDeleted { conversation_id: id },
        );
        Ok(committed)
    }

    async fn start_turn(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Json(body): Json<StartTurnBody>,
    ) -> Result<Committed<(StatusCode, Json<Value>)>, ApiError> {
        let text = MessageText::parse(&body.text).map_err(|_| ApiError::BadRequest {
            code: "invalid_message",
        })?;
        let tools = body
            .tools
            .iter()
            .map(|name| ToolSerializer::deserialize(name))
            .collect::<Result<_, _>>()
            .map_err(|_| ApiError::BadRequest { code: "unknown_tool" })?;
        let conversation_id = body.conversation_id.map(ConversationId);
        if conversation_id.is_some_and(|id| chat.generations.is_running(id)) {
            return Err(ApiError::Conflict { code: "conflict" });
        }
        let input = StartTurn {
            conversation_id,
            message_id: MessageId(body.message_id),
            parent_id: body.parent_message_id.filter(|id| !id.is_nil()).map(MessageId),
            text,
            tools,
        };

        let mut tx = db.write(actor).await?;
        let turn = chat.turns.start(&mut tx, input).await.map_err(|err| match err {
            StartTurnError::Forbidden => ApiError::Forbidden,
            StartTurnError::NotFound => ApiError::NotFound,
            StartTurnError::ParentNotFound => ApiError::BadRequest {
                code: "parent_not_found",
            },
            StartTurnError::AlreadyStarted => ApiError::Conflict { code: "conflict" },
            StartTurnError::Database(err) => err.into(),
        })?;
        let response = (
            StatusCode::CREATED,
            Json(json!({
                "conversationId": turn.conversation_id.to_string(),
                "messageId": turn.user_message.id().to_string(),
            })),
        );
        let committed = tx.commit(response).await?;

        let generation = chat
            .generations
            .begin(turn.conversation_id, turn.participants.iter().copied())
            .map_err(|_| ApiError::Conflict { code: "conflict" })?;
        let conversation_id = turn.conversation_id.0;
        if turn.is_new_conversation {
            chat.events.publish(
                turn.participants.iter().copied(),
                &UserEvent::ConversationCreated { conversation_id },
            );
        }
        chat.events.publish(
            turn.participants.iter().copied(),
            &UserEvent::GenerationStarted { conversation_id },
        );
        let runner = chat.runner.clone();
        tokio::spawn(async move { runner.run(actor, generation, turn).await });
        Ok(committed)
    }

    async fn stream_generation(
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<EventStream, ApiError> {
        let user = actor.user_id().ok_or(ApiError::Forbidden)?;
        let generation = chat
            .generations
            .get(ConversationId(id))
            .filter(|g| g.is_visible_to(user))
            .ok_or(ApiError::NotFound)?;
        let events = generation
            .subscribe()
            .map(|frame| Ok(Event::default().event(frame.event.as_str()).data(&*frame.data)));
        Ok(Sse::new(events.boxed()).keep_alive(KeepAlive::default()))
    }

    async fn abort_generation(
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<StatusCode, ApiError> {
        let user = actor.user_id().ok_or(ApiError::Forbidden)?;
        let generation = chat
            .generations
            .get(ConversationId(id))
            .filter(|g| g.is_visible_to(user) && !g.is_finished())
            .ok_or(ApiError::NotFound)?;
        generation.cancel();
        Ok(StatusCode::NO_CONTENT)
    }

    async fn stream_events(
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
    ) -> Result<EventStream, ApiError> {
        let user: UserId = actor.user_id().ok_or(ApiError::Forbidden)?;
        let events = chat.events.subscribe(user).map(|event| {
            Ok(Event::default()
                .event("message")
                .data(serde_json::to_string(&event).unwrap_or_default()))
        });
        Ok(Sse::new(events.boxed()).keep_alive(KeepAlive::default()))
    }

    fn format_cursor(cursor: ConversationCursor) -> String {
        format!("{}_{}", cursor.last_message_at.timestamp_micros(), cursor.id)
    }

    fn parse_cursor(raw: &str) -> Result<ConversationCursor, ApiError> {
        let invalid = || ApiError::BadRequest {
            code: "invalid_cursor",
        };
        let (micros, id) = raw.split_once('_').ok_or_else(invalid)?;
        let micros: i64 = micros.parse().map_err(|_| invalid())?;
        Ok(ConversationCursor {
            last_message_at: DateTime::from_timestamp_micros(micros).ok_or_else(invalid)?,
            id: ConversationId(id.parse().map_err(|_| invalid())?),
        })
    }
}
