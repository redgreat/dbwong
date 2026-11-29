-- Legacy connection policies cannot be merged into account policies without an explicit mapping.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM connections WHERE NOT deleted AND cardinality(source_allowlist) > 0) THEN
        RAISE EXCEPTION 'Map existing connection source restrictions to accounts before upgrading';
    END IF;
END;
$$;
ALTER TABLE accounts ADD COLUMN source_allowlist cidr[] NOT NULL DEFAULT '{}';
COMMENT ON COLUMN accounts.source_allowlist IS '账号访问连接时允许的客户端地址或网段，空数组放行所有来源';
ALTER TABLE connections DROP COLUMN source_allowlist;
CREATE SEQUENCE seq_release_reviews_id MAXVALUE 9999999999 CACHE 10;
CREATE TABLE release_reviews (
    id char(12) PRIMARY KEY DEFAULT ('RR' || lpad(nextval('seq_release_reviews_id')::text,10,'0')) CHECK (id ~ '^RR[0-9]{10}$'),
    code varchar(50) GENERATED ALWAYS AS (id::text) STORED,
    account_id char(12) NOT NULL,
    revision_id char(12) NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','rejected')),
    reviewer_id char(12),
    review_note text,
    ai_note text,
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false
);
ALTER SEQUENCE seq_release_reviews_id OWNED BY release_reviews.id;
COMMENT ON SEQUENCE seq_release_reviews_id IS 'RR 发布审核单编号序列';
COMMENT ON TABLE release_reviews IS '发布域_不可变脚本版本的审核单';
COMMENT ON COLUMN release_reviews.id IS '审核单编号';
COMMENT ON COLUMN release_reviews.code IS '由审核单编号生成的业务编码';
COMMENT ON COLUMN release_reviews.account_id IS '提交账号';
COMMENT ON COLUMN release_reviews.revision_id IS '不可变脚本版本编号';
COMMENT ON COLUMN release_reviews.status IS '人工审核状态';
COMMENT ON COLUMN release_reviews.reviewer_id IS '审核管理员';
COMMENT ON COLUMN release_reviews.review_note IS '人工审核意见';
COMMENT ON COLUMN release_reviews.ai_note IS '模型提供的辅助审核建议';
COMMENT ON COLUMN release_reviews.createduser IS '创建账号';
COMMENT ON COLUMN release_reviews.createdat IS '创建时间';
COMMENT ON COLUMN release_reviews.updateduser IS '更新账号';
COMMENT ON COLUMN release_reviews.updatedat IS '更新时间';
COMMENT ON COLUMN release_reviews.deleted IS '软删除标记';
CREATE INDEX non_release_reviews_account ON release_reviews(account_id,id DESC) WHERE NOT deleted;
CREATE UNIQUE INDEX uni_release_reviews_pending ON release_reviews(revision_id) WHERE NOT deleted AND status='pending';
CREATE TRIGGER trg_release_reviews_last_update BEFORE UPDATE ON release_reviews FOR EACH ROW EXECUTE FUNCTION set_last_update();

UPDATE app_settings SET schema_version=2 WHERE singleton AND NOT deleted AND schema_version=1;
