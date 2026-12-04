CREATE TYPE message_status AS ENUM ('complete', 'unfinished', 'error');

CREATE TABLE messages (
    id              uuid           PRIMARY KEY,
    conversation_id uuid           NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    parent_id       uuid,
    author_user_id  uuid           REFERENCES users (id) ON DELETE RESTRICT,
    content         jsonb          NOT NULL CHECK (jsonb_typeof(content) = 'array'),
    status          message_status NOT NULL,
    created_at      timestamptz    NOT NULL DEFAULT now(),
    updated_at      timestamptz    NOT NULL DEFAULT now(),
    version         bigint         NOT NULL DEFAULT 1,
    UNIQUE (conversation_id, id),
    FOREIGN KEY (conversation_id, parent_id)
        REFERENCES messages (conversation_id, id) ON DELETE CASCADE
);

CREATE INDEX messages_by_conversation ON messages (conversation_id, created_at);

CREATE TRIGGER messages_touch BEFORE UPDATE ON messages
    FOR EACH ROW EXECUTE FUNCTION touch_row();
