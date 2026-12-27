-- The tools a run may call, copied from its skill's allowed-tools when it starts, so a
-- skill edited mid-run does not change what the run may do.
ALTER TABLE harness_runs ADD COLUMN allowed_tools text[] NOT NULL DEFAULT '{}';

CREATE TYPE harness_call_kind AS ENUM ('llm', 'tool');

-- Every model call and tool call a harness makes through the api, for its history.
CREATE TABLE harness_run_calls (
    id          uuid              PRIMARY KEY,
    run_id      uuid              NOT NULL REFERENCES harness_runs (id) ON DELETE CASCADE,
    kind        harness_call_kind NOT NULL,
    name        text              NOT NULL,
    input       jsonb             NOT NULL,
    output      jsonb,
    error       text,
    started_at  timestamptz       NOT NULL,
    finished_at timestamptz       NOT NULL,
    created_at  timestamptz       NOT NULL DEFAULT now(),
    updated_at  timestamptz       NOT NULL DEFAULT now(),
    version     bigint            NOT NULL DEFAULT 1,
    CHECK ((output IS NULL) <> (error IS NULL)),
    CHECK (finished_at >= started_at)
);

CREATE INDEX harness_run_calls_by_run ON harness_run_calls (run_id, started_at);

CREATE TRIGGER harness_run_calls_touch BEFORE UPDATE ON harness_run_calls
    FOR EACH ROW EXECUTE FUNCTION touch_row();
