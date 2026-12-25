-- The latest refresh token of each user per OAuth provider, encrypted with OAUTH_TOKEN_KEY.
-- Kratos keeps only the one from the first sign-in; providers that rotate refresh tokens
-- issue a new one with every use, so the newest lives here.
CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TYPE oauth_provider AS ENUM ('microsoft');

CREATE TABLE oauth_tokens (
    user_id       uuid           NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider      oauth_provider NOT NULL,
    refresh_token bytea          NOT NULL,
    created_at    timestamptz    NOT NULL DEFAULT now(),
    updated_at    timestamptz    NOT NULL DEFAULT now(),
    version       bigint         NOT NULL DEFAULT 1,
    PRIMARY KEY (user_id, provider)
);

CREATE TRIGGER oauth_tokens_touch BEFORE UPDATE ON oauth_tokens
    FOR EACH ROW EXECUTE FUNCTION touch_row();
