-- Only what users do in the file browser; the agent's own writes are not logged.
ALTER TYPE audit_action ADD VALUE 'project_file_uploaded';
ALTER TYPE audit_action ADD VALUE 'project_file_moved';
ALTER TYPE audit_action ADD VALUE 'project_file_removed';
