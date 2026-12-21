use shared_domain::{Actor, ProjectRole};

pub struct FilePolicy;

impl FilePolicy {
    pub fn can_read(actor: &Actor, role: Option<ProjectRole>) -> bool {
        actor.user_id().is_some() && role.is_some()
    }

    pub fn can_write(actor: &Actor, role: Option<ProjectRole>) -> bool {
        actor.user_id().is_some() && matches!(role, Some(ProjectRole::Admin | ProjectRole::Member))
    }
}

#[cfg(test)]
mod tests {
    use shared_domain::{Role, UserId};

    use super::*;

    fn user() -> Actor {
        Actor::User {
            id: UserId::new(),
            role: Role::User,
        }
    }

    #[test]
    fn members_write_guests_read_and_strangers_do_neither() {
        let actor = user();
        for (role, read, write) in [
            (Some(ProjectRole::Admin), true, true),
            (Some(ProjectRole::Member), true, true),
            (Some(ProjectRole::Guest), true, false),
            (None, false, false),
        ] {
            assert_eq!(FilePolicy::can_read(&actor, role), read, "{role:?}");
            assert_eq!(FilePolicy::can_write(&actor, role), write, "{role:?}");
        }
    }

    #[test]
    fn the_system_actor_has_no_project_role() {
        assert!(!FilePolicy::can_read(&Actor::System, Some(ProjectRole::Admin)));
        assert!(!FilePolicy::can_write(&Actor::System, Some(ProjectRole::Admin)));
    }
}
