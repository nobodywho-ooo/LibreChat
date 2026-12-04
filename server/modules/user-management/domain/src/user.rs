use shared_domain::{Actor, Role, UserId};
use uuid::Uuid;

/// The Kratos identity a user signs in with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdentityId(pub Uuid);

/// Our side of a Kratos identity: the id other modules reference, and the role.
/// Email and name stay in Kratos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: UserId,
    pub identity_id: IdentityId,
    pub role: Role,
}

impl User {
    pub fn new(identity_id: IdentityId) -> Self {
        Self {
            id: UserId::new(),
            identity_id,
            role: Role::User,
        }
    }

    pub fn to_actor(&self) -> Actor {
        Actor::User {
            id: self.id,
            role: self.role,
        }
    }
}
