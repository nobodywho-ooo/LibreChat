//! `/api/identity/*` → Kratos public API. Only allowlisted flows pass, so a
//! Kratos feature is reachable from outside only once we list it here.
//! Registration is deliberately absent: accounts are invite-only.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRef, State};
use axum::http::{HeaderMap, HeaderName, Method, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;

use super::KratosClient;
use crate::ApiError;

const MAX_BODY: usize = 64 * 1024;

const REQUEST_HEADERS: [HeaderName; 8] = [
    header::ACCEPT,
    header::ACCEPT_LANGUAGE,
    header::AUTHORIZATION,
    header::CONTENT_TYPE,
    header::COOKIE,
    header::USER_AGENT,
    HeaderName::from_static("x-session-token"),
    HeaderName::from_static("x-request-id"),
];

const RESPONSE_HEADERS: [HeaderName; 4] = [
    header::CACHE_CONTROL,
    header::CONTENT_TYPE,
    header::LOCATION,
    header::SET_COOKIE,
];

const OIDC_CALLBACK: &str = "/self-service/methods/oidc/callback/";

pub struct KratosProxy;

impl KratosProxy {
    fn is_allowed(method: &Method, path: &str) -> bool {
        if (*method == Method::GET || *method == Method::POST) && Self::is_oidc_callback(path) {
            return true;
        }
        match *method {
            Method::GET => matches!(
                path,
                "/self-service/login/browser"
                    | "/self-service/login/api"
                    | "/self-service/login/flows"
                    | "/self-service/logout/browser"
                    | "/self-service/logout"
                    | "/self-service/errors"
                    | "/sessions/whoami"
            ),
            Method::POST => path == "/self-service/login",
            Method::DELETE => path == "/self-service/logout/api",
            _ => false,
        }
    }

    fn is_oidc_callback(path: &str) -> bool {
        path.strip_prefix(OIDC_CALLBACK).is_some_and(|provider| {
            !provider.is_empty()
                && provider
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
    }

    pub fn build_router<S>() -> Router<S>
    where
        KratosClient: FromRef<S>,
        S: Clone + Send + Sync + 'static,
    {
        Router::new()
            .route("/{*path}", any(Self::forward_request))
            .layer(DefaultBodyLimit::max(MAX_BODY))
    }

    async fn forward_request(
        State(kratos): State<KratosClient>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Result<Response, ApiError> {
        // Inside the nested router `uri` no longer carries the `/api/identity` prefix.
        if !Self::is_allowed(&method, uri.path()) {
            return Err(ApiError::NotFound);
        }
        let path_and_query = uri.path_and_query().map_or(uri.path(), |pq| pq.as_str());

        let mut forwarded = HeaderMap::new();
        for name in REQUEST_HEADERS {
            for value in headers.get_all(&name) {
                forwarded.append(name.clone(), value.clone());
            }
        }

        let upstream = kratos
            .forward(method, path_and_query, forwarded, body)
            .await
            .map_err(|err| {
                tracing::warn!(error = %err, "kratos proxy request failed");
                ApiError::BadGateway
            })?;

        let status = upstream.status();
        let mut response_headers = HeaderMap::new();
        for name in RESPONSE_HEADERS {
            for value in upstream.headers().get_all(&name) {
                response_headers.append(name.clone(), value.clone());
            }
        }
        let body = upstream.bytes().await.map_err(|err| {
            tracing::warn!(error = %err, "kratos proxy response failed");
            ApiError::BadGateway
        })?;

        Ok((status, response_headers, body).into_response())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_excludes_registration_and_admin() {
        assert!(KratosProxy::is_allowed(
            &Method::GET,
            "/self-service/login/browser"
        ));
        assert!(KratosProxy::is_allowed(&Method::POST, "/self-service/login"));
        assert!(!KratosProxy::is_allowed(
            &Method::GET,
            "/self-service/registration/browser"
        ));
        assert!(!KratosProxy::is_allowed(
            &Method::POST,
            "/self-service/registration"
        ));
        assert!(!KratosProxy::is_allowed(&Method::GET, "/admin/identities"));
        assert!(!KratosProxy::is_allowed(
            &Method::GET,
            "/self-service/login/../../admin/identities"
        ));
        assert!(!KratosProxy::is_allowed(&Method::PUT, "/self-service/login"));
        assert!(KratosProxy::is_allowed(
            &Method::GET,
            "/self-service/methods/oidc/callback/microsoft"
        ));
        assert!(KratosProxy::is_allowed(
            &Method::POST,
            "/self-service/methods/oidc/callback/entra-id"
        ));
        assert!(!KratosProxy::is_allowed(
            &Method::GET,
            "/self-service/methods/oidc/callback/"
        ));
        assert!(!KratosProxy::is_allowed(
            &Method::GET,
            "/self-service/methods/oidc/callback/../../admin"
        ));
    }
}
