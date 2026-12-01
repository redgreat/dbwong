-- V0003 为执行事件补充摘要，记录 Excel 导入导出等操作的行数与结果。
ALTER TABLE admin_events ADD COLUMN summary text;
COMMENT ON COLUMN admin_events.summary IS '执行摘要，如导入行数、导出范围和截断标记';
UPDATE app_settings SET schema_version=3 WHERE singleton AND NOT deleted AND schema_version=2;
