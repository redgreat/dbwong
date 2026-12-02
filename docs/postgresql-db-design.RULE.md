# dbwong PostgreSQL 管理库设计规范

本规范适用于 dbwong 自研 PostgreSQL 管理库中的表、索引、序列、函数和迁移。Rust Axum 服务通过 tokio-postgres 访问管理库。MySQL、PostgreSQL、SQL Server、MongoDB 和 Redis 目标库各自维护结构。

## 1. 结构事实源与迁移

- [migrations/000.sql](../migrations/000.sql) 是 V0000 空库基线。进程启动时按 `schema_migrations` 自动补齐未执行的迁移（Flyway 风格，可用 `DBW_DISABLE_AUTO_MIGRATE=1` 关闭）；也可显式执行 `dbwong migrate`，原生开发可执行 `cargo run --locked -- migrate`。每次发布新增的迁移脚本必须同步登记到 `src/main.rs` 的 `MIGRATIONS` 与 `LATEST_SCHEMA`。
- 初始化命令在事务内持有 PostgreSQL 咨询锁，创建基线并引导初始管理员。重复运行会检查已有版本和引导状态。服务启动只检查 `app_settings.schema_version`。
- 已应用的 DDL 保持不可变，后续变更按版本顺序编号。目前执行器支持 V0000 至 [V0002](../migrations/002.sql)。[V0001](../migrations/001.sql) 新增 `QH` 查询历史表。V0002 将来源配置移到账号并新增 `RR` 发布审核单。旧连接存在来源规则时须先确认帐号级映射并安排迁移。
- 历史 bigint 管理库须另做转换。转换应保留旧 ID 到新 ID 的映射，覆盖所有引用及审计关联，核对行数、孤立引用和关键业务数据，并将独立序列推进至已分配的最大序号之后。先在隔离副本演练，生产切换单独安排。
- 常规增量迁移避免删表、清空表和无条件重写数据。结构变更及验证随迁移留档。

## 2. 命名、ID 与索引

- 标识符使用小写 `snake_case`。表名使用复数业务名称，主键列为 `id`，关联列用 `<对象>_id`。
- 主键约束用 `pk_<表>`，唯一索引用 `uni_<表>_<语义>`，普通索引用 `non_<表>_<语义>`，检查约束用 `ck_<表>_<语义>`。
- 所有自研表使用 `CHAR(12)` 主键。形态为两位大写前缀加十位十进制数字，例如 `CN0000000001`。关联表、会话、审计和脚本版本沿用同一规则。
- 每张表使用 `seq_<表>_id`，起始值和步长均为 1，最大值为 9,999,999,999，缓存 10。序列归属对应的 `id` 列。数据库默认值生成 ID，检查约束保证前缀和位数。应用插入时省略 `id`，通过 `RETURNING id` 获取生成键。
- Rust、JSON 和 Svelte 将 ID 作为字符串处理，前缀用于格式校验。新增表先登记唯一前缀。
- 可软删数据的业务唯一性使用 `WHERE deleted IS FALSE` 部分唯一索引。自然键和关系组合用唯一索引约束，关联列应有索引或作为组合索引的前导列。列表索引应匹配过滤、排序和分页路径。

| 前缀 | 表 | 用途 |
| --- | --- | --- |
| AC | accounts | 账号 |
| SS | sessions | 会话 |
| CN | connections | 目标数据库连接 |
| CG | connection_read_grants | 连接直接授权 |
| GP | connection_groups | 连接分组 |
| GM | connection_group_members | 分组成员 |
| GG | account_group_grants | 账号分组授权 |
| TG | account_tool_grants | 内置工具授权 |
| ST | app_settings | 全局设置及结构版本标记 |
| SC | scripts | 个人脚本 |
| SR | script_revisions | 不可变脚本版本 |
| AE | admin_events | 管理和执行审计 |

## 3. 固定字段与生命周期

| 字段 | 类型和约束 | 用途 |
| --- | --- | --- |
| `id` | `CHAR(12) NOT NULL`，主键，序列默认值 | 内部标识 |
| `createduser` | `VARCHAR(50)`，可空 | 创建人 |
| `createdat` | `TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP` | 创建时间 |
| `updateduser` | `VARCHAR(50)`，可空 | 更新人 |
| `updatedat` | `TIMESTAMPTZ`，可空 | 最后更新时间 |
| `deleted` | `BOOLEAN NOT NULL DEFAULT FALSE` | 软删除标记 |

- 所有自研表包含上述字段。业务主表另有由 ID 派生的只读 `code VARCHAR(50)`，用于稳定业务标识。
- 可修改表使用 `trg_<表>_last_update`，在更新前调用 `set_last_update()` 设置 `updatedat`。应用按操作上下文填写创建人或更新人。不可变脚本版本及只追加审计保留固定字段，免装更新触发器。
- 读取有效业务数据应检查 `deleted IS FALSE`。撤权或删除通过软删除完成。连接删除同时清除保存的连接凭据并撤销相关授权。
- 业务关联由事务、索引和仓储校验维护。写入关联前验证目标存在且有效，删除时在同一事务内处理关联。不使用外键、级联及业务触发器。

## 4. 数据类型、注释与敏感数据

- 业务时间使用 `TIMESTAMPTZ`，展示按用户时区。扩展结构按需求使用 `JSONB`，索引依据实际访问路径添加。
- 每张表、每个字段及每个 ID 序列都有 PostgreSQL 注释。表注释采用「业务域_用途」，主键写明前缀，关联列写明被引用对象，状态列写明允许的值，密文字段注明加密用途。
- 账号密码存单向哈希，会话仅保存令牌摘要，目标连接串加密保存。审计记录包含请求关联与操作结果，排除连接凭据和查询结果。历史审计和脚本版本仅追加。
- 键、状态、范围及唯一性尽量通过数据库约束保证。状态编码与 Rust API、前端展示和列注释同步。

## 5. 变更验收

- 检查新表前缀、序列属性、固定字段、注释、更新时间触发器及索引。检查关联完整性和软删后的唯一性。
- 在隔离 PostgreSQL 验证空库初始化、重复执行和服务启动。增量迁移另验旧版本升级、回滚及数据守恒。
- 更新 Rust 数据读取、API 字段和 Svelte 页面。通过 [tests/smoke.py](../tests/smoke.py) 验证账号、连接、授权、脚本、查询和审计。结构检查与故障演练使用独立临时管理库。
