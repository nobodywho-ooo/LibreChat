-- The job queue schema of underway 0.2.0: its migrations 0-5 squashed into their end
-- state, so that `migrate` and #[sqlx::test] create it together with ours. When
-- upgrading underway, port its new migrations here by hand and never call
-- `underway::run_migrations`. The tables are underway's own, so they follow its
-- conventions instead of ours (no `version`, no `touch_row()`).
CREATE SCHEMA underway;

CREATE TABLE underway.task_queue (
    name       text                     NOT NULL,
    dlq_name   text,
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    updated_at timestamp with time zone NOT NULL DEFAULT now(),
    PRIMARY KEY (name),
    FOREIGN KEY (dlq_name) REFERENCES underway.task_queue (name)
);

CREATE TABLE underway.task_schedule (
    task_queue_name text                     REFERENCES underway.task_queue ON DELETE CASCADE,
    schedule        text                     NOT NULL,
    timezone        text                     NOT NULL,
    input           jsonb                    NOT NULL,
    created_at      timestamp with time zone NOT NULL DEFAULT now(),
    updated_at      timestamp with time zone NOT NULL DEFAULT now(),
    PRIMARY KEY (task_queue_name)
);

CREATE TYPE underway.task_state AS ENUM ('pending', 'in_progress', 'succeeded', 'cancelled', 'failed');

CREATE TYPE underway.task_retry_policy AS (
    max_attempts        int,
    initial_interval_ms int,
    max_interval_ms     int,
    backoff_coefficient float
);

CREATE TABLE underway.task (
    id                uuid                       NOT NULL,
    task_queue_name   text                       NOT NULL,
    input             jsonb                      NOT NULL,
    state             underway.task_state        NOT NULL DEFAULT 'pending',
    timeout           interval                   NOT NULL DEFAULT interval '15 minutes',
    ttl               interval                   NOT NULL DEFAULT interval '14 days',
    delay             interval                   NOT NULL DEFAULT interval '0',
    concurrency_key   text,
    priority          integer                    NOT NULL DEFAULT 0,
    created_at        timestamp with time zone   NOT NULL DEFAULT now(),
    updated_at        timestamp with time zone   NOT NULL DEFAULT now(),
    retry_policy      underway.task_retry_policy NOT NULL
        DEFAULT row(5, 1000, 60000, 2.0)::underway.task_retry_policy,
    completed_at      timestamp with time zone,
    last_attempt_at   timestamp with time zone,
    heartbeat         interval                   NOT NULL DEFAULT interval '30 seconds',
    last_heartbeat_at timestamp with time zone,
    CONSTRAINT task_pkey PRIMARY KEY (task_queue_name, id),
    FOREIGN KEY (task_queue_name) REFERENCES underway.task_queue (name)
);

CREATE UNIQUE INDEX idx_task_concurrency_key_unique
    ON underway.task (task_queue_name, concurrency_key)
    WHERE concurrency_key IS NOT NULL AND state IN ('pending', 'in_progress');

CREATE TABLE underway.task_attempt (
    task_id         uuid                     NOT NULL,
    task_queue_name text                     NOT NULL,
    attempt_number  integer                  NOT NULL,
    state           underway.task_state      NOT NULL DEFAULT 'in_progress',
    error_message   text,
    started_at      timestamp with time zone NOT NULL DEFAULT now(),
    updated_at      timestamp with time zone NOT NULL DEFAULT now(),
    completed_at    timestamp with time zone,
    CONSTRAINT task_attempt_pkey PRIMARY KEY (task_queue_name, task_id, attempt_number),
    CONSTRAINT task_attempt_task_queue_name_task_id_fkey FOREIGN KEY (task_queue_name, task_id)
        REFERENCES underway.task (task_queue_name, id) ON DELETE CASCADE
);

CREATE FUNCTION underway.task_change_notify() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.state = 'pending') THEN
        PERFORM pg_notify('task_change', json_build_object('task_queue_name', NEW.task_queue_name)::text);
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER task_changed AFTER INSERT OR UPDATE ON underway.task
    FOR EACH ROW EXECUTE PROCEDURE underway.task_change_notify();
