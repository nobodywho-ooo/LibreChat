use files_application::ProjectMemberRepository;
use shared_application::{DbError, Tx};
use shared_domain::{ProjectId, ProjectRole, UserId};

#[derive(Clone, Copy, Default)]
pub struct PgProjectMemberRepository;

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "project_role", rename_all = "snake_case")]
enum RoleRow {
    Admin,
    Member,
    Guest,
}

impl From<RoleRow> for ProjectRole {
    fn from(row: RoleRow) -> Self {
        match row {
            RoleRow::Admin => Self::Admin,
            RoleRow::Member => Self::Member,
            RoleRow::Guest => Self::Guest,
        }
    }
}

impl ProjectMemberRepository for PgProjectMemberRepository {
    async fn find_role(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> Result<Option<ProjectRole>, DbError> {
        let role = sqlx::query_scalar!(
            r#"SELECT role AS "role: RoleRow" FROM project_members WHERE project_id = $1 AND user_id = $2"#,
            project.0,
            user.0
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(role.map(ProjectRole::from))
    }
}
