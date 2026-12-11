CREATE TYPE project_role AS ENUM ('admin', 'member', 'guest');

CREATE TABLE projects (
    id                 uuid        PRIMARY KEY,
    created_by_user_id uuid        NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    name               text        NOT NULL,
    description        text        NOT NULL DEFAULT '',
    instructions       text        NOT NULL DEFAULT '',
    archived_at        timestamptz,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    version            bigint      NOT NULL DEFAULT 1
);

-- Names are unique across the deployment, ignoring case, archived projects included.
CREATE UNIQUE INDEX projects_name_unique ON projects (lower(name));

CREATE TRIGGER projects_touch BEFORE UPDATE ON projects
    FOR EACH ROW EXECUTE FUNCTION touch_row();

CREATE TABLE project_members (
    project_id uuid         NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    user_id    uuid         NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    role       project_role NOT NULL,
    created_at timestamptz  NOT NULL DEFAULT now(),
    updated_at timestamptz  NOT NULL DEFAULT now(),
    version    bigint       NOT NULL DEFAULT 1,
    PRIMARY KEY (project_id, user_id)
);

CREATE INDEX project_members_by_user ON project_members (user_id, project_id);

CREATE TRIGGER project_members_touch BEFORE UPDATE ON project_members
    FOR EACH ROW EXECUTE FUNCTION touch_row();

-- At most one project per conversation; a conversation outside any project has no row.
-- Deleting a project drops only the links, so its conversations survive.
CREATE TABLE project_conversations (
    conversation_id uuid        PRIMARY KEY REFERENCES conversations (id) ON DELETE CASCADE,
    project_id      uuid        NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    version         bigint      NOT NULL DEFAULT 1
);

CREATE INDEX project_conversations_by_project ON project_conversations (project_id, conversation_id);

CREATE TRIGGER project_conversations_touch BEFORE UPDATE ON project_conversations
    FOR EACH ROW EXECUTE FUNCTION touch_row();

ALTER TABLE conversations ADD COLUMN archived_at timestamptz;
