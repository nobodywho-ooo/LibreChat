CREATE TYPE feedback_rating AS ENUM ('thumbs_up', 'thumbs_down');

CREATE TYPE feedback_tag AS ENUM (
    'not_matched',
    'inaccurate',
    'bad_style',
    'missing_image',
    'unjustified_refusal',
    'not_helpful',
    'other',
    'accurate_reliable',
    'creative_solution',
    'clear_well_written',
    'attention_to_detail'
);

-- One rating per user per message; participants of a shared conversation rate separately.
CREATE TABLE message_feedback (
    message_id uuid            NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    user_id    uuid            NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    rating     feedback_rating NOT NULL,
    tag        feedback_tag    NOT NULL,
    comment    text            CHECK (char_length(comment) <= 1024),
    created_at timestamptz     NOT NULL DEFAULT now(),
    updated_at timestamptz     NOT NULL DEFAULT now(),
    version    bigint          NOT NULL DEFAULT 1,
    PRIMARY KEY (message_id, user_id),
    CHECK ((rating = 'thumbs_up') = (tag IN (
        'accurate_reliable', 'creative_solution', 'clear_well_written', 'attention_to_detail'
    )))
);

CREATE TRIGGER message_feedback_touch BEFORE UPDATE ON message_feedback
    FOR EACH ROW EXECUTE FUNCTION touch_row();
