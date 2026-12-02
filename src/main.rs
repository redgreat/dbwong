mod admin;
mod audit;
mod client;
mod connection_parameters;
mod probe;
mod profile;
mod services;
use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use deadpool_postgres::{Manager, Pool};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use tokio_postgres::NoTls;

#[derive(Clone)]
struct App {
    pool: Pool,
    key: Arc<String>,
    origin: Arc<String>,
    trusted_proxies: Arc<Vec<IpAddr>>,
    runs: Arc<client::cancel::Registry>,
    transactions: Arc<client::transactions::Registry>,
}
struct Error(StatusCode);
type Result<T> = std::result::Result<T, Error>;
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}
impl From<tokio_postgres::Error> for Error {
    fn from(e: tokio_postgres::Error) -> Self {
        use tokio_postgres::error::SqlState;
        Self(match e.code() {
            Some(&SqlState::UNIQUE_VIOLATION) => StatusCode::CONFLICT,
            Some(&SqlState::CHECK_VIOLATION | &SqlState::FOREIGN_KEY_VIOLATION) => {
                StatusCode::BAD_REQUEST
            }
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        })
    }
}
impl App {
    async fn db(&self) -> Result<deadpool_postgres::Object> {
        self.pool
            .get()
            .await
            .map_err(|_| Error(StatusCode::SERVICE_UNAVAILABLE))
    }
    fn cookie(&self, value: &str, age: u32) -> String {
        let secure = if self.origin.starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        format!("dbw_session={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{secure}")
    }
    fn same_origin(&self, h: &HeaderMap) -> Result<()> {
        if h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) == Some(self.origin.as_str()) {
            Ok(())
        } else {
            Err(Error(StatusCode::FORBIDDEN))
        }
    }
}
fn token(h: &HeaderMap) -> Result<&str> {
    h.get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .find_map(|v| v.trim().strip_prefix("dbw_session="))
        })
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(Error(StatusCode::UNAUTHORIZED))
}
async fn identity(db: &tokio_postgres::Client, h: &HeaderMap, admin: bool) -> Result<String> {
    let r=db.query_opt("SELECT a.id,a.admin FROM accounts a JOIN sessions s ON s.account_id=a.id WHERE NOT a.deleted AND NOT s.deleted AND a.enabled AND s.expires>now() AND s.digest=digest($1::text,'sha256')",&[&token(h)?]).await?.ok_or(Error(StatusCode::UNAUTHORIZED))?;
    if admin && !r.get::<_, bool>(1) {
        return Err(Error(StatusCode::FORBIDDEN));
    }
    Ok(r.get(0))
}
#[derive(Deserialize)]
struct Login {
    name: String,
    password: String,
}
fn password_ok(s: &str) -> bool {
    (12..=72).contains(&s.len()) && !s.contains('\0')
}
fn admin_password_ok(s: &str) -> bool {
    (8..=72).contains(&s.len()) && !s.contains('\0')
}
async fn login(State(a): State<App>, h: HeaderMap, Json(v): Json<Login>) -> Result<Response> {
    a.same_origin(&h)?;
    if !admin_password_ok(&v.password) {
        return Err(Error(StatusCode::UNAUTHORIZED));
    }
    let db = a.db().await?;
    let row=db.query_opt("WITH who AS (SELECT id FROM accounts WHERE NOT deleted AND enabled AND name=$1 AND ($3 OR (admin AND name='admin')) AND password_hash=crypt($2,password_hash) FOR SHARE), secret AS MATERIALIZED (SELECT encode(gen_random_bytes(32),'hex') AS value), added AS (INSERT INTO sessions(digest,account_id,expires,createduser) SELECT digest(value,'sha256'),who.id,now()+make_interval(hours => session_hours),who.id FROM who,secret,app_settings WHERE NOT app_settings.deleted RETURNING account_id) SELECT value, session_hours FROM secret,added,app_settings WHERE NOT app_settings.deleted",&[&v.name,&v.password,&password_ok(&v.password)]).await?.ok_or(Error(StatusCode::UNAUTHORIZED))?;
    Ok((
        [(
            header::SET_COOKIE,
            a.cookie(row.get(0), row.get::<_, i32>(1) as u32 * 3600),
        )],
        StatusCode::OK,
    )
        .into_response())
}
async fn logout(State(a): State<App>, h: HeaderMap) -> Result<Response> {
    a.same_origin(&h)?;
    a.db()
        .await?
        .execute(
            "UPDATE sessions SET deleted=true WHERE NOT deleted AND digest=digest($1::text,'sha256')",
            &[&token(&h)?],
        )
        .await?;
    Ok(([(header::SET_COOKIE, a.cookie("", 0))], StatusCode::OK).into_response())
}
async fn catalog(
    State(a): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Result<Json<Value>> {
    let db = a.db().await?;
    let id = identity(&db, &h, false).await?;
    let source = admin::sources::address(&a, peer.ip(), &h);
    let rows=db.query("SELECT c.id,c.name,c.engine,c.environment FROM connections c WHERE c.deleted IS FALSE AND c.enabled AND EXISTS (SELECT 1 FROM accounts a WHERE a.id=$1 AND (cardinality(a.source_allowlist)=0 OR $2::text::inet <<= ANY(a.source_allowlist))) AND (EXISTS (SELECT 1 FROM connection_read_grants g WHERE NOT g.deleted AND g.connection_id=c.id AND g.account_id=$1) OR EXISTS (SELECT 1 FROM account_group_grants g JOIN connection_group_members m USING(group_id) WHERE NOT g.deleted AND NOT m.deleted AND m.connection_id=c.id AND g.account_id=$1)) ORDER BY c.name",&[&id,&source]).await?;
    Ok(Json(json!(rows.iter().map(connection).collect::<Vec<_>>())))
}
fn connection(r: &tokio_postgres::Row) -> Value {
    json!({"id":r.get::<_,String>(0),"name":r.get::<_,String>(1),"engine":r.get::<_,String>(2),"environment":r.get::<_,String>(3)})
}
async fn connection_fields(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Response> {
    let db = app.db().await?;
    identity(&db, &h, true).await?;
    let row = db
        .query_opt(
            "SELECT pgp_sym_decrypt(encrypted_dsn,$2) FROM connections WHERE id=$1 AND NOT deleted",
            &[&id, app.key.as_ref()],
        )
        .await?
        .ok_or(Error(StatusCode::NOT_FOUND))?;
    let dsn: String = row.get(0);
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(connection_parameters::display_fields(&dsn)),
    )
        .into_response())
}
async fn overview(State(a): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let db = a.db().await?;
    identity(&db, &h, true).await?;
    let session_hours: i32 = db
        .query_one(
            "SELECT session_hours FROM app_settings WHERE singleton AND NOT deleted",
            &[],
        )
        .await?
        .get(0);
    let accounts = db
        .query(
            "SELECT id,name,admin,enabled,ARRAY(SELECT net::text FROM unnest(source_allowlist) net ORDER BY net) FROM accounts WHERE NOT deleted ORDER BY name",
            &[],
        )
        .await?;
    let connections = db
        .query(
            "SELECT id,name,engine,environment,enabled,description FROM connections WHERE deleted IS FALSE ORDER BY name",
            &[],
        )
        .await?;
    let grants = db
        .query(
            "SELECT g.account_id,g.connection_id,g.access_level FROM connection_read_grants g JOIN connections c ON c.id=g.connection_id WHERE c.deleted IS FALSE AND NOT g.deleted ORDER BY 1,2",
            &[],
        )
        .await?;
    let groups = db.query(
        "SELECT g.id,g.name,ARRAY(SELECT m.connection_id FROM connection_group_members m
         JOIN connections c ON c.id=m.connection_id WHERE m.group_id=g.id AND NOT m.deleted AND c.deleted IS FALSE ORDER BY m.connection_id)
         FROM connection_groups g WHERE NOT g.deleted ORDER BY g.name", &[]).await?;
    let group_grants = db
        .query(
            "SELECT account_id,group_id,access_level FROM account_group_grants WHERE NOT deleted",
            &[],
        )
        .await?;
    Ok(Json(
        json!({"session_hours":session_hours,"accounts":accounts.iter().map(|r|json!({"id":r.get::<_,String>(0),"name":r.get::<_,String>(1),"admin":r.get::<_,bool>(2),"enabled":r.get::<_,bool>(3),"sources":r.get::<_,Vec<String>>(4)})).collect::<Vec<_>>(),"connections":connections.iter().map(|r| { let mut summary=connection(r); summary["enabled"]=json!(r.get::<_,bool>(4)); summary["description"]=json!(r.get::<_,String>(5)); summary }).collect::<Vec<_>>(),"grants":grants.iter().map(|r|(r.get::<_,String>(0),r.get::<_,String>(1),r.get::<_,String>(2))).collect::<Vec<_>>(),"groups":groups.iter().map(|r|json!({"id":r.get::<_,String>(0),"name":r.get::<_,String>(1),"members":r.get::<_,Vec<String>>(2)})).collect::<Vec<_>>(),"group_grants":group_grants.iter().map(|r|(r.get::<_,String>(0),r.get::<_,String>(1),r.get::<_,String>(2))).collect::<Vec<_>>()}),
    ))
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Change {
    SaveGroup {
        id: Option<String>,
        name: String,
        members: Vec<String>,
    },
    DeleteGroup {
        id: String,
    },
    GroupGrant {
        account: String,
        group: String,
        level: Option<String>,
    },
    DeleteConnection {
        id: String,
    },
    EditConnection {
        id: String,
        name: String,
        engine: Option<String>,
        environment: String,
        enabled: bool,
        dsn: Option<String>,
        parameters: Option<connection_parameters::Parameters>,
        description: Option<String>,
    },
    AccountStatus {
        account: String,
        enabled: bool,
    },
    ResetPassword {
        account: String,
        password: String,
    },
    SessionHours {
        hours: i32,
    },
    Account {
        name: String,
        password: String,
    },
    Connection {
        name: String,
        engine: String,
        environment: String,
        dsn: Option<String>,
        parameters: Option<connection_parameters::Parameters>,
        #[serde(default)]
        description: String,
    },
    Grant {
        account: String,
        connection: String,
        allow: bool,
        level: Option<String>,
    },
}
async fn verify_account(tx: &deadpool_postgres::Transaction<'_>, account: &str) -> Result<()> {
    if tx
        .query_opt(
            "SELECT id FROM accounts WHERE id=$1 AND NOT deleted FOR SHARE",
            &[&account],
        )
        .await?
        .is_none()
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    Ok(())
}

async fn change(State(a): State<App>, h: HeaderMap, Json(v): Json<Change>) -> Result<StatusCode> {
    a.same_origin(&h)?;
    let mut db = a.db().await?;
    let actor = identity(&db, &h, true).await?;
    let tx = db.transaction().await?;
    let (action, subject, conn) = match v {
        Change::SaveGroup { id, name, members } => {
            let group: String = if let Some(id) = id {
                tx.query_opt(
                    "UPDATE connection_groups SET name=trim($2) WHERE id=$1 AND NOT deleted RETURNING id",
                    &[&id, &name],
                )
                .await?
                .ok_or(Error(StatusCode::NOT_FOUND))?
                .get(0)
            } else {
                tx.query_one(
                    "INSERT INTO connection_groups(name) VALUES(trim($1)) RETURNING id",
                    &[&name],
                )
                .await?
                .get(0)
            };
            tx.execute(
                "UPDATE connection_group_members SET deleted=true WHERE NOT deleted AND group_id=$1",
                &[&group],
            )
            .await?;
            for connection in members {
                let row = tx
                    .query_opt(
                        "SELECT id FROM connections WHERE id=$1 AND deleted IS FALSE FOR SHARE",
                        &[&connection],
                    )
                    .await?;
                if row.is_none() {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                tx.execute(
                    "INSERT INTO connection_group_members(group_id,connection_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                    &[&group, &connection],
                )
                .await?;
            }
            ("group.save", group, None)
        }
        Change::DeleteGroup { id } => {
            if tx
                .execute(
                    "UPDATE connection_groups SET deleted=true WHERE NOT deleted AND id=$1",
                    &[&id],
                )
                .await?
                == 0
            {
                return Err(Error(StatusCode::NOT_FOUND));
            }
            tx.execute(
                "UPDATE account_group_grants SET deleted=true WHERE group_id=$1 AND NOT deleted",
                &[&id],
            )
            .await?;
            tx.execute("UPDATE connection_group_members SET deleted=true WHERE group_id=$1 AND NOT deleted", &[&id]).await?;
            ("group.delete", id, None)
        }
        Change::GroupGrant {
            account,
            group,
            level,
        } => {
            if let Some(level) = level {
                if tx
                    .query_opt(
                        "SELECT id FROM connection_groups WHERE id=$1 AND NOT deleted FOR SHARE",
                        &[&group],
                    )
                    .await?
                    .is_none()
                {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                verify_account(&tx, &account).await?;
                tx.execute("INSERT INTO account_group_grants(account_id,group_id,access_level) VALUES($1,$2,$3)
                    ON CONFLICT(account_id,group_id) WHERE deleted IS FALSE DO UPDATE SET access_level=excluded.access_level",
                    &[&account,&group,&level]).await?;
                ("group.grant", account, None)
            } else {
                tx.execute(
                    "UPDATE account_group_grants SET deleted=true WHERE NOT deleted AND account_id=$1 AND group_id=$2",
                    &[&account, &group],
                )
                .await?;
                ("group.revoke", account, None)
            }
        }
        Change::AccountStatus { account, enabled } => {
            let changed = tx
                .execute(
                    "UPDATE accounts SET enabled=$2 WHERE id=$1 AND NOT deleted AND NOT admin",
                    &[&account, &enabled],
                )
                .await?;
            if changed == 0 {
                return Err(Error(StatusCode::NOT_FOUND));
            }
            if !enabled {
                tx.execute(
                    "UPDATE sessions SET deleted=true WHERE NOT deleted AND account_id=$1",
                    &[&account],
                )
                .await?;
            }
            (
                if enabled {
                    "account.enable"
                } else {
                    "account.disable"
                },
                account,
                None,
            )
        }
        Change::ResetPassword { account, password } => {
            if !password_ok(&password) {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let changed = tx.execute("UPDATE accounts SET password_hash=crypt($2,gen_salt('bf',12)) WHERE id=$1 AND NOT deleted AND NOT admin", &[&account,&password]).await?;
            if changed == 0 {
                return Err(Error(StatusCode::NOT_FOUND));
            }
            tx.execute(
                "UPDATE sessions SET deleted=true WHERE NOT deleted AND account_id=$1",
                &[&account],
            )
            .await?;
            ("account.reset_password", account, None)
        }
        Change::SessionHours { hours } => {
            tx.execute(
                "UPDATE app_settings SET session_hours=$1 WHERE singleton AND NOT deleted",
                &[&hours],
            )
            .await?;
            ("settings.session_hours", hours.to_string(), None)
        }
        Change::Account { name, password } => {
            if !password_ok(&password) {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let row=tx.query_one("INSERT INTO accounts(name,password_hash) VALUES(trim($1),crypt($2,gen_salt('bf',12))) RETURNING id",&[&name,&password]).await?;
            ("account.create", row.get(0), None)
        }
        Change::DeleteConnection { id } => {
            let changed = tx.execute("UPDATE connections SET deleted=true, enabled=false, encrypted_dsn=decode('','hex') WHERE id=$1 AND deleted IS FALSE", &[&id]).await?;
            if changed == 0 {
                return Err(Error(StatusCode::NOT_FOUND));
            }
            tx.execute(
                "UPDATE connection_read_grants SET deleted=true WHERE NOT deleted AND NOT deleted AND connection_id=$1",
                &[&id],
            )
            .await?;
            tx.execute("UPDATE connection_group_members SET deleted=true WHERE connection_id=$1 AND NOT deleted", &[&id]).await?;
            tx.execute("UPDATE account_tool_grants SET deleted=true WHERE connection_id=$1 AND NOT deleted", &[&id]).await?;
            ("connection.delete", id.clone(), Some(id))
        }
        Change::EditConnection {
            id,
            name,
            engine,
            environment,
            enabled,
            dsn,
            parameters,
            description,
        } => {
            if description
                .as_ref()
                .is_some_and(|text| text.chars().count() > 500)
                || (dsn.is_some() && parameters.is_some())
            {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let record = tx
                .query_opt(
                    "SELECT engine, CASE WHEN $3 THEN pgp_sym_decrypt(encrypted_dsn,$2) END
                   FROM connections WHERE id=$1 AND NOT deleted FOR UPDATE",
                    &[&id, a.key.as_ref(), &parameters.is_some()],
                )
                .await?
                .ok_or(Error(StatusCode::NOT_FOUND))?;
            let old_engine: String = record.get(0);
            let engine = engine.as_deref().unwrap_or(&old_engine);
            let dsn = if let Some(parameters) = parameters {
                Some(if engine == old_engine {
                    parameters.replace_dsn(engine, record.get(1))?
                } else {
                    parameters.to_dsn(engine)?
                })
            } else {
                if engine != old_engine {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                dsn
            };
            let updated = tx
                .execute(
                    "UPDATE connections SET name=trim($2), environment=$3, enabled=$4, description=coalesce(trim($7),description),engine=$8,
                 encrypted_dsn=CASE WHEN nullif($5::text,'') IS NULL THEN encrypted_dsn
                 ELSE pgp_sym_encrypt($5,$6,'cipher-algo=aes256') END WHERE id=$1 AND deleted IS FALSE",
                    &[&id, &name, &environment, &enabled, &dsn, a.key.as_ref(), &description, &engine],
                )
                .await?;
            if updated == 0 {
                return Err(Error(StatusCode::NOT_FOUND));
            }
            if engine != old_engine {
                tx.execute("UPDATE account_tool_grants SET deleted=true WHERE connection_id=$1 AND NOT deleted", &[&id]).await?;
            }
            ("connection.edit", id.clone(), Some(id))
        }
        Change::Connection {
            name,
            engine,
            environment,
            dsn,
            parameters,
            description,
        } => {
            let dsn = match (parameters, dsn) {
                (Some(parameters), None) => parameters.to_dsn(&engine)?,
                (None, Some(dsn)) => dsn,
                _ => return Err(Error(StatusCode::BAD_REQUEST)),
            };
            if dsn.trim().is_empty() || description.chars().count() > 500 {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let row=tx.query_one("INSERT INTO connections(name,engine,environment,encrypted_dsn,description) VALUES(trim($1),$2,$3,pgp_sym_encrypt($4,$5,'cipher-algo=aes256'),trim($6)) RETURNING id",&[&name,&engine,&environment,&dsn,a.key.as_ref(),&description]).await?;
            ("connection.create", row.get(0), Some(row.get(0)))
        }
        Change::Grant {
            account,
            connection,
            allow,
            level,
        } => {
            if allow {
                verify_account(&tx, &account).await?;
                let affected = tx.execute(
                    "INSERT INTO connection_read_grants(account_id,connection_id,access_level) SELECT $1,id,$3 FROM connections WHERE id=$2 AND deleted IS FALSE FOR SHARE ON CONFLICT(account_id,connection_id) WHERE deleted IS FALSE DO UPDATE SET access_level=excluded.access_level",
                    &[&account, &connection, &level.as_deref().unwrap_or("read")],
                )
                .await?;
                if affected == 0 {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
            } else {
                tx.execute(
                    "UPDATE connection_read_grants SET deleted=true WHERE NOT deleted AND NOT deleted AND account_id=$1 AND connection_id=$2",
                    &[&account, &connection],
                )
                .await?;
            }
            (
                if allow { "read.grant" } else { "read.revoke" },
                account,
                Some(connection),
            )
        }
    };
    tx.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,$2,$3,$4)",
        &[&actor, &action, &subject, &conn],
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn page() -> Html<&'static str> {
    Html(include_str!("../web/dist/index.html"))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    database_url: String,
    secret: String,
    origin: String,
    initial_admin_password: Option<String>,
    #[serde(default)]
    trusted_proxies: Vec<IpAddr>,
}
fn load_config() -> std::result::Result<Config, Box<dyn std::error::Error>> {
    let explicit = env::var_os("DBW_CONFIG");
    let path = explicit
        .clone()
        .unwrap_or_else(|| "config/local.json".into());
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if explicit.is_none() && e.kind() == std::io::ErrorKind::NotFound => Ok(Config {
            database_url: env::var("DATABASE_URL")?,
            secret: env::var("DBW_SECRET")?,
            origin: env::var("DBW_ORIGIN")?,
            initial_admin_password: env::var("DBW_ADMIN_PASSWORD").ok(),
            trusted_proxies: Vec::new(),
        }),
        Err(e) => Err(e.into()),
    }
}
fn valid_id(id: &str, prefix: &str) -> bool {
    id.len() == 12 && id.starts_with(prefix) && id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
}

async fn schema_version(
    client: &impl tokio_postgres::GenericClient,
) -> std::result::Result<i32, Box<dyn std::error::Error>> {
    let marker: bool = client
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM information_schema.columns WHERE table_schema='public'
           AND table_name='app_settings' AND column_name='schema_version')",
            &[],
        )
        .await?
        .get(0);
    if !marker {
        return Err("dbwong schema V0000 missing. Run dbwong migrate against an empty database; legacy schemas require a separate data conversion.".into());
    }
    let version: i32 = client
        .query_one(
            "SELECT schema_version FROM app_settings WHERE singleton AND NOT deleted",
            &[],
        )
        .await?
        .get(0);
    Ok(version)
}

/// 已发布的迁移脚本。版本号与 migrations/NNN.sql 一一对应。
const MIGRATIONS: &[(i32, &str)] = &[
    (0, "000.sql"),
    (1, "001.sql"),
    (2, "002.sql"),
    (3, "003.sql"),
    (4, "004.sql"),
    (5, "005.sql"),
    (6, "006.sql"),
];
const LATEST_SCHEMA: i32 = 6;

fn migration_sql(version: i32) -> Option<&'static str> {
    match version {
        0 => Some(include_str!("../migrations/000.sql")),
        1 => Some(include_str!("../migrations/001.sql")),
        2 => Some(include_str!("../migrations/002.sql")),
        3 => Some(include_str!("../migrations/003.sql")),
        4 => Some(include_str!("../migrations/004.sql")),
        5 => Some(include_str!("../migrations/005.sql")),
        6 => Some(include_str!("../migrations/006.sql")),
        _ => None,
    }
}

/// 逐个应用缺失的迁移：每个迁移一个事务，成功后写入 schema_migrations，失败则保留已完成的版本。
async fn apply_pending(
    db: &mut tokio_postgres::Client,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    db.batch_execute(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version integer PRIMARY KEY,
            name text NOT NULL,
            applied_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP)",
    )
    .await?;
    loop {
        let tx = db.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock(146421776)", &[])
            .await?;
        let exists: bool = tx
            .query_one("SELECT to_regclass('public.app_settings') IS NOT NULL", &[])
            .await?
            .get(0);
        let current = if exists { schema_version(&tx).await? } else { -1 };
        let next = current + 1;
        let Some(&(target, name)) = MIGRATIONS.iter().find(|(version, _)| *version == next) else {
            tx.commit().await?;
            break;
        };
        let sql = migration_sql(target).ok_or("missing migration body")?;
        tx.batch_execute(sql).await?;
        tx.execute(
            "INSERT INTO schema_migrations(version,name) VALUES($1,$2)",
            &[&target, &name],
        )
        .await?;
        tx.commit().await?;
    }
    Ok(())
}

async fn ensure_initial_admin(
    db: &tokio_postgres::Client,
    initial_admin_password: Option<&str>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    if db
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE admin AND NOT deleted)",
            &[],
        )
        .await?
        .get::<_, bool>(0)
    {
        return Ok(());
    }
    let password = initial_admin_password
        .ok_or("initial_admin_password required for first startup")?;
    if !admin_password_ok(&password) {
        return Err("initial admin password requires 8–72 bytes".into());
    }
    db.execute(
        "INSERT INTO accounts(name,password_hash,admin) VALUES('admin',crypt($1,gen_salt('bf',12)),true)",
        &[&password],
    )
    .await?;
    Ok(())
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let config = load_config()?;
    let cfg = config.database_url.parse()?;
    let pool = Pool::builder(Manager::new(cfg, NoTls))
        .max_size(12)
        .build()?;
    let key = config.secret;
    if key.len() < 32 {
        return Err("DBW_SECRET requires at least 32 bytes".into());
    }
    let origin = config.origin;
    if !(origin.starts_with("https://")
        || origin == "http://localhost:8080"
        || origin == "http://127.0.0.1:8080")
    {
        return Err("configure HTTPS origin or local development origin".into());
    }
    let command = env::args().nth(1);
    let mut db = pool.get().await?;
    let explicit_migrate = command.as_deref() == Some("migrate");
    // Flyway 风格：启动时按 app_settings.schema_version 顺序补齐未执行的迁移，并逐条记录到 schema_migrations。
    if explicit_migrate || std::env::var_os("DBW_DISABLE_AUTO_MIGRATE").is_none() {
        apply_pending(&mut **db).await?;
    }
    if explicit_migrate {
        ensure_initial_admin(&**db, config.initial_admin_password.as_deref()).await?;
        if schema_version(&**db).await? != LATEST_SCHEMA {
            return Err("unsupported dbwong schema version".into());
        }
        return Ok(());
    }
    if schema_version(&**db).await? != LATEST_SCHEMA {
        return Err(
            "database schema does not match this binary; upgrade dbwong before starting".into(),
        );
    }
    ensure_initial_admin(&**db, config.initial_admin_password.as_deref()).await?;
    if command.as_deref() == Some("set-admin-password") {
        let mut password = String::new();
        std::io::stdin().read_line(&mut password)?;
        let password = password.trim_end_matches(['\r', '\n']);
        if !admin_password_ok(password) {
            return Err("admin password requires 8–72 bytes".into());
        }
        let tx = db.transaction().await?;
        let row = tx
            .query_opt(
                "SELECT id,password_hash IS DISTINCT FROM crypt($1,password_hash)
            FROM accounts WHERE name='admin' AND admin AND enabled AND NOT deleted FOR UPDATE",
                &[&password],
            )
            .await?
            .ok_or("enabled admin account not found")?;
        if row.get::<_, bool>(1) {
            let id: String = row.get(0);
            tx.execute(
                "UPDATE accounts SET password_hash=crypt($1,gen_salt('bf',12)) WHERE id=$2",
                &[&password, &id],
            )
            .await?;
            tx.execute(
                "UPDATE sessions SET deleted=true WHERE account_id=$1 AND NOT deleted",
                &[&id],
            )
            .await?;
            tx.execute("INSERT INTO admin_events(actor_id,action,subject) VALUES($1,'account.reset_password',$1::char(12)::text)",&[&id]).await?;
        }
        tx.commit().await?;
        return Ok(());
    }
    if command.is_some() {
        return Err(
            "unsupported command; use dbwong migrate, dbwong set-admin-password or dbwong".into(),
        );
    }
    drop(db);
    let app = Router::new()
        .route("/", get(page))
        .route("/admin", get(page))
        .route("/admin/login", get(page))
        .route("/admin/connections/{id}", get(page))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/me", get(profile::current))
        .route("/api/me/password", post(profile::change))
        .route("/api/connections", get(catalog))
        .route("/api/connections/query", post(client::query::read))
        .route("/api/connections/cancel", post(client::cancel::cancel))
        .route(
            "/api/connections/transaction",
            post(client::transactions::handle),
        )
        .route("/api/connections/history", get(client::history::list))
        .route(
            "/api/connections/capabilities",
            post(client::access::capabilities),
        )
        .route("/api/connections/metadata", post(client::metadata::browse))
        .route("/api/connections/browse", post(client::nosql::browse))
        .route("/api/connections/table", post(client::table::handle))
        .route(
            "/api/connections/excel/preview",
            post(client::excel::preview),
        )
        .route(
            "/api/connections/excel/import",
            post(client::excel::import),
        )
        .route(
            "/api/connections/excel/export",
            post(client::excel::export),
        )
        .route(
            "/api/scripts",
            get(client::scripts::mine).post(client::scripts::save),
        )
        .route("/api/scripts/{id}/latest", get(client::scripts::latest))
        .route("/api/scripts/{id}/revisions", get(client::scripts::revisions))
        .route(
            "/api/scripts/{id}/revisions/{revision}",
            get(client::scripts::read),
        )
        .route("/api/admin/scripts", get(client::scripts::all))
        .route("/api/admin/scripts/{id}/revisions", get(client::scripts::admin_revisions))
        .route(
            "/api/admin/scripts/{id}/revisions/{revision}",
            get(client::scripts::inspect),
        )
        .route(
            "/api/admin/sources",
            get(admin::sources::caller).post(admin::sources::save),
        )
        .route("/api/agent/tool-calls", post(client::tools::dispatch))
        .route(
            "/api/admin/tools",
            get(client::tools::list).post(client::tools::grant),
        )
        .route("/api/admin/audit", get(audit::admin_list))
        .route("/api/audit", get(audit::list))
        .route(
            "/api/releases/{id}/ai",
            axum::routing::post(client::releases::ai_review),
        )
        .route(
            "/api/releases",
            get(client::releases::list).post(client::releases::submit),
        )
        .route(
            "/api/releases/{id}",
            get(client::releases::detail).post(client::releases::decide),
        )
        .route(
            "/api/admin/releases/{id}/execute",
            axum::routing::post(client::releases::execute),
        )
        .route("/api/admin/probe", post(probe::probe))
        .route("/api/admin", get(overview).post(change))
        .route("/api/admin/connections/{id}/fields", get(connection_fields))
        .with_state(App {
            pool,
            runs: Arc::default(),
            transactions: Arc::default(),
            key: Arc::new(key),
            origin: Arc::new(origin),
            trusted_proxies: Arc::new(
                config
                    .trusted_proxies
                    .into_iter()
                    .map(|ip| ip.to_canonical())
                    .collect(),
            ),
        });
    axum::serve(
        tokio::net::TcpListener::bind("0.0.0.0:8080").await?,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
