use shared_domain::{Actor, Role, UserId};
use uuid::Uuid;

/// The Kratos identity a user signs in with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdentityId(pub Uuid);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileUpdate {
    Changed,
    Unchanged,
}

/// Our side of a Kratos identity: the id other modules reference, the role, and
/// a copy of the identity's email and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: UserId,
    pub identity_id: IdentityId,
    pub role: Role,
    pub profile: Profile,
}

impl User {
    pub fn new(identity_id: IdentityId, profile: Profile) -> Self {
        Self {
            id: UserId::new(),
            identity_id,
            role: Role::User,
            profile,
        }
    }

    pub fn to_actor(&self) -> Actor {
        Actor::User {
            id: self.id,
            role: self.role,
        }
    }

    pub fn update_profile(&mut self, profile: Profile) -> ProfileUpdate {
        if self.profile == profile {
            return ProfileUpdate::Unchanged;
        }
        self.profile = profile;
        ProfileUpdate::Changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn describe(email: &str, name: &str) -> Profile {
        Profile {
            email: email.to_owned(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn a_profile_update_reports_whether_anything_changed() {
        let mut user = User::new(IdentityId(Uuid::now_v7()), describe("alice@example.com", "Alice"));

        assert_eq!(
            user.update_profile(describe("alice@example.com", "Alice")),
            ProfileUpdate::Unchanged
        );
        assert_eq!(
            user.update_profile(describe("alice@example.com", "Alice Novak")),
            ProfileUpdate::Changed
        );
        assert_eq!(user.profile.name, "Alice Novak");
    }
}
