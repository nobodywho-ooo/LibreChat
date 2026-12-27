use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures::StreamExt;
use futures::stream::{self, BoxStream};
use serde::Serialize;
use shared_domain::UserId;
use tokio::sync::broadcast::{self, error::RecvError};
use uuid::Uuid;

use crate::lock::LockIgnoringPoison;

const BUFFERED_EVENTS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum UserEvent {
    ConversationCreated { conversation_id: Uuid },
    ConversationDeleted { conversation_id: Uuid },
    TitleSet { conversation_id: Uuid, title: String },
    GenerationStarted { conversation_id: Uuid },
    GenerationFinished { conversation_id: Uuid },
    HarnessChanged { conversation_id: Uuid },
}

#[derive(Clone, Default)]
pub struct UserEvents {
    channels: Arc<Mutex<HashMap<UserId, broadcast::Sender<UserEvent>>>>,
}

impl UserEvents {
    pub fn publish(&self, users: impl IntoIterator<Item = UserId>, event: &UserEvent) {
        let mut channels = self.channels.lock_ignoring_poison();
        for user in users {
            if let Some(sender) = channels.get(&user)
                && sender.send(event.clone()).is_err()
            {
                channels.remove(&user);
            }
        }
    }

    pub fn subscribe(&self, user: UserId) -> BoxStream<'static, UserEvent> {
        let receiver = self
            .channels
            .lock_ignoring_poison()
            .entry(user)
            .or_insert_with(|| broadcast::channel(BUFFERED_EVENTS).0)
            .subscribe();
        stream::unfold(receiver, |mut receiver| async move {
            loop {
                match receiver.recv().await {
                    Ok(event) => return Some((event, receiver)),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return None,
                }
            }
        })
        .boxed()
    }
}
