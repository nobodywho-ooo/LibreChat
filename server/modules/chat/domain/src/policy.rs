use shared_domain::Actor;

use crate::Conversation;

pub struct ConversationPolicy;

impl ConversationPolicy {
    pub fn can_start_conversation(actor: &Actor) -> bool {
        actor.user_id().is_some()
    }

    pub fn can_read(actor: &Actor, conversation: &Conversation) -> bool {
        Self::is_participant(actor, conversation)
    }

    pub fn can_post(actor: &Actor, conversation: &Conversation) -> bool {
        Self::is_participant(actor, conversation)
    }

    pub fn can_rename(actor: &Actor, conversation: &Conversation) -> bool {
        Self::is_participant(actor, conversation)
    }

    pub fn can_rate_messages(actor: &Actor, conversation: &Conversation) -> bool {
        Self::is_participant(actor, conversation)
    }

    pub fn can_delete(actor: &Actor, conversation: &Conversation) -> bool {
        actor.user_id() == Some(conversation.created_by())
    }

    pub fn can_move_to_project(
        actor: &Actor,
        conversation: &Conversation,
        into_project: bool,
        is_project_editor: bool,
    ) -> bool {
        Self::is_participant(actor, conversation) && (!into_project || is_project_editor)
    }

    pub fn can_remove_by_project(actor: &Actor) -> bool {
        matches!(actor, Actor::System)
    }

    fn is_participant(actor: &Actor, conversation: &Conversation) -> bool {
        actor
            .user_id()
            .is_some_and(|user| conversation.has_participant(user))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use shared_domain::{Role, UserId};

    use super::*;
    use crate::ConversationId;

    fn act_as(id: UserId) -> Actor {
        Actor::User { id, role: Role::User }
    }

    #[test]
    fn participants_read_post_and_rename_but_only_the_creator_deletes() {
        let creator = UserId::new();
        let member = UserId::new();
        let stranger = UserId::new();
        let conversation = Conversation::restore(
            ConversationId::new(),
            creator,
            None,
            BTreeSet::from([creator, member]),
        );

        for actor in [act_as(creator), act_as(member)] {
            assert!(ConversationPolicy::can_read(&actor, &conversation));
            assert!(ConversationPolicy::can_post(&actor, &conversation));
            assert!(ConversationPolicy::can_rename(&actor, &conversation));
            assert!(ConversationPolicy::can_rate_messages(&actor, &conversation));
        }
        assert!(ConversationPolicy::can_delete(&act_as(creator), &conversation));
        assert!(!ConversationPolicy::can_delete(&act_as(member), &conversation));

        assert!(!ConversationPolicy::can_read(&act_as(stranger), &conversation));
        assert!(!ConversationPolicy::can_rate_messages(
            &act_as(stranger),
            &conversation
        ));
        assert!(!ConversationPolicy::can_read(&Actor::System, &conversation));
        assert!(!ConversationPolicy::can_rate_messages(
            &Actor::System,
            &conversation
        ));
        assert!(!ConversationPolicy::can_start_conversation(&Actor::System));
        assert!(ConversationPolicy::can_move_to_project(
            &act_as(member),
            &conversation,
            true,
            true
        ));
        assert!(!ConversationPolicy::can_move_to_project(
            &act_as(member),
            &conversation,
            true,
            false
        ));
        assert!(ConversationPolicy::can_move_to_project(
            &act_as(member),
            &conversation,
            false,
            false
        ));
        assert!(!ConversationPolicy::can_move_to_project(
            &act_as(stranger),
            &conversation,
            true,
            true
        ));
        assert!(ConversationPolicy::can_remove_by_project(&Actor::System));
        assert!(!ConversationPolicy::can_remove_by_project(&act_as(creator)));
    }
}
