use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// The HTTP error contract. Use-case errors map into this with an exhaustive
/// `match` in each module's infrastructure. Bodies carry only a stable `code`
/// the client maps to localized copy; internal details go to the log.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("bad request: {code}")]
    BadRequest { code: &'static str },
    #[error("unauthorized")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    /// Also returned for resources the actor may not access.
    #[error("not found")]
    NotFound,
    /// The request clashes with the current state: a stale version, a taken name.
    #[error("conflict: {code}")]
    Conflict { code: &'static str },
    #[error("payload too large: {code}")]
    PayloadTooLarge { code: &'static str },
    #[error("not implemented")]
    NotImplemented,
    /// A dependency we call (Kratos) is unreachable or answered unexpectedly.
    #[error("upstream unavailable")]
    BadGateway,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
}

impl ApiError {
    fn resolve_status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::BadRequest { code } => (StatusCode::BAD_REQUEST, code),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict { code } => (StatusCode::CONFLICT, code),
            Self::PayloadTooLarge { code } => (StatusCode::PAYLOAD_TOO_LARGE, code),
            Self::NotImplemented => (StatusCode::NOT_IMPLEMENTED, "not_implemented"),
            Self::BadGateway => (StatusCode::BAD_GATEWAY, "upstream_unavailable"),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl From<shared_application::DbError> for ApiError {
    fn from(err: shared_application::DbError) -> Self {
        Self::Internal(err.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let Self::Internal(err) = &self {
            tracing::error!(error = ?err, "internal error");
        }
        let (status, code) = self.resolve_status_and_code();
        (status, Json(ErrorBody { code })).into_response()
    }
}
