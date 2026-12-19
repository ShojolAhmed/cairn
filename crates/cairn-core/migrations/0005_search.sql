CREATE VIRTUAL TABLE history_fts USING fts5(conversation_id UNINDEXED, body, tokenize='unicode61 remove_diacritics 2');
INSERT INTO history_fts(rowid,conversation_id,body) SELECT -x.rowid,x.id,x.title || ' ' || x.tags FROM conversations AS x;
CREATE TRIGGER conversations_fts_INSERT AFTER INSERT  ON conversations BEGIN
  INSERT INTO history_fts(rowid,conversation_id,body) VALUES (-new.rowid,new.id,new.title || ' ' || new.tags);
END;
CREATE TRIGGER conversations_fts_UPDATE AFTER UPDATE OF title,tags ON conversations BEGIN
  DELETE FROM history_fts WHERE rowid=-old.rowid;
  INSERT INTO history_fts(rowid,conversation_id,body) VALUES (-new.rowid,new.id,new.title || ' ' || new.tags);
END;
CREATE TRIGGER conversations_fts_DELETE AFTER DELETE  ON conversations BEGIN
  DELETE FROM history_fts WHERE rowid=-old.rowid;
END;
INSERT INTO history_fts(rowid,conversation_id,body) SELECT x.rowid,x.conversation_id,x.content || ' ' || coalesce(x.model_id,'') || ' ' || coalesce(x.provider_id,'') || ' ' ||
 coalesce((SELECT group_concat(json_extract(value,'$.name') || ' ' || coalesce(json_extract(value,'$.text'),''),' ') FROM json_each(x.attachments)),'') FROM messages AS x;
CREATE TRIGGER messages_fts_INSERT AFTER INSERT  ON messages BEGIN
  INSERT INTO history_fts(rowid,conversation_id,body) VALUES (new.rowid,new.conversation_id,new.content || ' ' || coalesce(new.model_id,'') || ' ' || coalesce(new.provider_id,'') || ' ' ||
 coalesce((SELECT group_concat(json_extract(value,'$.name') || ' ' || coalesce(json_extract(value,'$.text'),''),' ') FROM json_each(new.attachments)),''));
END;
CREATE TRIGGER messages_fts_UPDATE AFTER UPDATE OF content,attachments,model_id,provider_id ON messages BEGIN
  DELETE FROM history_fts WHERE rowid=old.rowid;
  INSERT INTO history_fts(rowid,conversation_id,body) VALUES (new.rowid,new.conversation_id,new.content || ' ' || coalesce(new.model_id,'') || ' ' || coalesce(new.provider_id,'') || ' ' ||
 coalesce((SELECT group_concat(json_extract(value,'$.name') || ' ' || coalesce(json_extract(value,'$.text'),''),' ') FROM json_each(new.attachments)),''));
END;
CREATE TRIGGER messages_fts_DELETE AFTER DELETE  ON messages BEGIN
  DELETE FROM history_fts WHERE rowid=old.rowid;
END;

