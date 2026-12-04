use shared_domain::Actor;

pub struct UserPolicy;

impl UserPolicy {
    pub fn can_map_identities(actor: &Actor) -> bool {
        matches!(actor, Actor::System)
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
}
