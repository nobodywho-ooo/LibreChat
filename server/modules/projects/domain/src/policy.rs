use shared_domain::Actor;

use crate::{Project, ProjectRole};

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

    pub fn can_manage_members(actor: &Actor, project: &Project) -> bool {
        Self::find_role(actor, project) == Some(ProjectRole::Admin)
    }

    pub fn can_sync(actor: &Actor) -> bool {
        matches!(actor, Actor::System)
    }

    fn find_role(actor: &Actor, project: &Project) -> Option<ProjectRole> {
        actor.user_id().and_then(|user| project.find_role(user))
    }
}

#[cfg(test)]
mod tests {
    use shared_domain::{ProjectId, Role, UserId};

    use super::*;
    use crate::{ProjectDescription, ProjectInstructions, ProjectName};

    fn act_as(id: UserId) -> Actor {
        Actor::User { id, role: Role::User }
    }

    #[test]
    fn guests_read_members_also_edit_and_only_admins_delete_and_manage_members() {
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
                ProjectPolicy::can_manage_members(actor, &project),
            )
        };
        assert_eq!(can(&act_as(admin)), (true, true, true, true));
        assert_eq!(can(&act_as(member)), (true, true, false, false));
        assert_eq!(can(&act_as(guest)), (true, false, false, false));
        assert_eq!(can(&act_as(stranger)), (false, false, false, false));
        assert_eq!(can(&Actor::System), (false, false, false, false));
        assert!(ProjectPolicy::can_create(&act_as(stranger)));
        assert!(!ProjectPolicy::can_create(&Actor::System));
        assert!(ProjectPolicy::can_sync(&Actor::System));
        assert!(!ProjectPolicy::can_sync(&act_as(admin)));
    }
}
