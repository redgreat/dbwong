use crate::{
    App, Error, Result, identity,
    services::{SqlResult, mysql, postgres, sql_server},
};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use mysql_async::{Conn, prelude::Queryable};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::net::TcpStream;
use tokio_util::compat::Compat;

use super::query::{Mode, classify};

const IDLE: Duration = Duration::from_secs(60);
type Slot = Arc<tokio::sync::Mutex<Session>>;
type Key = (String, String);

struct Session {
    client: TargetSession,
    connection: String,
    mode: Mode,
    activity: Instant,
}

enum TargetSession {
    Postgres(tokio_postgres::Client),
    Mysql(Conn),
    Mssql(tiberius::Client<Compat<TcpStream>>),
}

impl TargetSession {
    async fn begin(dsn: &str, engine: &str, mode: Mode, schema: Option<&str>) -> Result<Self> {
        match engine {
            "postgres" => {
                let client = postgres::connect(dsn).await.map_err(|_| target_error())?;
                client
                    .batch_execute(if mode == Mode::Read {
                        "BEGIN READ ONLY"
                    } else {
                        "BEGIN"
                    })
                    .await
                    .map_err(|_| target_error())?;
                client.batch_execute("SET LOCAL statement_timeout='4s'; SET LOCAL lock_timeout='2s'; SET LOCAL idle_in_transaction_session_timeout='60s'")
                    .await.map_err(|_|target_error())?;
                if let Some(schema) = schema {
                    postgres::set_schema(&client, schema, true)
                        .await
                        .map_err(|_| target_error())?;
                }
                Ok(Self::Postgres(client))
            }
            "mysql" => {
                let options = mysql::options(dsn, schema).map_err(|_| target_error())?;
                let mut client = Conn::new(options).await.map_err(|_| target_error())?;
                client
                    .query_drop(if mode == Mode::Read {
                        "START TRANSACTION READ ONLY"
                    } else {
                        "START TRANSACTION"
                    })
                    .await
                    .map_err(|_| target_error())?;
                Ok(Self::Mysql(client))
            }
            "mssql" => {
                let mut client = sql_server::connect(dsn).await.map_err(|_| target_error())?;
                client
                    .simple_query("SET XACT_ABORT ON; BEGIN TRANSACTION")
                    .await
                    .map_err(|_| target_error())?
                    .into_results()
                    .await
                    .map_err(|_| target_error())?;
                Ok(Self::Mssql(client))
            }
            _ => Err(target_error()),
        }
    }

    fn is_closed(&self) -> bool {
        matches!(self,Self::Postgres(client) if client.is_closed())
    }

    fn engine(&self) -> &'static str {
        match self {
            Self::Postgres(_) => "postgres",
            Self::Mysql(_) => "mysql",
            Self::Mssql(_) => "mssql",
        }
    }

    async fn execute(&mut self, sql: &str, read: bool) -> Result<SqlResult> {
        match self {
            Self::Postgres(c) => postgres::in_transaction(c, sql, read)
                .await
                .map_err(|_| target_error()),
            Self::Mysql(c) => mysql::run_on(c, sql, read)
                .await
                .map_err(|_| target_error()),
            Self::Mssql(c) => sql_server::run_on(c, sql, read, false)
                .await
                .map_err(|_| target_error()),
        }
    }

    async fn finish(&mut self, commit: bool) -> Result<()> {
        let sql = if commit { "COMMIT" } else { "ROLLBACK" };
        match self {
            Self::Postgres(c) => c.batch_execute(sql).await.map_err(|_| target_error()),
            Self::Mysql(c) => c.query_drop(sql).await.map_err(|_| target_error()),
            Self::Mssql(c) => {
                c.simple_query(sql)
                    .await
                    .map_err(|_| target_error())?
                    .into_results()
                    .await
                    .map_err(|_| target_error())?;
                Ok(())
            }
        }
    }
}

#[derive(Default)]
pub struct Registry {
    entries: Mutex<HashMap<Key, Slot>>,
}

impl Registry {
    fn start(self: &Arc<Self>, key: Key, session: Session) -> Result<()> {
        let slot = Arc::new(tokio::sync::Mutex::new(session));
        {
            let mut map = self.entries.lock().map_err(|_| conflict())?;
            if map.contains_key(&key)
                || map.len() >= 32
                || map.keys().filter(|(owner, _)| owner == &key.0).count() >= 4
            {
                return Err(conflict());
            }
            map.insert(key.clone(), slot.clone());
        }
        let registry = Arc::downgrade(self);
        let expected = Arc::downgrade(&slot);
        tokio::spawn(async move {
            let mut delay = IDLE;
            loop {
                tokio::time::sleep(delay).await;
                let (Some(registry), Some(expected)) = (registry.upgrade(), expected.upgrade())
                else {
                    break;
                };
                let Ok(mut map) = registry.entries.lock() else {
                    break;
                };
                let Some(entry) = map.get(&key) else {
                    break;
                };
                if !Arc::ptr_eq(entry, &expected) {
                    break;
                }
                let expired = match entry.try_lock() {
                    Ok(session) => {
                        delay = IDLE
                            .saturating_sub(session.activity.elapsed())
                            .max(Duration::from_millis(250));
                        session.activity.elapsed() >= IDLE || session.client.is_closed()
                    }
                    Err(_) => {
                        delay = Duration::from_secs(1);
                        false
                    }
                };
                if expired {
                    map.remove(&key);
                    break;
                }
            }
        });
        Ok(())
    }

    fn remove(&self, key: &Key) -> Result<()> {
        self.entries.lock().map_err(|_| conflict())?.remove(key);
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct Request {
    connection: String,
    tab: String,
    schema: Option<String>,
    #[serde(flatten)]
    command: Command,
}

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
enum Command {
    Begin {
        #[serde(default)]
        mode: Mode,
    },
    Execute {
        sql: String,
    },
    Commit,
    Rollback,
}

pub async fn handle(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    if input
        .schema
        .as_deref()
        .is_some_and(|schema| schema.is_empty() || schema.len() > 512 || schema.contains('\0'))
        || !crate::valid_id(&input.connection, "CN")
        || input.tab.is_empty()
        || input.tab.len() > 64
        || !input
            .tab
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(invalid());
    }
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let key = (actor.clone(), input.tab);
    let rollback = matches!(input.command, Command::Rollback);
    let target = if rollback {
        None
    } else {
        let source = super::access::source(&app, peer, &headers);
        Some(
            super::access::target(
                &db,
                &actor,
                &input.connection,
                &source,
                Some(app.key.as_str()),
                None,
            )
            .await?
            .ok_or(Error(StatusCode::FORBIDDEN))?,
        )
    };
    if target.as_ref().is_some_and(|row| {
        !matches!(
            row.get::<_, String>(0).as_str(),
            "postgres" | "mysql" | "mssql"
        )
    }) {
        return Err(target_error());
    }
    let slot = app
        .transactions
        .entries
        .lock()
        .map_err(|_| conflict())?
        .get(&key)
        .cloned();
    let mut guard = slot
        .as_ref()
        .map(|slot| slot.try_lock().map_err(|_| conflict()))
        .transpose()?;
    if let Some(session) = &guard {
        if session.connection != input.connection {
            return Err(Error(StatusCode::FORBIDDEN));
        }
        if session.activity.elapsed() >= IDLE || session.client.is_closed() {
            app.transactions.remove(&key)?;
            return Err(conflict());
        }
    }
    let mode = match &input.command {
        Command::Begin { mode } if slot.is_none() => *mode,
        Command::Begin { .. } => return Err(conflict()),
        _ => guard.as_ref().ok_or_else(conflict)?.mode,
    };
    if let Some(row) = &target {
        if mode.rank() > row.get::<_, i32>(2)
            || (row.get::<_, String>(3) != "test" && mode != Mode::Read)
        {
            return Err(Error(StatusCode::FORBIDDEN));
        }
    }
    let statement_mode = if let Command::Execute { sql } = &input.command {
        if sql.trim().is_empty() || sql.len() > 65536 {
            return Err(invalid());
        }
        let engine = guard.as_ref().ok_or_else(conflict)?.client.engine();
        let required = classify(sql, engine)?;
        if engine == "mysql" && required == Mode::Ddl {
            return Err(invalid());
        }
        if required.rank() > mode.rank() {
            return Err(Error(StatusCode::FORBIDDEN));
        }
        Some(required)
    } else {
        None
    };
    let request: String = db
        .query_one(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
         VALUES($1,'query.start',$2::char(12)::text,$2) RETURNING id",
            &[&actor, &input.connection],
        )
        .await?
        .get(0);
    let history = if let Command::Execute { sql } = &input.command {
        let id:String=db.query_one(
            "INSERT INTO query_histories(account_id,connection_id,encrypted_statement,mode,request_id,createduser)
             VALUES($1,$2,pgp_sym_encrypt($3,$4,'cipher-algo=aes256'),$5,$6,$1::char(12)::text) RETURNING id",
            &[&actor,&input.connection,sql,app.key.as_ref(),&mode.code(),&request]
        ).await?.get(0);
        Some(id)
    } else {
        None
    };

    let finish = matches!(input.command, Command::Commit | Command::Rollback);
    let result=tokio::time::timeout(Duration::from_secs(6),async {
        match input.command{
            Command::Begin{..}=>{
                let selected=target.as_ref().ok_or_else(invalid)?;
                let engine:String=selected.get(0);
                let dsn:String=selected.get(1);
                let client=TargetSession::begin(&dsn,&engine,mode,input.schema.as_deref()).await?;
                app.transactions.start(key.clone(),Session{client,connection:input.connection.clone(),mode,activity:Instant::now()})?;
                Ok(json!({"active":true}))
            }
            Command::Execute{sql}=>{
                let session=guard.as_mut().ok_or_else(conflict)?;
                let (columns,types,rows,truncated,affected)=session.client.execute(&sql,statement_mode==Some(Mode::Read)).await?;
                session.activity=Instant::now();
                Ok(json!({"active":true,"columns":columns,"types":types,"rows":rows,"truncated":truncated,"affected":affected}))
            }
            Command::Commit|Command::Rollback=>{
                guard.as_mut().ok_or_else(conflict)?.client.finish(!rollback).await?;
                Ok(json!({"active":false}))
            }
        }
    }).await;
    if slot.is_some() && (finish || !matches!(result, Ok(Ok(_)))) {
        app.transactions.remove(&key)?;
    }
    let (audit, status) = match &result {
        Ok(Ok(_)) => ("query.ok", "ok"),
        Ok(Err(_)) => ("query.failed", "failed"),
        Err(_) => ("query.timeout", "timeout"),
    };
    db.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,$2,$3,$4)",
        &[&actor, &audit, &request, &input.connection],
    )
    .await?;
    if let Some(history) = history {
        db.execute(
            "UPDATE query_histories SET status=$1 WHERE id=$2",
            &[&status, &history],
        )
        .await?;
    }
    result
        .map_err(|_| Error(StatusCode::GATEWAY_TIMEOUT))?
        .map(|mut json| {
            json["request"] = Value::String(request);
            Json(json)
        })
}

fn invalid() -> Error {
    Error(StatusCode::BAD_REQUEST)
}
fn conflict() -> Error {
    Error(StatusCode::CONFLICT)
}
fn target_error() -> Error {
    Error(StatusCode::UNPROCESSABLE_ENTITY)
}
