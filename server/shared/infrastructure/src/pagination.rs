use axum::extract::{FromRequestParts, Query};
use axum::http::request::Parts;
use chrono::DateTime;
use serde::Deserialize;
use shared_application::{PageCursor, PageRequest};

use crate::ApiError;

const DEFAULT_PAGE_SIZE: u32 = 25;
const MAX_PAGE_SIZE: u32 = 100;

pub struct PageQuery(pub PageRequest);

#[derive(Deserialize)]
struct RawPageQuery {
    cursor: Option<String>,
    limit: Option<u32>,
}

impl<S: Send + Sync> FromRequestParts<S> for PageQuery {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(raw) = Query::<RawPageQuery>::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::BadRequest { code: "invalid_page" })?;
        Ok(Self(PageRequest {
            after: raw.cursor.as_deref().map(PageToken::decode).transpose()?,
            size: raw.limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE),
        }))
    }
}

pub struct PageToken;

impl PageToken {
    pub fn encode(cursor: PageCursor) -> String {
        format!("{}_{}", cursor.at.timestamp_micros(), cursor.id)
    }

    fn decode(raw: &str) -> Result<PageCursor, ApiError> {
        let invalid = || ApiError::BadRequest {
            code: "invalid_cursor",
        };
        let (micros, id) = raw.split_once('_').ok_or_else(invalid)?;
        let micros: i64 = micros.parse().map_err(|_| invalid())?;
        Ok(PageCursor {
            at: DateTime::from_timestamp_micros(micros).ok_or_else(invalid)?,
            id: id.parse().map_err(|_| invalid())?,
        })
    }
}
