CREATE TYPE harness_message_kind AS ENUM ('step', 'question', 'answer', 'finished', 'failed', 'cancelled');

-- A run's thread in its conversation: the steps it reports, its questions and their answers,
-- and how it ended.
CREATE TABLE harness_run_messages (
    id         uuid                 PRIMARY KEY,
    run_id     uuid                 NOT NULL REFERENCES harness_runs (id) ON DELETE CASCADE,
    kind       harness_message_kind NOT NULL,
    text       text                 NOT NULL,
    author     uuid                 REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz          NOT NULL DEFAULT now(),
    updated_at timestamptz          NOT NULL DEFAULT now(),
    version    bigint               NOT NULL DEFAULT 1,
    CHECK (author IS NULL OR kind IN ('answer', 'cancelled'))
);

CREATE INDEX harness_run_messages_by_run ON harness_run_messages (run_id, created_at, id);

CREATE TRIGGER harness_run_messages_touch BEFORE UPDATE ON harness_run_messages
    FOR EACH ROW EXECUTE FUNCTION touch_row();
