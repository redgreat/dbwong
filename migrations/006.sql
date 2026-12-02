-- V0006 引入迁移历史表（Flyway 风格），由服务端启动时自动补齐缺失版本。
CREATE TABLE IF NOT EXISTS schema_migrations (
    version integer PRIMARY KEY,
    name text NOT NULL,
    applied_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP
);
COMMENT ON TABLE schema_migrations IS '迁移历史_已应用的发布脚本版本';
-- 老库升级：回填尚未记录的版本，避免与运行器已写入的行冲突。
INSERT INTO schema_migrations(version,name)
SELECT v, lpad(v::text,3,'0') || '.sql'
FROM generate_series(0, LEAST((SELECT schema_version FROM app_settings WHERE singleton AND NOT deleted), 6)) AS v
WHERE NOT EXISTS (SELECT 1 FROM schema_migrations m WHERE m.version = v);
UPDATE app_settings SET schema_version=6 WHERE singleton AND NOT deleted AND schema_version=5;
