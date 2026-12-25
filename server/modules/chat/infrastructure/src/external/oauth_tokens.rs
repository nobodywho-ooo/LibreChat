use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Deserialize;
use shared_application::{Db, DbError};
use shared_domain::{Actor, UserId};
use shared_infrastructure::OAuthClientConfig;
use tokio::sync::OnceCell;
use uuid::Uuid;

const EXPIRY_MARGIN: Duration = Duration::from_secs(120);
const MICROSOFT_CONSENT_REQUIRED: i64 = 65001;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, sqlx::Type)]
#[sqlx(type_name = "oauth_provider", rename_all = "snake_case")]
pub enum OAuthProvider {
    Microsoft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenRejection {
    NotConnected,
    ConsentMissing,
}

#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("token rejected: {0:?}")]
    Rejected(TokenRejection),
    #[error("{0}")]
    Failed(String),
}

#[derive(Clone)]
pub struct OAuthTokens {
    http: reqwest::Client,
    db: Db,
    token_key: Arc<str>,
    kratos_admin_url: Arc<str>,
    clients: HashMap<OAuthProvider, Arc<OAuthClient>>,
    access_tokens: Arc<Mutex<HashMap<(UserId, OAuthProvider), CachedToken>>>,
}

struct OAuthClient {
    config: OAuthClientConfig,
    refresh_scope: Option<String>,
    token_endpoint: OnceCell<String>,
}

struct CachedToken {
    value: String,
    expires_at: Instant,
}

#[derive(Deserialize)]
struct Discovery {
    token_endpoint: String,
}

#[derive(Deserialize)]
struct Grant {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

#[derive(Deserialize)]
struct GrantError {
    #[serde(default)]
    error: String,
    // Microsoft's extension: the AADSTS codes behind the standard error.
    #[serde(default)]
    error_codes: Vec<i64>,
}

enum Redeemed {
    Granted { grant: Grant, refresh_token: String },
    Rejected(TokenRejection),
}

#[derive(Deserialize)]
struct KratosIdentity {
    credentials: Option<KratosCredentials>,
}

#[derive(Deserialize)]
struct KratosCredentials {
    oidc: Option<KratosOidc>,
}

#[derive(Deserialize)]
struct KratosOidc {
    config: KratosOidcConfig,
}

#[derive(Deserialize)]
struct KratosOidcConfig {
    #[serde(default)]
    providers: Vec<KratosOidcProvider>,
}

#[derive(Deserialize)]
struct KratosOidcProvider {
    provider: String,
    #[serde(default)]
    initial_refresh_token: String,
}

impl OAuthProvider {
    fn as_kratos_id(self) -> &'static str {
        match self {
            Self::Microsoft => "microsoft",
        }
    }

    fn to_rejection(self, error: &GrantError) -> Option<TokenRejection> {
        let specific = match self {
            Self::Microsoft => error
                .error_codes
                .contains(&MICROSOFT_CONSENT_REQUIRED)
                .then_some(TokenRejection::ConsentMissing),
        };
        specific.or(match error.error.as_str() {
            "invalid_scope" | "consent_required" => Some(TokenRejection::ConsentMissing),
            "invalid_grant" | "interaction_required" | "login_required" => Some(TokenRejection::NotConnected),
            _ => None,
        })
    }
}

impl OAuthTokens {
    pub fn new(db: Db, token_key: &str, kratos_admin_url: &str) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()?,
            db,
            token_key: token_key.into(),
            kratos_admin_url: kratos_admin_url.trim_end_matches('/').into(),
            clients: HashMap::new(),
            access_tokens: Arc::default(),
        })
    }

    pub fn register(
        mut self,
        provider: OAuthProvider,
        config: OAuthClientConfig,
        refresh_scope: Option<&str>,
    ) -> Self {
        let client = OAuthClient {
            config,
            refresh_scope: refresh_scope.map(str::to_owned),
            token_endpoint: OnceCell::new(),
        };
        self.clients.insert(provider, Arc::new(client));
        self
    }

    pub async fn check_connected(&self, user: UserId, provider: OAuthProvider) -> Result<bool, TokenError> {
        if self.find_cached(user, provider).is_some()
            || self.load_refresh_token(user, provider).await?.is_some()
        {
            return Ok(true);
        }
        Ok(self.fetch_kratos_refresh_token(user, provider).await?.is_some())
    }

    pub async fn fetch_access_token(
        &self,
        user: UserId,
        provider: OAuthProvider,
    ) -> Result<String, TokenError> {
        if let Some(token) = self.find_cached(user, provider) {
            return Ok(token);
        }
        let stored = self.load_refresh_token(user, provider).await?;
        let mut redeemed = match &stored {
            Some(token) => self.redeem(provider, token).await?,
            None => Redeemed::Rejected(TokenRejection::NotConnected),
        };
        // A newer sign-in may have replaced a revoked or expired token in Kratos.
        if let Redeemed::Rejected(_) = redeemed
            && let Some(token) = self.fetch_kratos_refresh_token(user, provider).await?
            && stored.as_ref() != Some(&token)
        {
            redeemed = self.redeem(provider, &token).await?;
        }
        let (grant, refresh_token) = match redeemed {
            Redeemed::Granted { grant, refresh_token } => (grant, refresh_token),
            Redeemed::Rejected(rejection) => return Err(TokenError::Rejected(rejection)),
        };
        if stored.as_ref() != Some(&refresh_token) {
            self.save_refresh_token(user, provider, &refresh_token).await?;
        }
        let expires_at = Instant::now() + Duration::from_secs(grant.expires_in).saturating_sub(EXPIRY_MARGIN);
        self.lock_cache().insert(
            (user, provider),
            CachedToken {
                value: grant.access_token.clone(),
                expires_at,
            },
        );
        Ok(grant.access_token)
    }

    pub fn forget_access_token(&self, user: UserId, provider: OAuthProvider) {
        self.lock_cache().remove(&(user, provider));
    }

    fn find_cached(&self, user: UserId, provider: OAuthProvider) -> Option<String> {
        self.lock_cache()
            .get(&(user, provider))
            .filter(|token| token.expires_at > Instant::now())
            .map(|token| token.value.clone())
    }

    fn lock_cache(&self) -> MutexGuard<'_, HashMap<(UserId, OAuthProvider), CachedToken>> {
        self.access_tokens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn find_client(&self, provider: OAuthProvider) -> Result<&OAuthClient, TokenError> {
        self.clients
            .get(&provider)
            .map(Arc::as_ref)
            .ok_or_else(|| TokenError::Failed(format!("{provider:?} is not configured")))
    }

    async fn fetch_token_endpoint<'a>(&self, client: &'a OAuthClient) -> Result<&'a str, TokenError> {
        client
            .token_endpoint
            .get_or_try_init(|| async {
                let url = format!(
                    "{}/.well-known/openid-configuration",
                    client.config.issuer_url.trim_end_matches('/')
                );
                let response = self.http.get(url).send().await.map_err(Self::to_failure)?;
                if !response.status().is_success() {
                    return Err(TokenError::Failed(format!(
                        "openid discovery answered {}",
                        response.status()
                    )));
                }
                let discovery: Discovery = response.json().await.map_err(Self::to_failure)?;
                Ok(discovery.token_endpoint)
            })
            .await
            .map(String::as_str)
    }

    async fn redeem(&self, provider: OAuthProvider, refresh_token: &str) -> Result<Redeemed, TokenError> {
        let client = self.find_client(provider)?;
        let endpoint = self.fetch_token_endpoint(client).await?;
        let mut form = vec![
            ("grant_type", "refresh_token"),
            ("client_id", client.config.client_id.as_str()),
            ("client_secret", client.config.client_secret.as_str()),
            ("refresh_token", refresh_token),
        ];
        if let Some(scope) = &client.refresh_scope {
            form.push(("scope", scope));
        }
        let response = self
            .http
            .post(endpoint)
            .form(&form)
            .send()
            .await
            .map_err(Self::to_failure)?;
        let status = response.status();
        if status.is_success() {
            let grant: Grant = response.json().await.map_err(Self::to_failure)?;
            // Providers that do not rotate refresh tokens leave it out; the used one stays valid.
            let refresh_token = grant
                .refresh_token
                .clone()
                .unwrap_or_else(|| refresh_token.to_owned());
            return Ok(Redeemed::Granted { grant, refresh_token });
        }
        let error: GrantError = response.json().await.map_err(Self::to_failure)?;
        match provider.to_rejection(&error) {
            Some(rejection) => Ok(Redeemed::Rejected(rejection)),
            None => Err(TokenError::Failed(format!(
                "{provider:?} token endpoint answered {status}: {} {:?}",
                error.error, error.error_codes
            ))),
        }
    }

    async fn fetch_kratos_refresh_token(
        &self,
        user: UserId,
        provider: OAuthProvider,
    ) -> Result<Option<String>, TokenError> {
        let Some(identity) = self.find_identity(user).await? else {
            return Ok(None);
        };
        let response = self
            .http
            .get(format!("{}/admin/identities/{identity}", self.kratos_admin_url))
            .query(&[("include_credential", "oidc")])
            .send()
            .await
            .map_err(Self::to_failure)?;
        if !response.status().is_success() {
            return Err(TokenError::Failed(format!(
                "kratos admin answered {}",
                response.status()
            )));
        }
        let identity: KratosIdentity = response.json().await.map_err(Self::to_failure)?;
        Ok(identity
            .credentials
            .and_then(|credentials| credentials.oidc)
            .into_iter()
            .flat_map(|oidc| oidc.config.providers)
            .find(|found| {
                found.provider == provider.as_kratos_id() && !found.initial_refresh_token.is_empty()
            })
            .map(|found| found.initial_refresh_token))
    }

    async fn find_identity(&self, user: UserId) -> Result<Option<Uuid>, TokenError> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_failure)?;
        let identity = sqlx::query_scalar!("SELECT identity_id FROM users WHERE id = $1", user.0)
            .fetch_optional(tx.conn())
            .await
            .map_err(|err| Self::to_failure(DbError::from(err)))?;
        tx.commit(identity)
            .await
            .map_err(Self::to_failure)
            .map(|c| c.into_inner())
    }

    async fn load_refresh_token(
        &self,
        user: UserId,
        provider: OAuthProvider,
    ) -> Result<Option<String>, TokenError> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_failure)?;
        let token = sqlx::query_scalar!(
            r#"SELECT pgp_sym_decrypt(refresh_token, $3) AS "token!" FROM oauth_tokens
               WHERE user_id = $1 AND provider = $2"#,
            user.0,
            provider as OAuthProvider,
            &*self.token_key,
        )
        .fetch_optional(tx.conn())
        .await
        .map_err(|err| Self::to_failure(DbError::from(err)))?;
        tx.commit(token)
            .await
            .map_err(Self::to_failure)
            .map(|c| c.into_inner())
    }

    async fn save_refresh_token(
        &self,
        user: UserId,
        provider: OAuthProvider,
        refresh_token: &str,
    ) -> Result<(), TokenError> {
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_failure)?;
        sqlx::query!(
            "INSERT INTO oauth_tokens (user_id, provider, refresh_token) VALUES ($1, $2, pgp_sym_encrypt($3, $4))
             ON CONFLICT (user_id, provider) DO UPDATE SET refresh_token = EXCLUDED.refresh_token",
            user.0,
            provider as OAuthProvider,
            refresh_token,
            &*self.token_key,
        )
        .execute(tx.conn())
        .await
        .map_err(|err| Self::to_failure(DbError::from(err)))?;
        tx.commit(())
            .await
            .map_err(Self::to_failure)
            .map(|c| c.into_inner())
    }

    fn to_failure(err: impl std::fmt::Display) -> TokenError {
        TokenError::Failed(err.to_string())
    }
}
