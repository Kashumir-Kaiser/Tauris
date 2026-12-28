-- Search pending imports without scanning or returning private note arguments.
-- Keep the index only until the desktop acknowledges the operation.
ALTER TABLE operations ADD COLUMN entity_index TEXT;
CREATE TRIGGER clear_entity_index AFTER UPDATE OF args ON operations
WHEN NEW.args IS NULL AND NEW.entity_index IS NOT NULL
BEGIN
  UPDATE operations SET entity_index = NULL WHERE seq = NEW.seq;
END;
