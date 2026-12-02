use shared::Actor;

/// Only the system maps Kratos identities to users (session resolution).
pub fn can_map_identities(actor: &Actor) -> bool {
    matches!(actor, Actor::System)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::{Role, UserId};

    #[test]
    fn users_cannot_map_identities() {
        assert!(can_map_identities(&Actor::System));
        assert!(!can_map_identities(&Actor::User {
            id: UserId::new(),
            role: Role::Admin
        }));
    }
}
