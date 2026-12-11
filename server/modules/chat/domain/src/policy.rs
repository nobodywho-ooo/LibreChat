use shared_domain::Actor;

use crate::{Conversation, Project, ProjectRole};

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

    fn is_participant(actor: &Actor, conversation: &Conversation) -> bool {
        actor
            .user_id()
            .is_some_and(|user| conversation.has_participant(user))
    }
}

pub struct ProjectPolicy;

impl ProjectPolicy {
    pub fn can_create(actor: &Actor) -> bool {
        actor.user_id().is_some()
    }

    pub fn can_read(actor: &Actor, project: &Project) -> bool {
        Self::find_role(actor, project).is_some()
    }

    pub fn can_edit(actor: &Actor, project: &Project) -> bool {
        matches!(
            Self::find_role(actor, project),
            Some(ProjectRole::Admin | ProjectRole::Member)
        )
    }

    // Deleting removes the project's conversations for everyone in them, members
    // of the project or not.
    pub fn can_delete(actor: &Actor, project: &Project) -> bool {
        Self::find_role(actor, project) == Some(ProjectRole::Admin)
    }

    fn find_role(actor: &Actor, project: &Project) -> Option<ProjectRole> {
        actor.user_id().and_then(|user| project.find_role(user))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use shared_domain::{Role, UserId};

    use super::*;
    use crate::{ConversationId, ProjectDescription, ProjectId, ProjectInstructions, ProjectName};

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
    }

    #[test]
    fn guests_read_members_also_edit_and_only_admins_delete() {
        let admin = UserId::new();
        let member = UserId::new();
        let guest = UserId::new();
        let stranger = UserId::new();
        let project = Project::restore(
            ProjectId::new(),
            admin,
            ProjectName::parse("Q3 Launch").unwrap(),
            ProjectDescription::default(),
            ProjectInstructions::default(),
            [
                (admin, ProjectRole::Admin),
                (member, ProjectRole::Member),
                (guest, ProjectRole::Guest),
            ]
            .into(),
            1,
        );

        let can = |actor: &Actor| {
            (
                ProjectPolicy::can_read(actor, &project),
                ProjectPolicy::can_edit(actor, &project),
                ProjectPolicy::can_delete(actor, &project),
            )
        };
        assert_eq!(can(&act_as(admin)), (true, true, true));
        assert_eq!(can(&act_as(member)), (true, true, false));
        assert_eq!(can(&act_as(guest)), (true, false, false));
        assert_eq!(can(&act_as(stranger)), (false, false, false));
        assert_eq!(can(&Actor::System), (false, false, false));
        assert!(ProjectPolicy::can_create(&act_as(stranger)));
        assert!(!ProjectPolicy::can_create(&Actor::System));
    }
}
