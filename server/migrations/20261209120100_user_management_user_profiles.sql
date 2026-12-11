-- A copy of the Kratos traits, refreshed from the session whenever it differs.
-- Existing users get theirs on their next request.
ALTER TABLE users
    ADD COLUMN email text NOT NULL DEFAULT '',
    ADD COLUMN name  text NOT NULL DEFAULT '';

ALTER TABLE users
    ALTER COLUMN email DROP DEFAULT,
    ALTER COLUMN name  DROP DEFAULT;
