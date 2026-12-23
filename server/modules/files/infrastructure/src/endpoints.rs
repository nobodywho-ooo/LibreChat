use axum::body::Body;
use axum::extract::{FromRef, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use files_application::{
    AuthorizeFilesError, CreateDirectoryError, DownloadFileError, FileReadAccess, FileWriteAccess,
    ListFilesError, MeasureFoldersError, MoveEntryError, ProjectWorkspaceError, RemoveEntryError,
    UploadFileError,
};
use files_domain::WorkspacePath;
use serde::Deserialize;
use shared_application::{Committed, Db};
use shared_domain::{Actor, ProjectId};
use shared_infrastructure::{ApiError, Authenticator, CurrentActor};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::Files;
use crate::file_delivery::{BrowserMedia, ByteRange, UnsatisfiableRange};
use crate::file_json::{EntryJson, FolderSizesJson, ListingJson};

pub struct FileEndpoints;

#[derive(Deserialize)]
struct ListQuery {
    path: Option<String>,
}

#[derive(Deserialize)]
struct PathQuery {
    path: String,
}

#[derive(Deserialize)]
struct DownloadQuery {
    path: String,
    #[serde(default)]
    inline: bool,
}

#[derive(Deserialize)]
struct UploadQuery {
    path: String,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize)]
struct CreateDirectoryBody {
    path: String,
}

#[derive(Deserialize)]
struct MoveBody {
    from: String,
    to: String,
}

impl FileEndpoints {
    pub fn build_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Files: FromRef<S>,
    {
        Router::new()
            .route(
                "/projects/{id}/files",
                get(Self::list_files).delete(Self::remove_entry),
            )
            .route(
                "/projects/{id}/files/content",
                get(Self::download_file).put(Self::upload_file),
            )
            .route("/projects/{id}/files/directories", post(Self::create_directory))
            .route("/projects/{id}/files/moves", post(Self::move_entry))
            // do not merge with list_files. these two are always called together, but one is faster than the other.
            .route("/projects/{id}/files/sizes", get(Self::measure_folders))
    }

    async fn list_files(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Query(query): Query<ListQuery>,
    ) -> Result<Committed<Json<ListingJson>>, ApiError> {
        let dir = match query.path.as_deref().map(|path| path.trim_matches('/')) {
            None | Some("") => None,
            Some(path) => Some(Self::parse_path(path)?),
        };
        let access = Self::authorize_read(&db, &files, actor, id).await?.into_inner();
        let listing = files.list(&access, dir).await.map_err(|err| match err {
            ListFilesError::Workspace(err) => Self::reject_workspace_error(err),
        })?;
        let mut tx = db.read(actor).await?;
        let names = files.find_author_names(&mut tx, &listing.entries).await?;
        Ok(tx
            .commit(Json(ListingJson::from_listing(listing, &names)))
            .await?)
    }

    async fn measure_folders(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Query(query): Query<ListQuery>,
    ) -> Result<Committed<Json<FolderSizesJson>>, ApiError> {
        let dir = match query.path.as_deref().map(|path| path.trim_matches('/')) {
            None | Some("") => None,
            Some(path) => Some(Self::parse_path(path)?),
        };
        Self::authorize_read(&db, &files, actor, id)
            .await?
            .try_map(|access| async move {
                let sizes = files
                    .measure_folders(&access, dir)
                    .await
                    .map_err(|err| match err {
                        MeasureFoldersError::Workspace(err) => Self::reject_workspace_error(err),
                    })?;
                Ok(Json(FolderSizesJson::from(sizes)))
            })
            .await
    }

    async fn download_file(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Query(query): Query<DownloadQuery>,
        headers: HeaderMap,
    ) -> Result<Committed<Response>, ApiError> {
        let path = Self::parse_path(&query.path)?;
        Self::authorize_read(&db, &files, actor, id)
            .await?
            .try_map(|access| async move {
                let mut download = files.download(&access, path).await.map_err(|err| match err {
                    DownloadFileError::Workspace(err) => Self::reject_workspace_error(err),
                })?;
                let media_type = query
                    .inline
                    .then(|| BrowserMedia::find_media_type(&download.name))
                    .flatten();
                let requested = headers.get(header::RANGE).and_then(|value| value.to_str().ok());
                let range = match requested.map(|value| ByteRange::parse(value, download.len)) {
                    None => None,
                    Some(Ok(range)) => range,
                    Some(Err(UnsatisfiableRange)) => {
                        return Response::builder()
                            .status(StatusCode::RANGE_NOT_SATISFIABLE)
                            .header(header::CONTENT_RANGE, format!("bytes */{}", download.len))
                            .body(Body::empty())
                            .map_err(|err| ApiError::Internal(err.into()));
                    }
                };
                let mut response = Response::builder()
                    .header(
                        header::CONTENT_TYPE,
                        media_type.unwrap_or("application/octet-stream"),
                    )
                    .header(
                        header::CONTENT_DISPOSITION,
                        Self::format_content_disposition(
                            if media_type.is_some() {
                                "inline"
                            } else {
                                "attachment"
                            },
                            &download.name,
                        ),
                    )
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
                // Browsers refuse to show a PDF in a sandboxed document. Their PDF viewers run
                // the file's scripts, if at all, apart from our origin.
                if !media_type.is_some_and(BrowserMedia::is_pdf) {
                    response = response.header(header::CONTENT_SECURITY_POLICY, "sandbox");
                }
                let body = match range {
                    Some(range) => {
                        download
                            .file
                            .seek(std::io::SeekFrom::Start(range.start))
                            .await
                            .map_err(|err| ApiError::Internal(err.into()))?;
                        response = response
                            .status(StatusCode::PARTIAL_CONTENT)
                            .header(header::CONTENT_LENGTH, range.len())
                            .header(
                                header::CONTENT_RANGE,
                                format!("bytes {}-{}/{}", range.start, range.end, download.len),
                            );
                        Body::from_stream(ReaderStream::new(download.file.take(range.len())))
                    }
                    None => {
                        response = response.header(header::CONTENT_LENGTH, download.len);
                        Body::from_stream(ReaderStream::new(download.file))
                    }
                };
                response.body(body).map_err(|err| ApiError::Internal(err.into()))
            })
            .await
    }

    async fn upload_file(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Query(query): Query<UploadQuery>,
        body: Body,
    ) -> Result<Committed<(StatusCode, Json<EntryJson>)>, ApiError> {
        let path = Self::parse_path(&query.path)?;
        let access = Self::authorize_write(&db, &files, actor, id).await?;
        let entry = files
            .upload(&access, path, body, query.overwrite)
            .await
            .map_err(|err| match err {
                UploadFileError::Workspace(err) => Self::reject_workspace_error(err),
            })?;
        let mut tx = db.write(actor).await?;
        files.record_upload(&mut tx, &access, &entry).await?;
        let names = files.find_author_names(&mut tx, [&entry]).await?;
        Ok(tx
            .commit((StatusCode::CREATED, Json(EntryJson::from_entry(entry, &names))))
            .await?)
    }

    async fn create_directory(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Json(body): Json<CreateDirectoryBody>,
    ) -> Result<Committed<(StatusCode, Json<EntryJson>)>, ApiError> {
        let path = Self::parse_path(&body.path)?;
        let access = Self::authorize_write(&db, &files, actor, id).await?;
        let entry = files
            .create_directory(&access, path)
            .await
            .map_err(|err| match err {
                CreateDirectoryError::Workspace(err) => Self::reject_workspace_error(err),
            })?;
        let mut tx = db.read(actor).await?;
        let names = files.find_author_names(&mut tx, [&entry]).await?;
        Ok(tx
            .commit((StatusCode::CREATED, Json(EntryJson::from_entry(entry, &names))))
            .await?)
    }

    async fn move_entry(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Json(body): Json<MoveBody>,
    ) -> Result<Committed<Json<EntryJson>>, ApiError> {
        let from = Self::parse_path(&body.from)?;
        let to = Self::parse_path(&body.to)?;
        let access = Self::authorize_write(&db, &files, actor, id).await?;
        let entry = files
            .move_entry(&access, from.clone(), to.clone())
            .await
            .map_err(|err| match err {
                MoveEntryError::Workspace(err) => Self::reject_workspace_error(err),
            })?;
        let mut tx = db.write(actor).await?;
        files.record_move(&mut tx, &access, &from, &to).await?;
        let names = files.find_author_names(&mut tx, [&entry]).await?;
        Ok(tx.commit(Json(EntryJson::from_entry(entry, &names))).await?)
    }

    async fn remove_entry(
        State(db): State<Db>,
        State(files): State<Files>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Query(query): Query<PathQuery>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let path = Self::parse_path(&query.path)?;
        let access = Self::authorize_write(&db, &files, actor, id).await?;
        files
            .remove(&access, path.clone())
            .await
            .map_err(|err| match err {
                RemoveEntryError::Workspace(err) => Self::reject_workspace_error(err),
            })?;
        let mut tx = db.write(actor).await?;
        files.record_removal(&mut tx, &access, &path).await?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    async fn authorize_read(
        db: &Db,
        files: &Files,
        actor: Actor,
        id: Uuid,
    ) -> Result<Committed<FileReadAccess>, ApiError> {
        let mut tx = db.read(actor).await?;
        let access = files
            .authorize_read(&mut tx, ProjectId(id))
            .await
            .map_err(Self::reject_unauthorized)?;
        Ok(tx.commit(access).await?)
    }

    async fn authorize_write(
        db: &Db,
        files: &Files,
        actor: Actor,
        id: Uuid,
    ) -> Result<FileWriteAccess, ApiError> {
        let mut tx = db.read(actor).await?;
        let access = files
            .authorize_write(&mut tx, ProjectId(id))
            .await
            .map_err(Self::reject_unauthorized)?;
        Ok(tx.commit(access).await?.into_inner())
    }

    fn parse_path(raw: &str) -> Result<WorkspacePath, ApiError> {
        WorkspacePath::parse(raw).map_err(|_| ApiError::BadRequest { code: "invalid_path" })
    }

    fn format_content_disposition(disposition: &str, name: &str) -> String {
        let fallback: String = name
            .chars()
            .map(|c| match c {
                ' '..='~' if c != '"' && c != '\\' => c,
                _ => '_',
            })
            .collect();
        let encoded: String = name
            .bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (byte as char).to_string()
                }
                _ => format!("%{byte:02X}"),
            })
            .collect();
        format!("{disposition}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
    }

    fn reject_unauthorized(err: AuthorizeFilesError) -> ApiError {
        match err {
            AuthorizeFilesError::NotFound => ApiError::NotFound,
            AuthorizeFilesError::Forbidden => ApiError::Forbidden,
            AuthorizeFilesError::Database(err) => err.into(),
        }
    }

    fn reject_workspace_error(err: ProjectWorkspaceError) -> ApiError {
        match err {
            ProjectWorkspaceError::NotFound => ApiError::NotFound,
            ProjectWorkspaceError::AlreadyExists => ApiError::Conflict { code: "file_exists" },
            ProjectWorkspaceError::NotAFile => ApiError::Conflict { code: "not_a_file" },
            ProjectWorkspaceError::NotADirectory => ApiError::Conflict {
                code: "not_a_directory",
            },
            ProjectWorkspaceError::MissingParent => ApiError::Conflict {
                code: "parent_not_found",
            },
            ProjectWorkspaceError::InvalidMove => ApiError::Conflict { code: "invalid_move" },
            ProjectWorkspaceError::TooLarge => ApiError::PayloadTooLarge {
                code: "file_too_large",
            },
            ProjectWorkspaceError::UploadBroken(_) => ApiError::BadRequest {
                code: "upload_incomplete",
            },
            err @ ProjectWorkspaceError::Unavailable(_) => ApiError::Internal(err.into()),
        }
    }
}
