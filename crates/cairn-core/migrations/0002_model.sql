ALTER TABLE conversations ADD COLUMN override_provider TEXT REFERENCES providers(id) ON DELETE SET NULL;
ALTER TABLE conversations ADD COLUMN override_model TEXT;
