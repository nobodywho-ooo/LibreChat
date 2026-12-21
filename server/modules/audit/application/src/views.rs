use audit_domain::AuditEntryId;
use chrono::{DateTime, Utc};
use shared_application::PageCursor;
use shared_domain::{AuditEvent, UserId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntryView {
    pub id: AuditEntryId,
    pub occurred_at: DateTime<Utc>,
    pub actor: Option<AuditUserView>,
    pub member: Option<AuditUserView>,
    pub event: AuditEvent,
}

impl AuditEntryView {
    pub fn to_cursor(&self) -> PageCursor {
        PageCursor {
            at: self.occurred_at,
            id: self.id.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditUserView {
    pub id: UserId,
    pub name: String,
    pub email: String,
}
