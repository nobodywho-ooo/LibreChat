-- Our users, one per Kratos identity. Kratos owns credentials and traits
-- (email, name); we own the role.
CREATE TABLE users (
    id          uuid        PRIMARY KEY,
    identity_id uuid        NOT NULL UNIQUE,
    role        text        NOT NULL CHECK (role IN ('USER', 'ADMIN')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    version     bigint      NOT NULL DEFAULT 1
);

CREATE TRIGGER users_touch BEFORE UPDATE ON users
    FOR EACH ROW EXECUTE FUNCTION touch_row();
