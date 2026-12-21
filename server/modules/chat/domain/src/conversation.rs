use std::collections::BTreeSet;

use shared_domain::UserId;

use crate::{ConversationId, Title};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectAccess {
    None,
    Read,
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinOutcome {
    Joined,
    AlreadyParticipant,
}

#[derive(Debug, Clone)]
pub struct Conversation {
    id: ConversationId,
    created_by: UserId,
    title: Option<Title>,
    participants: BTreeSet<UserId>,
}

impl Conversation {
    pub fn start(created_by: UserId) -> Self {
        Self {
            id: ConversationId::new(),
            created_by,
            title: None,
            participants: BTreeSet::from([created_by]),
        }
    }

    pub fn restore(
        id: ConversationId,
        created_by: UserId,
        title: Option<Title>,
        participants: BTreeSet<UserId>,
    ) -> Self {
        Self {
            id,
            created_by,
            title,
            participants,
        }
    }

    pub fn id(&self) -> ConversationId {
        self.id
    }

    pub fn created_by(&self) -> UserId {
        self.created_by
    }

    pub fn title(&self) -> Option<&Title> {
        self.title.as_ref()
    }

    pub fn participants(&self) -> impl Iterator<Item = UserId> + '_ {
        self.participants.iter().copied()
    }

    pub fn needs_title(&self) -> bool {
        self.title.is_none()
    }

    pub fn rename(&mut self, title: Title) {
        self.title = Some(title);
    }

    pub fn join(&mut self, user: UserId) -> JoinOutcome {
        if self.participants.insert(user) {
            JoinOutcome::Joined
        } else {
            JoinOutcome::AlreadyParticipant
        }
    }

    pub(crate) fn has_participant(&self, user: UserId) -> bool {
        self.participants.contains(&user)
    }
}
