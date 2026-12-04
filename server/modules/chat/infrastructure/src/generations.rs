use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chat_domain::ConversationId;
use futures::StreamExt;
use futures::stream::{self, BoxStream};
use shared_domain::UserId;
use tokio::sync::Notify;
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};

use crate::frames::Frame;

#[derive(Clone, Default)]
pub struct Generations {
    by_conversation: Arc<Mutex<HashMap<ConversationId, Arc<Generation>>>>,
}

#[derive(Debug, thiserror::Error)]
#[error("a reply is already being generated in this conversation")]
pub struct AlreadyGenerating;

pub struct Generation {
    conversation_id: ConversationId,
    participants: BTreeSet<UserId>,
    created_at_ms: i64,
    log: Mutex<Log>,
    changed: Notify,
    cancel: CancellationToken,
}

#[derive(Default)]
struct Log {
    frames: Vec<Frame>,
    finished: bool,
}

trait LockIgnoringPoison<T> {
    fn lock_ignoring_poison(&self) -> MutexGuard<'_, T>;
}

impl<T> LockIgnoringPoison<T> for Mutex<T> {
    fn lock_ignoring_poison(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Generations {
    pub fn begin(
        &self,
        conversation_id: ConversationId,
        participants: impl IntoIterator<Item = UserId>,
    ) -> Result<Arc<Generation>, AlreadyGenerating> {
        let mut running = self.by_conversation.lock_ignoring_poison();
        if running.get(&conversation_id).is_some_and(|g| !g.is_finished()) {
            return Err(AlreadyGenerating);
        }
        let generation = Arc::new(Generation {
            conversation_id,
            participants: participants.into_iter().collect(),
            created_at_ms: chrono::Utc::now().timestamp_millis(),
            log: Mutex::default(),
            changed: Notify::new(),
            cancel: CancellationToken::new(),
        });
        running.insert(conversation_id, Arc::clone(&generation));
        Ok(generation)
    }

    pub fn get(&self, conversation_id: ConversationId) -> Option<Arc<Generation>> {
        self.by_conversation
            .lock_ignoring_poison()
            .get(&conversation_id)
            .cloned()
    }

    pub fn list_running_for(&self, user: UserId) -> Vec<ConversationId> {
        self.by_conversation
            .lock_ignoring_poison()
            .values()
            .filter(|g| !g.is_finished() && g.is_visible_to(user))
            .map(|g| g.conversation_id)
            .collect()
    }

    pub fn forget_after(&self, generation: &Arc<Generation>, delay: Duration) {
        let generations = self.clone();
        let generation = Arc::clone(generation);
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let mut running = generations.by_conversation.lock_ignoring_poison();
            if running
                .get(&generation.conversation_id)
                .is_some_and(|current| Arc::ptr_eq(current, &generation))
            {
                running.remove(&generation.conversation_id);
            }
        });
    }
}

impl Generation {
    pub fn conversation_id(&self) -> ConversationId {
        self.conversation_id
    }

    pub fn created_at_ms(&self) -> i64 {
        self.created_at_ms
    }

    pub fn is_visible_to(&self, user: UserId) -> bool {
        self.participants.contains(&user)
    }

    pub fn is_finished(&self) -> bool {
        self.log.lock_ignoring_poison().finished
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn wait_for_cancel(&self) -> WaitForCancellationFutureOwned {
        self.cancel.clone().cancelled_owned()
    }

    pub fn push(&self, frame: Frame) {
        self.log.lock_ignoring_poison().frames.push(frame);
        self.changed.notify_waiters();
    }

    pub fn finish(&self) {
        self.log.lock_ignoring_poison().finished = true;
        self.changed.notify_waiters();
    }

    pub fn subscribe(self: &Arc<Self>) -> BoxStream<'static, Frame> {
        stream::unfold((Arc::clone(self), 0), |(generation, next)| async move {
            loop {
                let frame = {
                    let changed = generation.changed.notified();
                    tokio::pin!(changed);
                    changed.as_mut().enable();
                    let (frame, finished) = {
                        let log = generation.log.lock_ignoring_poison();
                        (log.frames.get(next).cloned(), log.finished)
                    };
                    match frame {
                        Some(frame) => frame,
                        None if finished => return None,
                        None => {
                            changed.await;
                            continue;
                        }
                    }
                };
                return Some((frame, (generation, next + 1)));
            }
        })
        .boxed()
    }
}
