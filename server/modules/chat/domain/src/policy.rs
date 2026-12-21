use shared_domain::Actor;

use crate::{Conversation, ProjectAccess};

pub struct ConversationPolicy;

impl ConversationPolicy {
    pub fn can_start_conversation(actor: &Actor) -> bool {
        actor.user_id().is_some()
    }

    pub fn can_read(actor: &Actor, conversation: &Conversation, project: ProjectAccess) -> bool {
        Self::is_participant(actor, conversation) || Self::is_project_member(actor, project)
    }

    pub fn can_post(actor: &Actor, conversation: &Conversation, project: ProjectAccess) -> bool {
        Self::can_read(actor, conversation, project)
    }

    pub fn can_rename(actor: &Actor, conversation: &Conversation, project: ProjectAccess) -> bool {
        Self::can_read(actor, conversation, project)
    }

    pub fn can_rate_messages(actor: &Actor, conversation: &Conversation, project: ProjectAccess) -> bool {
        Self::can_read(actor, conversation, project)
    }

    pub fn can_delete(actor: &Actor, conversation: &Conversation) -> bool {
        actor.user_id() == Some(conversation.created_by())
    }

    pub fn can_place_in_project(actor: &Actor, access: ProjectAccess) -> bool {
        actor.user_id().is_some() && access == ProjectAccess::Edit
    }

    pub fn can_move_to_project(
        actor: &Actor,
        conversation: &Conversation,
        target: Option<ProjectAccess>,
    ) -> bool {
        Self::is_participant(actor, conversation)
            && target.is_none_or(|access| Self::can_place_in_project(actor, access))
    }

    pub fn can_remove_by_project(actor: &Actor) -> bool {
        matches!(actor, Actor::System)
    }

    fn is_project_member(actor: &Actor, project: ProjectAccess) -> bool {
        actor.user_id().is_some() && project != ProjectAccess::None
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
    use crate::{ConversationId, JoinOutcome};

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

        let outside = ProjectAccess::None;
        for actor in [act_as(creator), act_as(member)] {
            assert!(ConversationPolicy::can_read(&actor, &conversation, outside));
            assert!(ConversationPolicy::can_post(&actor, &conversation, outside));
            assert!(ConversationPolicy::can_rename(&actor, &conversation, outside));
            assert!(ConversationPolicy::can_rate_messages(
                &actor,
                &conversation,
                outside
            ));
        }
        assert!(ConversationPolicy::can_delete(&act_as(creator), &conversation));
        assert!(!ConversationPolicy::can_delete(&act_as(member), &conversation));

        assert!(!ConversationPolicy::can_read(
            &act_as(stranger),
            &conversation,
            outside
        ));
        assert!(!ConversationPolicy::can_rate_messages(
            &act_as(stranger),
            &conversation,
            outside
        ));
        assert!(!ConversationPolicy::can_read(
            &Actor::System,
            &conversation,
            outside
        ));
        assert!(!ConversationPolicy::can_read(
            &Actor::System,
            &conversation,
            ProjectAccess::Edit
        ));
        assert!(!ConversationPolicy::can_start_conversation(&Actor::System));
        let can_move =
            |actor: &Actor, target| ConversationPolicy::can_move_to_project(actor, &conversation, target);
        assert!(can_move(&act_as(member), Some(ProjectAccess::Edit)));
        assert!(!can_move(&act_as(member), Some(ProjectAccess::Read)));
        assert!(!can_move(&act_as(member), Some(ProjectAccess::None)));
        assert!(can_move(&act_as(member), None));
        assert!(!can_move(&act_as(stranger), Some(ProjectAccess::Edit)));
        assert!(ConversationPolicy::can_remove_by_project(&Actor::System));
        assert!(!ConversationPolicy::can_remove_by_project(&act_as(creator)));
    }

    #[test]
    fn every_project_member_reads_and_posts_in_project_conversations() {
        let creator = UserId::new();
        let colleague = UserId::new();
        let conversation =
            Conversation::restore(ConversationId::new(), creator, None, BTreeSet::from([creator]));

        for access in [ProjectAccess::Read, ProjectAccess::Edit] {
            assert!(ConversationPolicy::can_read(
                &act_as(colleague),
                &conversation,
                access
            ));
            assert!(ConversationPolicy::can_post(
                &act_as(colleague),
                &conversation,
                access
            ));
            assert!(ConversationPolicy::can_rename(
                &act_as(colleague),
                &conversation,
                access
            ));
            assert!(ConversationPolicy::can_rate_messages(
                &act_as(colleague),
                &conversation,
                access
            ));
        }
        assert!(!ConversationPolicy::can_delete(&act_as(colleague), &conversation));
        assert!(!ConversationPolicy::can_move_to_project(
            &act_as(colleague),
            &conversation,
            None
        ));
    }

    #[test]
    fn joining_adds_a_participant_once() {
        let creator = UserId::new();
        let colleague = UserId::new();
        let mut conversation =
            Conversation::restore(ConversationId::new(), creator, None, BTreeSet::from([creator]));

        assert_eq!(conversation.join(creator), JoinOutcome::AlreadyParticipant);
        assert_eq!(conversation.join(colleague), JoinOutcome::Joined);
        assert_eq!(conversation.join(colleague), JoinOutcome::AlreadyParticipant);
        assert_eq!(conversation.participants().count(), 2);
    }
}
