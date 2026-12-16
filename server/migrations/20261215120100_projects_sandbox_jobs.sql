-- Keeps each project's sandbox container in line with the project: running while it
-- exists, removed once it is deleted. Registered here so that the API can enqueue
-- before a worker has started.
INSERT INTO underway.task_queue (name) VALUES ('projects_sync_sandbox');
