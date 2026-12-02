-- Shared trigger for every table: the app never sets `version` or `updated_at`.
-- Each table's migration attaches it:
--   CREATE TRIGGER <table>_touch BEFORE UPDATE ON <table>
--     FOR EACH ROW EXECUTE FUNCTION touch_row();
CREATE FUNCTION touch_row() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.version    := OLD.version + 1;
    NEW.updated_at := now();
    RETURN NEW;
END;
$$;
