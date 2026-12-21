use std::collections::HashMap;

use files_application::UserNameRepository;
use shared_application::{DbError, Tx};
use shared_domain::UserId;
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgUserNameRepository;

impl UserNameRepository for PgUserNameRepository {
    async fn list_names(&self, tx: &mut Tx, users: &[UserId]) -> Result<HashMap<UserId, String>, DbError> {
        let ids: Vec<Uuid> = users.iter().map(|user| user.0).collect();
        let rows = sqlx::query!("SELECT id, name, email FROM users WHERE id = ANY($1)", &ids)
            .fetch_all(tx.conn())
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let name = if row.name.trim().is_empty() {
                    row.email
                } else {
                    row.name
                };
                (UserId(row.id), name)
            })
            .collect())
    }
}
