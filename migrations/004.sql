-- V0004 为查询历史补充行数与耗时，供客户端展示“返回 N 行 · X ms”。
ALTER TABLE query_histories ADD COLUMN row_count integer;
ALTER TABLE query_histories ADD COLUMN elapsed_ms integer;
COMMENT ON COLUMN query_histories.row_count IS '查询返回或影响的行数';
COMMENT ON COLUMN query_histories.elapsed_ms IS '执行耗时（毫秒）';
UPDATE app_settings SET schema_version=4 WHERE singleton AND NOT deleted AND schema_version=3;
