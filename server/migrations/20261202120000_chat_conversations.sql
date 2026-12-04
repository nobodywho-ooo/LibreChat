CREATE TABLE conversations (
    id                 uuid        PRIMARY KEY,
    created_by_user_id uuid        NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    title              text,
    last_message_at    timestamptz NOT NULL DEFAULT now(),
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    version            bigint      NOT NULL DEFAULT 1
);

CREATE TRIGGER conversations_touch BEFORE UPDATE ON conversations
    FOR EACH ROW EXECUTE FUNCTION touch_row();

CREATE TABLE conversation_participants (
    conversation_id uuid        NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    user_id         uuid        NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    version         bigint      NOT NULL DEFAULT 1,
    PRIMARY KEY (conversation_id, user_id)
);

CREATE INDEX conversation_participants_by_user
    ON conversation_participants (user_id, conversation_id);

CREATE TRIGGER conversation_participants_touch BEFORE UPDATE ON conversation_participants
    FOR EACH ROW EXECUTE FUNCTION touch_row();
