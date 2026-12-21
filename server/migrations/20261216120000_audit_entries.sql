CREATE TYPE audit_action AS ENUM (
    'project_created',
    'project_updated',
    'project_deleted',
    'project_member_added',
    'project_member_role_changed',
    'project_member_removed',
    'conversation_created',
    'conversation_renamed',
    'conversation_deleted',
    'conversation_moved'
);

-- Entries outlive what they describe, so projects and conversations are not
-- referenced; users are never deleted.
CREATE TABLE audit_entries (
    id             uuid         PRIMARY KEY,
    occurred_at    timestamptz  NOT NULL,
    actor_user_id  uuid         REFERENCES users (id) ON DELETE RESTRICT,
    action         audit_action NOT NULL,
    member_user_id uuid         REFERENCES users (id) ON DELETE RESTRICT,
    project_ids    uuid[]       NOT NULL,
    details        jsonb        NOT NULL,
    created_at     timestamptz  NOT NULL DEFAULT now(),
    updated_at     timestamptz  NOT NULL DEFAULT now(),
    version        bigint       NOT NULL DEFAULT 1,
    CHECK ((member_user_id IS NOT NULL) =
           (action IN ('project_member_added', 'project_member_role_changed', 'project_member_removed')))
);

CREATE INDEX audit_entries_by_project ON audit_entries USING gin (project_ids);

CREATE TRIGGER audit_entries_touch BEFORE UPDATE ON audit_entries
    FOR EACH ROW EXECUTE FUNCTION touch_row();

INSERT INTO underway.task_queue (name) VALUES ('audit_record_entry');
