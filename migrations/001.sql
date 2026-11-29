CREATE SEQUENCE seq_query_histories_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE query_histories (
    id char(12) NOT NULL DEFAULT ('QH' || lpad(nextval('seq_query_histories_id')::text, 10, '0')),
    account_id char(12) NOT NULL,
    connection_id char(12) NOT NULL,
    encrypted_statement bytea NOT NULL,
    mode text NOT NULL CHECK (mode IN ('read','write','ddl')),
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','ok','denied','failed','timeout','cancelled','cancel_unconfirmed')),
    request_id char(12),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT FALSE,
    CONSTRAINT pk_query_histories PRIMARY KEY (id),
    CONSTRAINT ck_query_histories_id CHECK (id ~ '^QH[0-9]{10}$')
);
ALTER SEQUENCE seq_query_histories_id OWNED BY query_histories.id;
COMMENT ON SEQUENCE seq_query_histories_id IS 'QH 查询历史主键序列';
COMMENT ON TABLE query_histories IS '工作台域_个人查询历史';
COMMENT ON COLUMN query_histories.id IS '查询历史主键(QH)';
COMMENT ON COLUMN query_histories.account_id IS '执行账号 ID';
COMMENT ON COLUMN query_histories.connection_id IS '请求中的目标连接 ID';
COMMENT ON COLUMN query_histories.encrypted_statement IS '个人查询 SQL 正文密文，仅本人可读取';
COMMENT ON COLUMN query_histories.mode IS '执行档位(read/write/ddl)';
COMMENT ON COLUMN query_histories.status IS '执行状态(pending/ok/denied/failed/timeout/cancelled/cancel_unconfirmed)';
COMMENT ON COLUMN query_histories.request_id IS '审计开始事件 ID';
COMMENT ON COLUMN query_histories.createduser IS '创建账号';
COMMENT ON COLUMN query_histories.createdat IS '创建时间';
COMMENT ON COLUMN query_histories.updateduser IS '更新账号';
COMMENT ON COLUMN query_histories.updatedat IS '最后更新时间';
COMMENT ON COLUMN query_histories.deleted IS '软删除标记';
CREATE INDEX non_query_histories_account_id ON query_histories(account_id, id DESC) WHERE deleted IS FALSE;
CREATE INDEX non_query_histories_connection_id ON query_histories(connection_id);
CREATE INDEX non_query_histories_request_id ON query_histories(request_id);
CREATE TRIGGER trg_query_histories_last_update BEFORE UPDATE ON query_histories FOR EACH ROW EXECUTE FUNCTION set_last_update();
UPDATE app_settings SET schema_version=1 WHERE singleton AND NOT deleted AND schema_version=0;
