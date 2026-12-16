-- Chat owns which project a conversation belongs to. A deleted project's links stay
-- until chat's job deletes or archives its conversations and removes them, so they no
-- longer cascade from `projects`.
ALTER TABLE project_conversations DROP CONSTRAINT project_conversations_project_id_fkey;

INSERT INTO underway.task_queue (name) VALUES ('chat_remove_project_conversations');
