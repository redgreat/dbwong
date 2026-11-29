-- V0000 dbwong 空库基线。由显式 migrate 命令在事务中执行。
CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE FUNCTION set_last_update() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.updatedat := CURRENT_TIMESTAMP;
    RETURN NEW;
END;
$$;
COMMENT ON FUNCTION set_last_update() IS '运维域_维护最后更新时间';

CREATE SEQUENCE seq_accounts_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE accounts (
    id char(12) NOT NULL DEFAULT ('AC' || lpad(nextval('seq_accounts_id')::text, 10, '0')),
    code varchar(50) GENERATED ALWAYS AS (id::text) STORED,
    name text NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
    password_hash text NOT NULL,
    admin boolean NOT NULL DEFAULT false,
    enabled boolean NOT NULL DEFAULT true,
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_accounts PRIMARY KEY (id),
    CONSTRAINT ck_accounts_id CHECK (id ~ '^AC[0-9]{10}$')
);
ALTER SEQUENCE seq_accounts_id OWNED BY accounts.id;
COMMENT ON SEQUENCE seq_accounts_id IS 'AC 主键序列';
COMMENT ON TABLE accounts IS '身份域_账号';
COMMENT ON COLUMN accounts.id IS '账号主键(AC)';
COMMENT ON COLUMN accounts.code IS '由数据库 ID 派生的稳定业务编码';
CREATE UNIQUE INDEX uni_accounts_code ON accounts(code) WHERE deleted IS FALSE;
COMMENT ON COLUMN accounts.name IS '登录名';
COMMENT ON COLUMN accounts.password_hash IS '密码单向哈希';
COMMENT ON COLUMN accounts.admin IS '管理员标记';
COMMENT ON COLUMN accounts.enabled IS '账号可用标记';
COMMENT ON COLUMN accounts.createduser IS '创建人';
COMMENT ON COLUMN accounts.createdat IS '创建时间';
COMMENT ON COLUMN accounts.updateduser IS '更新人';
COMMENT ON COLUMN accounts.updatedat IS '最后更新时间';
COMMENT ON COLUMN accounts.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_accounts_name ON accounts (name) WHERE deleted IS FALSE;
CREATE TRIGGER trg_accounts_last_update BEFORE UPDATE ON accounts FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_sessions_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE sessions (
    id char(12) NOT NULL DEFAULT ('SS' || lpad(nextval('seq_sessions_id')::text, 10, '0')),
    digest bytea NOT NULL,
    account_id char(12) NOT NULL,
    expires timestamptz NOT NULL,
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_sessions PRIMARY KEY (id),
    CONSTRAINT ck_sessions_id CHECK (id ~ '^SS[0-9]{10}$')
);
ALTER SEQUENCE seq_sessions_id OWNED BY sessions.id;
COMMENT ON SEQUENCE seq_sessions_id IS 'SS 主键序列';
COMMENT ON TABLE sessions IS '身份域_会话';
COMMENT ON COLUMN sessions.id IS '会话主键(SS)';
COMMENT ON COLUMN sessions.digest IS '会话令牌 SHA-256 摘要';
COMMENT ON COLUMN sessions.account_id IS '账号 ID';
COMMENT ON COLUMN sessions.expires IS '会话过期时间';
COMMENT ON COLUMN sessions.createduser IS '创建人';
COMMENT ON COLUMN sessions.createdat IS '创建时间';
COMMENT ON COLUMN sessions.updateduser IS '更新人';
COMMENT ON COLUMN sessions.updatedat IS '最后更新时间';
COMMENT ON COLUMN sessions.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_sessions_digest ON sessions (digest) WHERE deleted IS FALSE;
CREATE INDEX non_sessions_account ON sessions (account_id);
CREATE INDEX non_sessions_expires ON sessions (expires);
CREATE TRIGGER trg_sessions_last_update BEFORE UPDATE ON sessions FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_connections_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE connections (
    id char(12) NOT NULL DEFAULT ('CN' || lpad(nextval('seq_connections_id')::text, 10, '0')),
    code varchar(50) GENERATED ALWAYS AS (id::text) STORED,
    name text NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
    engine text NOT NULL CHECK(engine IN ('mysql','postgres','mssql','mongo','redis')),
    environment text NOT NULL CHECK(environment IN ('test','production')),
    encrypted_dsn bytea NOT NULL,
    enabled boolean NOT NULL DEFAULT true,
    description text NOT NULL DEFAULT '',
    source_allowlist cidr[] NOT NULL DEFAULT '{}',
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_connections PRIMARY KEY (id),
    CONSTRAINT ck_connections_id CHECK (id ~ '^CN[0-9]{10}$')
);
ALTER SEQUENCE seq_connections_id OWNED BY connections.id;
COMMENT ON SEQUENCE seq_connections_id IS 'CN 主键序列';
COMMENT ON TABLE connections IS '连接域_目标连接';
COMMENT ON COLUMN connections.id IS '目标连接主键(CN)';
COMMENT ON COLUMN connections.code IS '由数据库 ID 派生的稳定业务编码';
CREATE UNIQUE INDEX uni_connections_code ON connections(code) WHERE deleted IS FALSE;
COMMENT ON COLUMN connections.name IS '连接名称';
COMMENT ON COLUMN connections.engine IS '引擎(mysql/postgres/mssql/mongo/redis)';
COMMENT ON COLUMN connections.environment IS '环境(test/production)';
COMMENT ON COLUMN connections.encrypted_dsn IS '目标连接串密文';
COMMENT ON COLUMN connections.enabled IS '连接可用标记';
COMMENT ON COLUMN connections.description IS '用途描述';
COMMENT ON COLUMN connections.source_allowlist IS '允许的客户端地址或网段，空数组允许所有来源';
COMMENT ON COLUMN connections.createduser IS '创建人';
COMMENT ON COLUMN connections.createdat IS '创建时间';
COMMENT ON COLUMN connections.updateduser IS '更新人';
COMMENT ON COLUMN connections.updatedat IS '最后更新时间';
COMMENT ON COLUMN connections.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_connections_name ON connections (name) WHERE deleted IS FALSE;
CREATE TRIGGER trg_connections_last_update BEFORE UPDATE ON connections FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_connection_read_grants_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE connection_read_grants (
    id char(12) NOT NULL DEFAULT ('CG' || lpad(nextval('seq_connection_read_grants_id')::text, 10, '0')),
    account_id char(12) NOT NULL,
    connection_id char(12) NOT NULL,
    access_level text NOT NULL DEFAULT 'read' CHECK(access_level IN ('read','write','ddl')),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_connection_read_grants PRIMARY KEY (id),
    CONSTRAINT ck_connection_read_grants_id CHECK (id ~ '^CG[0-9]{10}$')
);
ALTER SEQUENCE seq_connection_read_grants_id OWNED BY connection_read_grants.id;
COMMENT ON SEQUENCE seq_connection_read_grants_id IS 'CG 主键序列';
COMMENT ON TABLE connection_read_grants IS '权限域_连接直接授权';
COMMENT ON COLUMN connection_read_grants.id IS '连接直接授权主键(CG)';
COMMENT ON COLUMN connection_read_grants.account_id IS '被授权账号 ID';
COMMENT ON COLUMN connection_read_grants.connection_id IS '目标连接 ID';
COMMENT ON COLUMN connection_read_grants.access_level IS '权限级别(read/write/ddl)';
COMMENT ON COLUMN connection_read_grants.createduser IS '创建人';
COMMENT ON COLUMN connection_read_grants.createdat IS '创建时间';
COMMENT ON COLUMN connection_read_grants.updateduser IS '更新人';
COMMENT ON COLUMN connection_read_grants.updatedat IS '最后更新时间';
COMMENT ON COLUMN connection_read_grants.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_connection_read_grants_account_connection ON connection_read_grants (account_id, connection_id) WHERE deleted IS FALSE;
CREATE INDEX non_connection_read_grants_connection ON connection_read_grants (connection_id);
CREATE TRIGGER trg_connection_read_grants_last_update BEFORE UPDATE ON connection_read_grants FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_connection_groups_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE connection_groups (
    id char(12) NOT NULL DEFAULT ('GP' || lpad(nextval('seq_connection_groups_id')::text, 10, '0')),
    code varchar(50) GENERATED ALWAYS AS (id::text) STORED,
    name text NOT NULL CHECK(length(name) BETWEEN 1 AND 100),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_connection_groups PRIMARY KEY (id),
    CONSTRAINT ck_connection_groups_id CHECK (id ~ '^GP[0-9]{10}$')
);
ALTER SEQUENCE seq_connection_groups_id OWNED BY connection_groups.id;
COMMENT ON SEQUENCE seq_connection_groups_id IS 'GP 主键序列';
COMMENT ON TABLE connection_groups IS '权限域_连接分组';
COMMENT ON COLUMN connection_groups.id IS '连接分组主键(GP)';
COMMENT ON COLUMN connection_groups.code IS '由数据库 ID 派生的稳定业务编码';
CREATE UNIQUE INDEX uni_connection_groups_code ON connection_groups(code) WHERE deleted IS FALSE;
COMMENT ON COLUMN connection_groups.name IS '分组名称';
COMMENT ON COLUMN connection_groups.createduser IS '创建人';
COMMENT ON COLUMN connection_groups.createdat IS '创建时间';
COMMENT ON COLUMN connection_groups.updateduser IS '更新人';
COMMENT ON COLUMN connection_groups.updatedat IS '最后更新时间';
COMMENT ON COLUMN connection_groups.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_connection_groups_name ON connection_groups (name) WHERE deleted IS FALSE;
CREATE TRIGGER trg_connection_groups_last_update BEFORE UPDATE ON connection_groups FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_connection_group_members_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE connection_group_members (
    id char(12) NOT NULL DEFAULT ('GM' || lpad(nextval('seq_connection_group_members_id')::text, 10, '0')),
    group_id char(12) NOT NULL,
    connection_id char(12) NOT NULL,
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_connection_group_members PRIMARY KEY (id),
    CONSTRAINT ck_connection_group_members_id CHECK (id ~ '^GM[0-9]{10}$')
);
ALTER SEQUENCE seq_connection_group_members_id OWNED BY connection_group_members.id;
COMMENT ON SEQUENCE seq_connection_group_members_id IS 'GM 主键序列';
COMMENT ON TABLE connection_group_members IS '权限域_连接分组成员';
COMMENT ON COLUMN connection_group_members.id IS '连接分组成员主键(GM)';
COMMENT ON COLUMN connection_group_members.group_id IS '连接分组 ID';
COMMENT ON COLUMN connection_group_members.connection_id IS '成员连接 ID';
COMMENT ON COLUMN connection_group_members.createduser IS '创建人';
COMMENT ON COLUMN connection_group_members.createdat IS '创建时间';
COMMENT ON COLUMN connection_group_members.updateduser IS '更新人';
COMMENT ON COLUMN connection_group_members.updatedat IS '最后更新时间';
COMMENT ON COLUMN connection_group_members.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_connection_group_members_group_connection ON connection_group_members (group_id, connection_id) WHERE deleted IS FALSE;
CREATE INDEX non_connection_group_members_connection ON connection_group_members (connection_id);
CREATE TRIGGER trg_connection_group_members_last_update BEFORE UPDATE ON connection_group_members FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_account_group_grants_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE account_group_grants (
    id char(12) NOT NULL DEFAULT ('GG' || lpad(nextval('seq_account_group_grants_id')::text, 10, '0')),
    account_id char(12) NOT NULL,
    group_id char(12) NOT NULL,
    access_level text NOT NULL CHECK(access_level IN ('read','write','ddl')),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_account_group_grants PRIMARY KEY (id),
    CONSTRAINT ck_account_group_grants_id CHECK (id ~ '^GG[0-9]{10}$')
);
ALTER SEQUENCE seq_account_group_grants_id OWNED BY account_group_grants.id;
COMMENT ON SEQUENCE seq_account_group_grants_id IS 'GG 主键序列';
COMMENT ON TABLE account_group_grants IS '权限域_分组授权';
COMMENT ON COLUMN account_group_grants.id IS '分组授权主键(GG)';
COMMENT ON COLUMN account_group_grants.account_id IS '被授权账号 ID';
COMMENT ON COLUMN account_group_grants.group_id IS '连接分组 ID';
COMMENT ON COLUMN account_group_grants.access_level IS '权限级别(read/write/ddl)';
COMMENT ON COLUMN account_group_grants.createduser IS '创建人';
COMMENT ON COLUMN account_group_grants.createdat IS '创建时间';
COMMENT ON COLUMN account_group_grants.updateduser IS '更新人';
COMMENT ON COLUMN account_group_grants.updatedat IS '最后更新时间';
COMMENT ON COLUMN account_group_grants.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_account_group_grants_account_group ON account_group_grants (account_id, group_id) WHERE deleted IS FALSE;
CREATE INDEX non_account_group_grants_group ON account_group_grants (group_id);
CREATE TRIGGER trg_account_group_grants_last_update BEFORE UPDATE ON account_group_grants FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_account_tool_grants_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE account_tool_grants (
    id char(12) NOT NULL DEFAULT ('TG' || lpad(nextval('seq_account_tool_grants_id')::text, 10, '0')),
    account_id char(12) NOT NULL,
    connection_id char(12) NOT NULL,
    tool text NOT NULL CHECK(tool IN ('list_objects','describe_object','read_query')),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_account_tool_grants PRIMARY KEY (id),
    CONSTRAINT ck_account_tool_grants_id CHECK (id ~ '^TG[0-9]{10}$')
);
ALTER SEQUENCE seq_account_tool_grants_id OWNED BY account_tool_grants.id;
COMMENT ON SEQUENCE seq_account_tool_grants_id IS 'TG 主键序列';
COMMENT ON TABLE account_tool_grants IS '权限域_内置工具授权';
COMMENT ON COLUMN account_tool_grants.id IS '内置工具授权主键(TG)';
COMMENT ON COLUMN account_tool_grants.account_id IS '被授权账号 ID';
COMMENT ON COLUMN account_tool_grants.connection_id IS '目标连接 ID';
COMMENT ON COLUMN account_tool_grants.tool IS '工具(list_objects/describe_object/read_query)';
COMMENT ON COLUMN account_tool_grants.createduser IS '创建人';
COMMENT ON COLUMN account_tool_grants.createdat IS '创建时间';
COMMENT ON COLUMN account_tool_grants.updateduser IS '更新人';
COMMENT ON COLUMN account_tool_grants.updatedat IS '最后更新时间';
COMMENT ON COLUMN account_tool_grants.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_account_tool_grants_account_connection_tool ON account_tool_grants (account_id, connection_id, tool) WHERE deleted IS FALSE;
CREATE INDEX non_account_tool_grants_connection ON account_tool_grants (connection_id);
CREATE TRIGGER trg_account_tool_grants_last_update BEFORE UPDATE ON account_tool_grants FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_app_settings_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE app_settings (
    id char(12) NOT NULL DEFAULT ('ST' || lpad(nextval('seq_app_settings_id')::text, 10, '0')),
    code varchar(50) GENERATED ALWAYS AS (id::text) STORED,
    singleton boolean NOT NULL DEFAULT true CHECK(singleton),
    session_hours integer NOT NULL DEFAULT 8 CHECK(session_hours BETWEEN 1 AND 168),
    schema_version integer NOT NULL DEFAULT 0,
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_app_settings PRIMARY KEY (id),
    CONSTRAINT ck_app_settings_id CHECK (id ~ '^ST[0-9]{10}$')
);
ALTER SEQUENCE seq_app_settings_id OWNED BY app_settings.id;
COMMENT ON SEQUENCE seq_app_settings_id IS 'ST 主键序列';
COMMENT ON TABLE app_settings IS '运维域_全局设置';
COMMENT ON COLUMN app_settings.id IS '全局设置主键(ST)';
COMMENT ON COLUMN app_settings.code IS '由数据库 ID 派生的稳定业务编码';
CREATE UNIQUE INDEX uni_app_settings_code ON app_settings(code) WHERE deleted IS FALSE;
COMMENT ON COLUMN app_settings.singleton IS '全局设置单行标记';
COMMENT ON COLUMN app_settings.session_hours IS '新会话有效小时数';
COMMENT ON COLUMN app_settings.schema_version IS '数据库结构版本';
COMMENT ON COLUMN app_settings.createduser IS '创建人';
COMMENT ON COLUMN app_settings.createdat IS '创建时间';
COMMENT ON COLUMN app_settings.updateduser IS '更新人';
COMMENT ON COLUMN app_settings.updatedat IS '最后更新时间';
COMMENT ON COLUMN app_settings.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_app_settings_singleton ON app_settings (singleton) WHERE deleted IS FALSE;
CREATE TRIGGER trg_app_settings_last_update BEFORE UPDATE ON app_settings FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_scripts_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE scripts (
    id char(12) NOT NULL DEFAULT ('SC' || lpad(nextval('seq_scripts_id')::text, 10, '0')),
    code varchar(50) GENERATED ALWAYS AS (id::text) STORED,
    owner_id char(12) NOT NULL,
    title text NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
    engine text NOT NULL CHECK(engine IN ('mysql','postgres','mssql')),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_scripts PRIMARY KEY (id),
    CONSTRAINT ck_scripts_id CHECK (id ~ '^SC[0-9]{10}$')
);
ALTER SEQUENCE seq_scripts_id OWNED BY scripts.id;
COMMENT ON SEQUENCE seq_scripts_id IS 'SC 主键序列';
COMMENT ON TABLE scripts IS '脚本域_个人脚本';
COMMENT ON COLUMN scripts.id IS '个人脚本主键(SC)';
COMMENT ON COLUMN scripts.code IS '由数据库 ID 派生的稳定业务编码';
CREATE UNIQUE INDEX uni_scripts_code ON scripts(code) WHERE deleted IS FALSE;
COMMENT ON COLUMN scripts.owner_id IS '所有者账号 ID';
COMMENT ON COLUMN scripts.title IS '当前标题';
COMMENT ON COLUMN scripts.engine IS '脚本方言(mysql/postgres/mssql)';
COMMENT ON COLUMN scripts.createduser IS '创建人';
COMMENT ON COLUMN scripts.createdat IS '创建时间';
COMMENT ON COLUMN scripts.updateduser IS '更新人';
COMMENT ON COLUMN scripts.updatedat IS '最后更新时间';
COMMENT ON COLUMN scripts.deleted IS '软删除标记';
CREATE INDEX non_scripts_owner ON scripts (owner_id, id DESC);
CREATE TRIGGER trg_scripts_last_update BEFORE UPDATE ON scripts FOR EACH ROW EXECUTE FUNCTION set_last_update();

CREATE SEQUENCE seq_script_revisions_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE script_revisions (
    id char(12) NOT NULL DEFAULT ('SR' || lpad(nextval('seq_script_revisions_id')::text, 10, '0')),
    script_id char(12) NOT NULL,
    revision integer NOT NULL CHECK(revision > 0),
    title text NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
    body text NOT NULL CHECK(length(body) > 0 AND octet_length(body) <= 1048576),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_script_revisions PRIMARY KEY (id),
    CONSTRAINT ck_script_revisions_id CHECK (id ~ '^SR[0-9]{10}$')
);
ALTER SEQUENCE seq_script_revisions_id OWNED BY script_revisions.id;
COMMENT ON SEQUENCE seq_script_revisions_id IS 'SR 主键序列';
COMMENT ON TABLE script_revisions IS '脚本域_不可变版本';
COMMENT ON COLUMN script_revisions.id IS '不可变版本主键(SR)';
COMMENT ON COLUMN script_revisions.script_id IS '个人脚本 ID';
COMMENT ON COLUMN script_revisions.revision IS '从 1 递增的版本号';
COMMENT ON COLUMN script_revisions.title IS '版本保存时的标题';
COMMENT ON COLUMN script_revisions.body IS '版本 SQL 正文';
COMMENT ON COLUMN script_revisions.createduser IS '创建人';
COMMENT ON COLUMN script_revisions.createdat IS '创建时间';
COMMENT ON COLUMN script_revisions.updateduser IS '更新人';
COMMENT ON COLUMN script_revisions.updatedat IS '最后更新时间';
COMMENT ON COLUMN script_revisions.deleted IS '软删除标记';
CREATE UNIQUE INDEX uni_script_revisions_script_revision ON script_revisions (script_id, revision) WHERE deleted IS FALSE;

CREATE SEQUENCE seq_admin_events_id START WITH 1 INCREMENT BY 1 MAXVALUE 9999999999 CACHE 10;
CREATE TABLE admin_events (
    id char(12) NOT NULL DEFAULT ('AE' || lpad(nextval('seq_admin_events_id')::text, 10, '0')),
    actor_id char(12) NOT NULL,
    action text NOT NULL,
    subject text NOT NULL,
    connection_id char(12),
    createduser varchar(50),
    createdat timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updateduser varchar(50),
    updatedat timestamptz,
    deleted boolean NOT NULL DEFAULT false,
    CONSTRAINT pk_admin_events PRIMARY KEY (id),
    CONSTRAINT ck_admin_events_id CHECK (id ~ '^AE[0-9]{10}$')
);
ALTER SEQUENCE seq_admin_events_id OWNED BY admin_events.id;
COMMENT ON SEQUENCE seq_admin_events_id IS 'AE 主键序列';
COMMENT ON TABLE admin_events IS '审计域_管理与执行事件';
COMMENT ON COLUMN admin_events.id IS '管理与执行事件主键(AE)';
COMMENT ON COLUMN admin_events.actor_id IS '操作者账号 ID';
COMMENT ON COLUMN admin_events.action IS '操作编码或执行阶段，如 query.start/query.ok/query.failed/query.timeout';
COMMENT ON COLUMN admin_events.subject IS '操作对象 ID、开始事件 ID 或配置值';
COMMENT ON COLUMN admin_events.connection_id IS '关联目标连接 ID';
COMMENT ON COLUMN admin_events.createduser IS '创建人';
COMMENT ON COLUMN admin_events.createdat IS '创建时间';
COMMENT ON COLUMN admin_events.updateduser IS '更新人';
COMMENT ON COLUMN admin_events.updatedat IS '最后更新时间';
COMMENT ON COLUMN admin_events.deleted IS '软删除标记';
CREATE INDEX non_admin_events_actor ON admin_events (actor_id);
CREATE INDEX non_admin_events_connection ON admin_events (connection_id);

CREATE INDEX non_admin_events_execution_result ON admin_events(subject, actor_id, connection_id, action)
WHERE action IN ('probe.ok','probe.failed','probe.timeout','query.ok','query.failed','query.timeout','tool.ok','tool.failed','tool.timeout');
CREATE INDEX non_admin_events_execution_start ON admin_events(id DESC)
WHERE action IN ('probe.start','query.start','tool.start');
INSERT INTO app_settings(singleton, createduser) VALUES(true, 'system');
