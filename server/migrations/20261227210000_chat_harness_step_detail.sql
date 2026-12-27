-- What a step found, reported when it finished: shown when the user opens the step in the thread.
ALTER TABLE harness_run_messages ADD COLUMN detail text;
