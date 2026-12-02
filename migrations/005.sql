-- V0005 支持已批准发布的“测试到生产”执行留痕。
ALTER TABLE release_reviews DROP CONSTRAINT IF EXISTS release_reviews_status_check;
ALTER TABLE release_reviews ADD CONSTRAINT release_reviews_status_check
    CHECK (status IN ('pending','approved','rejected','released'));
COMMENT ON COLUMN release_reviews.status IS '人工审核状态，released 表示已按该版本执行到目标库';

CREATE SEQUENCE seq_release_executions_id MAXVALUE 9999999999 CACHE 10;
CREATE TABLE release_executions (
    id char(12) PRIMARY KEY DEFAULT ('RE' || lpad(nextval('seq_release_executions_id')::text,10,'0'))
        CHECK (id ~ '^RE[0-9]{10}$'),
    review_id char(12) NOT NULL REFERENCES release_reviews(id),
    connection_id char(12) NOT NULL REFERENCES connections(id),
    status text NOT NULL CHECK (status IN ('ok','failed')),
    statement_count integer,
    affected_rows bigint,
    elapsed_ms integer,
    error text,
    actor_id char(12) NOT NULL REFERENCES accounts(id),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz
);
ALTER SEQUENCE seq_release_executions_id OWNED BY release_executions.id;
CREATE INDEX non_release_executions_review ON release_executions(review_id, id DESC);
COMMENT ON SEQUENCE seq_release_executions_id IS 'RE 生产执行编号序列';
COMMENT ON TABLE release_executions IS '发布域_生产执行留痕';
COMMENT ON COLUMN release_executions.status IS '执行结果 ok/failed';
COMMENT ON COLUMN release_executions.error IS '失败时的错误信息';

UPDATE app_settings SET schema_version=5 WHERE singleton AND NOT deleted AND schema_version=4;
