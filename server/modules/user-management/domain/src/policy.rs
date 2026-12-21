use shared_domain::Actor;

pub struct UserPolicy;

impl UserPolicy {
    pub fn can_map_identities(actor: &Actor) -> bool {
        matches!(actor, Actor::System)
    }

    pub fn can_list_users(actor: &Actor) -> bool {
        actor.is_admin()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared_domain::{Role, UserId};

    #[test]
    fn users_cannot_map_identities() {
        assert!(UserPolicy::can_map_identities(&Actor::System));
        assert!(!UserPolicy::can_map_identities(&Actor::User {
            id: UserId::new(),
            role: Role::Admin
        }));
    }

    #[test]
    fn only_admins_list_users() {
        let admin = Actor::User {
            id: UserId::new(),
            role: Role::Admin,
        };
        let user = Actor::User {
            id: UserId::new(),
            role: Role::User,
        };
        assert!(UserPolicy::can_list_users(&admin));
        assert!(!UserPolicy::can_list_users(&user));
        assert!(!UserPolicy::can_list_users(&Actor::System));
    }
}
