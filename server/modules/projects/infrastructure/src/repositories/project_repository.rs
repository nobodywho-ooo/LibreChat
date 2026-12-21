use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use projects_application::{
    InsertMemberOutcome, InsertProjectOutcome, MemberCandidateView, ProjectMemberView, ProjectRepository,
    ProjectSummaryView, ProjectView, UpdateProjectOutcome,
};
use projects_domain::{
    Project, ProjectDescription, ProjectDetailsError, ProjectInstructions, ProjectName, ProjectRole,
};
use shared_application::{DbError, PageCursor, Tx};
use shared_domain::{ProjectId, UserId};
use uuid::Uuid;

const NAME_UNIQUE_INDEX: &str = "projects_name_unique";

#[derive(Clone, Copy, Default)]
pub struct PgProjectRepository;

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "project_role", rename_all = "snake_case")]
enum RoleRow {
    Admin,
    Member,
    Guest,
}

impl From<ProjectRole> for RoleRow {
    fn from(role: ProjectRole) -> Self {
        match role {
            ProjectRole::Admin => Self::Admin,
            ProjectRole::Member => Self::Member,
            ProjectRole::Guest => Self::Guest,
        }
    }
}

impl From<RoleRow> for ProjectRole {
    fn from(role: RoleRow) -> Self {
        match role {
            RoleRow::Admin => Self::Admin,
            RoleRow::Member => Self::Member,
            RoleRow::Guest => Self::Guest,
        }
    }
}

struct ProjectRow {
    id: Uuid,
    created_by_user_id: Uuid,
    name: String,
    description: String,
    instructions: String,
    version: i64,
}

struct MemberRow {
    user_id: Uuid,
    role: RoleRow,
}

struct MemberViewRow {
    user_id: Uuid,
    role: RoleRow,
    name: String,
    email: String,
}

impl From<MemberViewRow> for ProjectMemberView {
    fn from(row: MemberViewRow) -> Self {
        Self {
            user_id: UserId(row.user_id),
            role: row.role.into(),
            name: row.name,
            email: row.email,
        }
    }
}

struct ViewRow {
    id: Uuid,
    name: String,
    description: String,
    instructions: String,
    conversation_count: i64,
    last_activity_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
}

struct SummaryRow {
    id: Uuid,
    name: String,
    description: String,
    role: RoleRow,
    conversation_count: i64,
    last_activity_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
}

impl From<SummaryRow> for ProjectSummaryView {
    fn from(row: SummaryRow) -> Self {
        Self {
            id: ProjectId(row.id),
            name: row.name,
            description: row.description,
            role: row.role.into(),
            conversation_count: row.conversation_count,
            last_activity_at: row.last_activity_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
            version: row.version,
        }
    }
}

impl ProjectRepository for PgProjectRepository {
    async fn find(&self, tx: &mut Tx, id: ProjectId) -> Result<Option<Project>, DbError> {
        let row = sqlx::query_as!(
            ProjectRow,
            "SELECT id, created_by_user_id, name, description, instructions, version
             FROM projects WHERE id = $1",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        PgProjectRepository::restore_with_members(tx, row).await
    }

    async fn find_for_update(&self, tx: &mut Tx, id: ProjectId) -> Result<Option<Project>, DbError> {
        let row = sqlx::query_as!(
            ProjectRow,
            "SELECT id, created_by_user_id, name, description, instructions, version
             FROM projects WHERE id = $1 FOR UPDATE",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        PgProjectRepository::restore_with_members(tx, row).await
    }

    async fn insert(&self, tx: &mut Tx, project: &Project) -> Result<InsertProjectOutcome, DbError> {
        let inserted = sqlx::query!(
            "INSERT INTO projects (id, created_by_user_id, name, description, instructions)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT ((lower(name))) DO NOTHING",
            project.id().0,
            project.created_by().0,
            project.name().as_str(),
            project.description().as_str(),
            project.instructions().as_str(),
        )
        .execute(tx.conn())
        .await?;
        if inserted.rows_affected() == 0 {
            return Ok(InsertProjectOutcome::NameTaken);
        }
        for (user, role) in project.members() {
            sqlx::query!(
                "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3)",
                project.id().0,
                user.0,
                RoleRow::from(role) as RoleRow,
            )
            .execute(tx.conn())
            .await?;
        }
        Ok(InsertProjectOutcome::Inserted)
    }

    async fn update_details(&self, tx: &mut Tx, project: &Project) -> Result<UpdateProjectOutcome, DbError> {
        let updated = sqlx::query_scalar!(
            "UPDATE projects SET name = $3, description = $4, instructions = $5
             WHERE id = $1 AND version = $2
             RETURNING version",
            project.id().0,
            project.version(),
            project.name().as_str(),
            project.description().as_str(),
            project.instructions().as_str(),
        )
        .fetch_optional(tx.conn())
        .await;
        match updated {
            Ok(Some(version)) => Ok(UpdateProjectOutcome::Updated { version }),
            Ok(None) => Ok(UpdateProjectOutcome::Stale),
            // The violation aborts the transaction; the caller only reports the error.
            Err(err) if PgProjectRepository::is_name_taken(&err) => Ok(UpdateProjectOutcome::NameTaken),
            Err(err) => Err(err.into()),
        }
    }

    async fn delete(&self, tx: &mut Tx, id: ProjectId) -> Result<(), DbError> {
        sqlx::query!("DELETE FROM projects WHERE id = $1", id.0)
            .execute(tx.conn())
            .await?;
        Ok(())
    }

    async fn insert_member(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
        role: ProjectRole,
    ) -> Result<InsertMemberOutcome, DbError> {
        // Selecting from users skips unknown ids without a foreign key violation,
        // which would abort the transaction.
        let inserted = sqlx::query!(
            "INSERT INTO project_members (project_id, user_id, role)
             SELECT $1, id, $3 FROM users WHERE id = $2",
            project.0,
            user.0,
            RoleRow::from(role) as RoleRow,
        )
        .execute(tx.conn())
        .await?;
        Ok(match inserted.rows_affected() {
            0 => InsertMemberOutcome::UserNotFound,
            _ => InsertMemberOutcome::Inserted,
        })
    }

    async fn list_member_candidates(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<Vec<MemberCandidateView>, DbError> {
        let rows = sqlx::query!(
            "SELECT u.id, u.name, u.email FROM users u
             WHERE NOT EXISTS (
                 SELECT 1 FROM project_members m WHERE m.project_id = $1 AND m.user_id = u.id
             )
             ORDER BY lower(u.name), lower(u.email)
             LIMIT 500",
            project.0,
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| MemberCandidateView {
                user_id: UserId(row.id),
                name: row.name,
                email: row.email,
            })
            .collect())
    }

    async fn update_member_role(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
        role: ProjectRole,
    ) -> Result<(), DbError> {
        sqlx::query!(
            "UPDATE project_members SET role = $3 WHERE project_id = $1 AND user_id = $2",
            project.0,
            user.0,
            RoleRow::from(role) as RoleRow,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn delete_member(&self, tx: &mut Tx, project: ProjectId, user: UserId) -> Result<(), DbError> {
        sqlx::query!(
            "DELETE FROM project_members WHERE project_id = $1 AND user_id = $2",
            project.0,
            user.0,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn find_view(&self, tx: &mut Tx, id: ProjectId) -> Result<Option<ProjectView>, DbError> {
        let Some(row) = sqlx::query_as!(
            ViewRow,
            r#"SELECT p.id, p.name, p.description, p.instructions,
                      count(c.id) AS "conversation_count!",
                      GREATEST(p.updated_at, max(c.last_message_at)) AS "last_activity_at!",
                      p.archived_at, p.created_at, p.updated_at, p.version
               FROM projects p
               LEFT JOIN project_conversations pc ON pc.project_id = p.id
               LEFT JOIN conversations c ON c.id = pc.conversation_id AND c.archived_at IS NULL
               WHERE p.id = $1
               GROUP BY p.id"#,
            id.0
        )
        .fetch_optional(tx.conn())
        .await?
        else {
            return Ok(None);
        };
        let members = sqlx::query_as!(
            MemberViewRow,
            r#"SELECT m.user_id, m.role AS "role: RoleRow", u.name, u.email
               FROM project_members m
               JOIN users u ON u.id = m.user_id
               WHERE m.project_id = $1
               ORDER BY m.created_at, m.user_id"#,
            row.id
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(Some(ProjectView {
            id: ProjectId(row.id),
            name: row.name,
            description: row.description,
            instructions: row.instructions,
            members: members.into_iter().map(ProjectMemberView::from).collect(),
            conversation_count: row.conversation_count,
            last_activity_at: row.last_activity_at,
            archived_at: row.archived_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
            version: row.version,
        }))
    }

    async fn list_by_member(
        &self,
        tx: &mut Tx,
        member: UserId,
        after: Option<PageCursor>,
        limit: u32,
    ) -> Result<Vec<ProjectSummaryView>, DbError> {
        let rows = sqlx::query_as!(
            SummaryRow,
            r#"SELECT id AS "id!", name AS "name!", description AS "description!",
                      role AS "role!: RoleRow",
                      conversation_count AS "conversation_count!",
                      last_activity_at AS "last_activity_at!",
                      created_at AS "created_at!", updated_at AS "updated_at!",
                      version AS "version!"
               FROM (
                   SELECT p.id, p.name, p.description, m.role, p.created_at, p.updated_at, p.version,
                          count(c.id) AS conversation_count,
                          GREATEST(p.updated_at, max(c.last_message_at)) AS last_activity_at
                   FROM projects p
                   JOIN project_members m ON m.project_id = p.id AND m.user_id = $1
                   LEFT JOIN project_conversations pc ON pc.project_id = p.id
                   LEFT JOIN conversations c ON c.id = pc.conversation_id AND c.archived_at IS NULL
                   WHERE p.archived_at IS NULL
                   GROUP BY p.id, m.role
               ) summary
               WHERE $2::timestamptz IS NULL OR (last_activity_at, id) < ($2, $3::uuid)
               ORDER BY last_activity_at DESC, id DESC
               LIMIT $4"#,
            member.0,
            after.map(|c| c.at),
            after.map(|c| c.id),
            i64::from(limit),
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(rows.into_iter().map(ProjectSummaryView::from).collect())
    }
}

impl PgProjectRepository {
    async fn restore_with_members(tx: &mut Tx, row: Option<ProjectRow>) -> Result<Option<Project>, DbError> {
        let Some(row) = row else {
            return Ok(None);
        };
        let members = PgProjectRepository::list_members(tx, row.id).await?;
        let decode = |err: ProjectDetailsError| DbError::from(sqlx::Error::Decode(err.into()));
        Ok(Some(Project::restore(
            ProjectId(row.id),
            UserId(row.created_by_user_id),
            ProjectName::parse(&row.name).map_err(decode)?,
            ProjectDescription::parse(&row.description).map_err(decode)?,
            ProjectInstructions::parse(&row.instructions).map_err(decode)?,
            members
                .into_iter()
                .map(|m| (UserId(m.user_id), ProjectRole::from(m.role)))
                .collect::<BTreeMap<_, _>>(),
            row.version,
        )))
    }

    async fn list_members(tx: &mut Tx, project_id: Uuid) -> Result<Vec<MemberRow>, DbError> {
        let rows = sqlx::query_as!(
            MemberRow,
            r#"SELECT user_id, role AS "role: RoleRow"
               FROM project_members WHERE project_id = $1
               ORDER BY created_at, user_id"#,
            project_id
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(rows)
    }

    fn is_name_taken(err: &sqlx::Error) -> bool {
        err.as_database_error()
            .and_then(|db| db.constraint())
            .is_some_and(|constraint| constraint == NAME_UNIQUE_INDEX)
    }
}
