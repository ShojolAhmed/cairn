CREATE TRIGGER clear_removed_models AFTER UPDATE OF models_json ON providers
BEGIN
    UPDATE conversations SET override_provider=NULL, override_model=NULL
    WHERE override_provider=new.id
      AND NOT EXISTS (SELECT 1 FROM json_each(new.models_json) WHERE value=override_model);
END;
