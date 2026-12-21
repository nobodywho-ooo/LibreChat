use shared_domain::{Actor, ProjectRole};

pub struct AuditPolicy;

impl AuditPolicy {
    pub fn can_record(actor: &Actor) -> bool {
        matches!(actor, Actor::System)
    }

    pub fn can_read_project_log(actor: &Actor, role: Option<ProjectRole>) -> bool {
        actor.user_id().is_some() && role.is_some()
    }
}

#[cfg(test)]
mod tests {
    use shared_domain::{Role, UserId};

    use super::*;

    #[test]
    fn every_project_member_reads_the_log_and_only_jobs_record() {
        let user = Actor::User {
            id: UserId::new(),
            role: Role::User,
        };

        for role in [ProjectRole::Admin, ProjectRole::Member, ProjectRole::Guest] {
            assert!(AuditPolicy::can_read_project_log(&user, Some(role)));
        }
        assert!(!AuditPolicy::can_read_project_log(&user, None));
        assert!(!AuditPolicy::can_read_project_log(&Actor::System, None));
        assert!(AuditPolicy::can_record(&Actor::System));
        assert!(!AuditPolicy::can_record(&user));
    }
}
