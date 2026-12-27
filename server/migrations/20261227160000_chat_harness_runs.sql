CREATE TYPE harness_run_status AS ENUM ('running', 'waiting_for_answer', 'done', 'failed');

-- One execution of a harness, started from a conversation and run in its project's sandbox.
CREATE TABLE harness_runs (
    id              uuid               PRIMARY KEY,
    conversation_id uuid               NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    project_id      uuid               NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    started_by      uuid               NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    harness         text               NOT NULL,
    inputs          jsonb              NOT NULL CHECK (jsonb_typeof(inputs) = 'object'),
    status          harness_run_status NOT NULL,
    phase           text               NOT NULL DEFAULT '',
    progress        smallint           CHECK (progress BETWEEN 0 AND 100),
    question        text,
    answer          text,
    result          jsonb,
    error           text,
    created_at      timestamptz        NOT NULL DEFAULT now(),
    updated_at      timestamptz        NOT NULL DEFAULT now(),
    version         bigint             NOT NULL DEFAULT 1,
    CHECK ((status = 'waiting_for_answer') = (question IS NOT NULL)),
    CHECK ((status = 'done') = (result IS NOT NULL)),
    CHECK ((status = 'failed') = (error IS NOT NULL))
);

CREATE INDEX harness_runs_by_conversation ON harness_runs (conversation_id);

CREATE TRIGGER harness_runs_touch BEFORE UPDATE ON harness_runs
    FOR EACH ROW EXECUTE FUNCTION touch_row();
