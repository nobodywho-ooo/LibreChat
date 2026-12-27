-- The harness process authenticates with a token whose SHA-256 is kept here (pgcrypto).
-- Runs that existed before get a random hash, so no token opens them.
ALTER TABLE harness_runs ADD COLUMN token_hash bytea;
UPDATE harness_runs SET token_hash = digest(gen_random_bytes(32), 'sha256');
ALTER TABLE harness_runs ALTER COLUMN token_hash SET NOT NULL;
