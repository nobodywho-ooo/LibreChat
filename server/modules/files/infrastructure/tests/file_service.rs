#![allow(clippy::unwrap_used)]

mod common;

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::body::Body;
use files_application::{
    AuthorizeFilesError, DownloadFileError, FileReadAccess, FileWriteAccess, ListFilesError, MoveEntryError,
    ProjectWorkspaceError, RemoveEntryError, UploadFileError,
};
use files_domain::{WorkspaceEntryKind, WorkspacePath};
use files_infrastructure::Files;
use shared_application::Db;
use shared_domain::{Actor, ProjectId, ProjectRole};
use tokio::io::AsyncReadExt;

use common::{
    MAX_UPLOAD_BYTES, add_project_member, build_file_service, create_named_user, create_project, create_user,
    list_queued_jobs,
};

fn parse(raw: &str) -> WorkspacePath {
    WorkspacePath::parse(raw).unwrap()
}

fn read_mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

fn locate_files_dir(root: &Path, project: ProjectId) -> PathBuf {
    root.join(project.to_string()).join("files")
}

async fn authorize_read(
    db: &Db,
    files: &Files,
    actor: Actor,
    project: ProjectId,
) -> Result<FileReadAccess, AuthorizeFilesError> {
    let mut tx = db.read(actor).await.unwrap();
    let access = files.authorize_read(&mut tx, project).await?;
    Ok(tx.commit(access).await.unwrap().into_inner())
}

async fn authorize_write(
    db: &Db,
    files: &Files,
    actor: Actor,
    project: ProjectId,
) -> Result<FileWriteAccess, AuthorizeFilesError> {
    let mut tx = db.read(actor).await.unwrap();
    let access = files.authorize_write(&mut tx, project).await?;
    Ok(tx.commit(access).await.unwrap().into_inner())
}

async fn read_download(files: &Files, access: &FileReadAccess, path: &str) -> String {
    let mut download = files.download(access, parse(path)).await.unwrap();
    let mut content = String::new();
    download.file.read_to_string(&mut content).await.unwrap();
    content
}

async fn list_names(files: &Files, access: &FileReadAccess, dir: Option<&str>) -> Vec<String> {
    files
        .list(access, dir.map(parse))
        .await
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.path.to_string())
        .collect()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn members_write_guests_read_and_strangers_see_nothing(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let workspaces = tempfile::tempdir().unwrap();
    let files = build_file_service(workspaces.path());
    let admin = create_user(&db).await;
    let member = create_user(&db).await;
    let guest = create_user(&db).await;
    let stranger = create_user(&db).await;
    let project = create_project(&db, admin, "Q3").await;
    add_project_member(&db, project, member, ProjectRole::Member).await;
    add_project_member(&db, project, guest, ProjectRole::Guest).await;

    assert!(authorize_write(&db, &files, member, project).await.is_ok());
    assert!(authorize_read(&db, &files, guest, project).await.is_ok());
    assert!(matches!(
        authorize_write(&db, &files, guest, project).await,
        Err(AuthorizeFilesError::Forbidden)
    ));
    assert!(matches!(
        authorize_read(&db, &files, stranger, project).await,
        Err(AuthorizeFilesError::NotFound)
    ));
    assert!(matches!(
        authorize_read(&db, &files, admin, ProjectId::new()).await,
        Err(AuthorizeFilesError::NotFound)
    ));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn users_upload_anywhere_and_manage_the_whole_tree(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let workspaces = tempfile::tempdir().unwrap();
    let files = build_file_service(workspaces.path());
    let admin = create_named_user(&db, "Admin").await;
    let project = create_project(&db, admin, "Q3").await;
    let write = authorize_write(&db, &files, admin, project).await.unwrap();
    let read = authorize_read(&db, &files, admin, project).await.unwrap();

    let root = files.list(&read, None).await.unwrap();
    assert!(root.entries.is_empty());
    assert!(root.protects_uploads);
    let agent_dir = locate_files_dir(workspaces.path(), project);
    assert_eq!(read_mode(&agent_dir), 0o1777);
    assert!(matches!(
        files
            .upload(&write, parse("q3/report.txt"), Body::from("hello"), false)
            .await,
        Err(UploadFileError::Workspace(ProjectWorkspaceError::MissingParent))
    ));

    let dir = files.create_directory(&write, parse("q3")).await.unwrap();
    assert_eq!(dir.kind, WorkspaceEntryKind::Directory);
    assert_eq!(read_mode(&agent_dir.join("q3")), 0o1777);
    let uploaded = files
        .upload(&write, parse("q3/report.txt"), Body::from("hello"), false)
        .await
        .unwrap();
    assert_eq!((uploaded.kind, uploaded.size), (WorkspaceEntryKind::File, 5));
    assert_eq!(uploaded.created_by, admin.user_id());
    assert_eq!(dir.created_by, admin.user_id());
    assert_eq!(read_mode(&agent_dir.join("q3/report.txt")), 0o644);
    assert!(matches!(
        files
            .upload(&write, parse("q3/report.txt"), Body::from("hi"), false)
            .await,
        Err(UploadFileError::Workspace(ProjectWorkspaceError::AlreadyExists))
    ));
    let replaced = files
        .upload(&write, parse("q3/report.txt"), Body::from("hi"), true)
        .await
        .unwrap();
    assert_eq!(replaced.size, 2);
    assert_eq!(read_download(&files, &read, "q3/report.txt").await, "hi");
    assert_eq!(list_names(&files, &read, Some("q3")).await, ["q3/report.txt"]);

    std::fs::create_dir(agent_dir.join("charts")).unwrap();
    std::fs::write(agent_dir.join("analysis.py"), "print(1)").unwrap();
    std::fs::create_dir(agent_dir.join("charts/deep")).unwrap();
    std::fs::write(agent_dir.join("charts/deep/plot.png"), "12345678").unwrap();
    let sizes = files.measure_folders(&read, None).await.unwrap();
    let mut sizes: Vec<_> = sizes
        .into_iter()
        .map(|size| (size.path.to_string(), size.bytes, size.complete))
        .collect();
    sizes.sort();
    assert_eq!(
        sizes,
        [("charts".to_owned(), 8, true), ("q3".to_owned(), 2, true)]
    );
    let listing = files.list(&read, None).await.unwrap();
    let mut tx = db.read(admin).await.unwrap();
    let names = files.find_author_names(&mut tx, &listing.entries).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();
    assert_eq!(
        names.get(&admin.user_id().unwrap()).map(String::as_str),
        Some("Admin")
    );
    std::fs::remove_dir_all(agent_dir.join("charts/deep")).unwrap();
    assert_eq!(
        list_names(&files, &read, None).await,
        ["charts", "q3", "analysis.py"]
    );

    let moved = files
        .move_entry(&write, parse("q3/report.txt"), parse("charts/report.txt"))
        .await
        .unwrap();
    assert_eq!(moved.path.as_str(), "charts/report.txt");
    assert_eq!(
        std::fs::read_to_string(agent_dir.join("charts/report.txt")).unwrap(),
        "hi"
    );
    assert!(matches!(
        files
            .move_entry(&write, parse("charts"), parse("charts/nested"))
            .await,
        Err(MoveEntryError::Workspace(ProjectWorkspaceError::InvalidMove))
    ));
    assert!(matches!(
        files
            .move_entry(&write, parse("analysis.py"), parse("charts"))
            .await,
        Err(MoveEntryError::Workspace(ProjectWorkspaceError::AlreadyExists))
    ));
    files.remove(&write, parse("charts")).await.unwrap();
    assert_eq!(list_names(&files, &read, None).await, ["q3", "analysis.py"]);
    assert!(matches!(
        files.list(&read, Some(parse("analysis.py"))).await,
        Err(ListFilesError::Workspace(ProjectWorkspaceError::NotADirectory))
    ));
    assert!(matches!(
        files.download(&read, parse("q3")).await,
        Err(DownloadFileError::Workspace(ProjectWorkspaceError::NotAFile))
    ));
    assert!(matches!(
        files.remove(&write, parse("q3/missing.txt")).await,
        Err(RemoveEntryError::Workspace(ProjectWorkspaceError::NotFound))
    ));

    let mut tx = db.write(admin).await.unwrap();
    files.record_upload(&mut tx, &write, &uploaded).await.unwrap();
    files
        .record_move(
            &mut tx,
            &write,
            &parse("q3/report.txt"),
            &parse("charts/report.txt"),
        )
        .await
        .unwrap();
    files
        .record_removal(&mut tx, &write, &parse("charts"))
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    let actions: Vec<_> = list_queued_jobs(&db, "audit_record_entry")
        .await
        .into_iter()
        .map(|job| job["event"]["action"].as_str().unwrap().to_owned())
        .filter(|action| action.starts_with("project_file"))
        .collect();
    assert_eq!(
        actions,
        [
            "project_file_uploaded",
            "project_file_moved",
            "project_file_removed"
        ]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn an_upload_over_the_limit_leaves_nothing_behind(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let workspaces = tempfile::tempdir().unwrap();
    let files = build_file_service(workspaces.path());
    let admin = create_user(&db).await;
    let project = create_project(&db, admin, "Q3").await;
    let write = authorize_write(&db, &files, admin, project).await.unwrap();
    let read = authorize_read(&db, &files, admin, project).await.unwrap();

    let too_large = vec![b'x'; MAX_UPLOAD_BYTES as usize + 1];
    assert!(matches!(
        files
            .upload(&write, parse("big.bin"), Body::from(too_large), false)
            .await,
        Err(UploadFileError::Workspace(ProjectWorkspaceError::TooLarge))
    ));
    assert_eq!(list_names(&files, &read, None).await, Vec::<String>::new());
    let staging = workspaces.path().join(project.to_string()).join("staging");
    assert_eq!(std::fs::read_dir(staging).unwrap().count(), 0);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn what_the_agent_leaves_in_the_workspace_cannot_lead_outside_it(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let workspaces = tempfile::tempdir().unwrap();
    let host = tempfile::tempdir().unwrap();
    std::fs::write(host.path().join("secret.txt"), "host secret").unwrap();
    let files = build_file_service(workspaces.path());
    let admin = create_user(&db).await;
    let project = create_project(&db, admin, "Q3").await;
    let write = authorize_write(&db, &files, admin, project).await.unwrap();
    let read = authorize_read(&db, &files, admin, project).await.unwrap();
    files.list(&read, None).await.unwrap();

    let agent_dir = locate_files_dir(workspaces.path(), project);
    symlink(host.path(), agent_dir.join("escape")).unwrap();
    symlink("../../..", agent_dir.join("climb")).unwrap();
    std::fs::create_dir_all(agent_dir.join("runs/42")).unwrap();
    std::fs::write(agent_dir.join("runs/42/out.txt"), "result").unwrap();
    symlink("runs/42", agent_dir.join("latest")).unwrap();
    std::fs::create_dir(agent_dir.join("cache")).unwrap();
    symlink(host.path(), agent_dir.join("cache/host")).unwrap();
    let mkfifo = std::process::Command::new("mkfifo")
        .arg(agent_dir.join("pipe"))
        .status()
        .unwrap();
    assert!(mkfifo.success());

    for path in ["escape/secret.txt", "climb/secret.txt"] {
        assert!(
            matches!(
                files.download(&read, parse(path)).await,
                Err(DownloadFileError::Workspace(ProjectWorkspaceError::NotFound))
            ),
            "{path}"
        );
    }
    assert!(matches!(
        files.list(&read, Some(parse("escape"))).await,
        Err(ListFilesError::Workspace(ProjectWorkspaceError::NotFound))
    ));
    files
        .upload(&write, parse("notes.txt"), Body::from("mine"), false)
        .await
        .unwrap();
    assert!(
        files
            .move_entry(&write, parse("notes.txt"), parse("escape/notes.txt"))
            .await
            .is_err()
    );
    assert!(!host.path().join("notes.txt").exists());

    assert_eq!(read_download(&files, &read, "latest/out.txt").await, "result");
    let pipe = tokio::time::timeout(Duration::from_secs(5), files.download(&read, parse("pipe")))
        .await
        .expect("opening a FIFO must not wait for a writer");
    assert!(matches!(
        pipe,
        Err(DownloadFileError::Workspace(ProjectWorkspaceError::NotAFile))
    ));

    files.remove(&write, parse("cache")).await.unwrap();
    files.remove(&write, parse("escape")).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(host.path().join("secret.txt")).unwrap(),
        "host secret"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn hidden_entries_the_agent_keeps_stay_out_of_listings(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let workspaces = tempfile::tempdir().unwrap();
    let files = build_file_service(workspaces.path());
    let admin = create_user(&db).await;
    let project = create_project(&db, admin, "Q3").await;
    let read = authorize_read(&db, &files, admin, project).await.unwrap();
    files.list(&read, None).await.unwrap();
    let agent_dir = locate_files_dir(workspaces.path(), project);
    std::fs::create_dir_all(agent_dir.join(".harness/esg-dd/run-1")).unwrap();
    std::fs::write(agent_dir.join(".harness/esg-dd/run-1/log.jsonl"), "{}").unwrap();
    std::fs::create_dir_all(agent_dir.join("outputs/.cache")).unwrap();
    std::fs::write(agent_dir.join("outputs/report.docx"), "report").unwrap();

    assert_eq!(list_names(&files, &read, None).await, ["outputs"]);
    assert_eq!(
        list_names(&files, &read, Some("outputs")).await,
        ["outputs/report.docx"]
    );
}
