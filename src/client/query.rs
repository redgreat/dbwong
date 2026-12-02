use crate::{App, Error, Result, identity, services::postgres};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlparser::{
    ast::{ObjectType, Query as SqlQuery, SetExpr, Statement},
    dialect::{Dialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect},
    parser::Parser,
};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
pub struct Query {
    connection: String,
    sql: String,
    #[serde(default)]
    mode: Mode,
    run_id: Option<String>,
    schema: Option<String>,
    #[serde(default)]
    explain: bool,
    #[serde(default)]
    script: bool,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Read,
    Write,
    Ddl,
}

impl Mode {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Ddl => "ddl",
        }
    }
    pub(super) fn rank(self) -> i32 {
        match self {
            Self::Read => 1,
            Self::Write => 2,
            Self::Ddl => 3,
        }
    }
}

// 供发布执行复用：把脚本正文拆成语句并标注只读/写/DDL。
pub(crate) fn release_statements(sql: &str, engine: &str) -> Result<Vec<(String, i32)>> {
    let mut out = Vec::new();
    for (statement, _line) in script_statements(sql, engine)? {
        out.push((statement.to_string(), action_for(&statement)?.rank()));
    }
    Ok(out)
}

fn dialect(engine: &str) -> &'static dyn Dialect {    match engine {
        "mysql" => &MySqlDialect {},
        "mssql" => &MsSqlDialect {},
        _ => &PostgreSqlDialect {},
    }
}

fn script_statements(sql: &str, engine: &str) -> Result<Vec<(Statement, u64)>> {
    use sqlparser::tokenizer::{Token, Tokenizer};
    let dialect = dialect(engine);
    let invalid = || Error(StatusCode::UNPROCESSABLE_ENTITY);
    let mut tokens = Tokenizer::new(dialect, sql)
        .tokenize_with_location()
        .map_err(|_| invalid())?;
    if engine == "mssql" {
        let lines: Vec<_> = sql.lines().collect();
        for item in &mut tokens {
            if let Token::Word(word) = &item.token {
                if word.quote_style.is_none()
                    && word.value.eq_ignore_ascii_case("GO")
                    && lines
                        .get(item.span.start.line.saturating_sub(1) as usize)
                        .is_some_and(|line| line.trim().eq_ignore_ascii_case("GO"))
                {
                    item.token = Token::SemiColon;
                }
            }
        }
    }
    let mut parser = Parser::new(dialect).with_tokens_with_locations(tokens);
    let mut statements = Vec::new();
    loop {
        while parser.consume_token(&Token::SemiColon) {}
        let start = parser.peek_token();
        if start.token == Token::EOF {
            return Ok(statements);
        }
        statements.push((
            parser.parse_statement().map_err(|_| invalid())?,
            start.span.start.line,
        ));
        if parser.peek_token().token != Token::EOF && !parser.consume_token(&Token::SemiColon) {
            return Err(invalid());
        }
    }
}

pub(super) fn classify(sql: &str, engine: &str) -> Result<Mode> {
    let statements = Parser::parse_sql(dialect(engine), sql)
        .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
    let [statement] = statements.as_slice() else {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    };
    action_for(statement)
}

fn action_for(statement: &Statement) -> Result<Mode> {
    match statement {
        Statement::Query(query) if safe_select(query) => Ok(Mode::Read),
        Statement::Insert(_) | Statement::Update { .. } | Statement::Delete(_) => Ok(Mode::Write),
        Statement::CreateTable(_)
        | Statement::CreateIndex(_)
        | Statement::AlterTable { .. }
        | Statement::Drop {
            object_type: ObjectType::Table | ObjectType::View | ObjectType::Index,
            ..
        } => Ok(Mode::Ddl),
        _ => Err(Error(StatusCode::BAD_REQUEST)),
    }
}

fn safe_select(query: &SqlQuery) -> bool {
    fn safe_body(body: &SetExpr) -> bool {
        match body {
            SetExpr::Select(select) => select.into.is_none(),
            SetExpr::Query(query) => safe_select(query),
            SetExpr::SetOperation { left, right, .. } => safe_body(left) && safe_body(right),
            SetExpr::Values(_) => true,
            _ => false,
        }
    }
    safe_body(&query.body)
        && query
            .with
            .as_ref()
            .is_none_or(|with| with.cte_tables.iter().all(|cte| safe_select(&cte.query)))
}

// 生成执行事件的审计摘要：影响/返回行数与耗时，或脚本失败位置。
fn row_summary(count: u64, affected: bool, elapsed_ms: Option<i64>) -> String {
    let mut text = format!("{} {count} 行", if affected { "影响" } else { "返回" });
    if let Some(ms) = elapsed_ms {
        text.push_str(&format!(" · {ms} ms"));
    }
    text
}

fn script_summary(value: &Value) -> Option<String> {
    if !value["failed_at"].is_null() {
        return Some(format!(
            "第 {} 条语句失败（第 {} 行）",
            value["failed_at"].as_u64().unwrap_or(0),
            value["failed_line"].as_u64().unwrap_or(0)
        ));
    }
    let total: u64 = value["results"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item["rows"]
                        .as_array()
                        .map(|rows| rows.len() as u64)
                        .or(item["affected"].as_i64().map(|count| count.max(0) as u64))
                        .unwrap_or(0)
                })
                .sum()
        })
        .unwrap_or(0);
    Some(row_summary(total, false, None))
}

pub async fn read(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Query>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    if !crate::valid_id(&input.connection, "CN")
        || input.sql.trim().is_empty()
        || input.sql.len() > 65536
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let history: String = db.query_one(
        "INSERT INTO query_histories(account_id,connection_id,encrypted_statement,mode,createduser)
         VALUES($1,$2,pgp_sym_encrypt($3,$5,'cipher-algo=aes256'),$4,$1::char(12)::text) RETURNING id",
        &[&actor,&input.connection,&input.sql,&input.mode.code(),app.key.as_ref()],
    ).await?.get(0);
    drop(db);
    let result = execute_mode(
        app.clone(),
        peer,
        headers,
        input.connection,
        &input.sql,
        &[],
        None,
        input.mode,
        input.run_id.as_deref(),
        input.explain,
        input.script,
        input.schema.as_deref(),
        Some(&history),
    )
    .await;
    let db = app.db().await?;
    let status = match &result {
        Ok(Json(value)) if !value["failed_at"].is_null() => "failed",
        Ok(_) => "ok",
        Err(Error(StatusCode::FORBIDDEN)) => "denied",
        Err(Error(StatusCode::GATEWAY_TIMEOUT)) => "timeout",
        Err(Error(StatusCode::GONE)) => "cancelled",
        Err(Error(StatusCode::PRECONDITION_FAILED)) => "cancel_unconfirmed",
        Err(_) => "failed",
    };
    let request = result
        .as_ref()
        .ok()
        .and_then(|Json(value)| value.get("request"))
        .and_then(Value::as_str);
    // 记录本次执行的行数与耗时，供查询历史展示“返回 N 行 · X ms”。
    let (row_count, elapsed_ms) = match &result {
        Ok(Json(value)) => {
            let direct = value["rows"]
                .as_array()
                .map(|rows| rows.len() as i32)
                .or(value["affected"].as_i64().map(|count| count as i32));
            let total = direct.or_else(|| {
                value["results"].as_array().map(|items| {
                    items
                        .iter()
                        .map(|item| {
                            item["rows"]
                                .as_array()
                                .map(|rows| rows.len() as i32)
                                .or(item["affected"].as_i64().map(|count| count as i32))
                                .unwrap_or(0)
                        })
                        .sum()
                })
            });
            (
                total,
                value
                    .get("elapsed_ms")
                    .and_then(Value::as_i64)
                    .map(|ms| ms as i32),
            )
        }
        _ => (None, None),
    };
    db.execute("UPDATE query_histories SET status=$1,request_id=coalesce($2,request_id),row_count=coalesce($3,row_count),elapsed_ms=coalesce($4,elapsed_ms),updateduser=$5 WHERE id=$6 AND account_id=$5::varchar::char(12)",
        &[&status,&request,&row_count,&elapsed_ms,&actor,&history]).await?;
    result
}

pub async fn execute(
    app: App,
    peer: SocketAddr,
    headers: HeaderMap,
    connection: String,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    tool: Option<&str>,
) -> Result<Json<Value>> {
    execute_mode(
        app,
        peer,
        headers,
        connection,
        sql,
        params,
        tool,
        Mode::Read,
        None,
        false,
        false,
        None,
        None,
    )
    .await
}

async fn execute_mode(
    app: App,
    peer: SocketAddr,
    headers: HeaderMap,
    connection: String,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    tool: Option<&str>,
    mode: Mode,
    run_id: Option<&str>,
    explain: bool,
    script: bool,
    schema: Option<&str>,
    history: Option<&str>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let sql = if script { sql } else { sql.trim() };
    // Prepare only a single statement and restrict this entry point to read queries.
    // PostgreSQL additionally enforces an actual read-only transaction.
    if schema.is_some_and(|schema| schema.is_empty() || schema.len() > 512 || schema.contains('\0'))
        || sql.len() > 65536
        || (mode == Mode::Read
            && !script
            && !sql.split_ascii_whitespace().next().is_some_and(|word| {
                word.eq_ignore_ascii_case("select")
                    || word.eq_ignore_ascii_case("with")
                    || word.eq_ignore_ascii_case("values")
            }))
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let source = super::access::source(&app, peer, &headers);
    let row = super::access::target(
        &db,
        &actor,
        &connection,
        &source,
        Some(app.key.as_str()),
        tool,
    )
    .await?;
    let Some(row) = row else {
        let action = if tool.is_some() {
            "tool.denied"
        } else {
            "query.denied"
        };
        db.execute(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
             VALUES ($1,$2,$3::char(12)::text,(SELECT id FROM connections WHERE id=$3))",
            &[&actor, &action, &connection],
        )
        .await?;
        return Err(Error(StatusCode::FORBIDDEN));
    };
    let engine: String = row.get(0);
    if !matches!(engine.as_str(), "postgres" | "mysql" | "mssql")
        || (engine != "postgres" && (tool.is_some() || !params.is_empty()))
    {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let batch = if script {
        if explain || tool.is_some() || !params.is_empty() {
            return Err(Error(StatusCode::BAD_REQUEST));
        }
        let statements = script_statements(sql, &engine)?;
        if statements.is_empty() || statements.len() > 16 {
            return Err(Error(StatusCode::BAD_REQUEST));
        }
        Some(
            statements
                .iter()
                .map(|(statement, line)| Ok((statement.to_string(), action_for(statement)?, *line)))
                .collect::<Result<Vec<_>>>()?,
        )
    } else {
        None
    };
    let classification = if let Some(batch) = &batch {
        batch
            .iter()
            .map(|(_, mode, _)| *mode)
            .max_by_key(|mode| mode.rank())
            .unwrap_or(Mode::Read)
    } else if mode == Mode::Read && engine == "postgres" {
        Mode::Read
    } else {
        classify(sql, &engine)?
    };
    let plan_sql;
    let sql = if explain {
        if mode != Mode::Read || classify(sql, &engine)? != Mode::Read {
            return Err(Error(StatusCode::BAD_REQUEST));
        }
        if engine == "mssql" {
            sql
        } else {
            plan_sql = format!("EXPLAIN {sql}");
            plan_sql.as_str()
        }
    } else {
        sql
    };
    let level: i32 = row.get(2);
    let environment: String = row.get(3);
    if classification.rank() > mode.rank()
        || mode.rank() > level
        || (environment != "test" && mode != Mode::Read)
    {
        db.execute(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
           VALUES($1,'query.denied',$2::char(12)::text,$2)",
            &[&actor, &connection],
        )
        .await?;
        return Err(Error(StatusCode::FORBIDDEN));
    }
    let began = Instant::now();
    let run = if !script
        && matches!(engine.as_str(), "postgres" | "mysql" | "mssql")
        && classification == Mode::Read
    {
        run_id.map(|id| app.runs.register(&actor, id)).transpose()?
    } else {
        None
    };
    let begin = if tool.is_some() {
        "tool.start"
    } else {
        "query.start"
    };
    let start: String = db.query_one(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,$3,$2::char(12)::text,$2) RETURNING id",
        &[&actor,&connection,&begin],
    ).await?.get(0);
    if let Some(history) = history {
        db.execute(
            "UPDATE query_histories SET request_id=$1 WHERE id=$2 AND account_id=$3",
            &[&start, &history, &actor],
        )
        .await?;
    } else if tool == Some("read_query") {
        db.execute("INSERT INTO query_histories(account_id,connection_id,encrypted_statement,mode,request_id,createduser)
            VALUES($1,$2,pgp_sym_encrypt($3,$4,'cipher-algo=aes256'),'read',$5,$1::char(12)::text)",
            &[&actor,&connection,&sql,app.key.as_ref(),&start]).await?;
    }
    let dsn: String = row.get(1);
    if let Some(batch) = batch {
        let lines: Vec<_> = batch.iter().map(|(_, _, line)| *line).collect();
        let statements = batch
            .into_iter()
            .map(|(sql, mode, _)| (sql, mode.rank()))
            .collect::<Vec<_>>();
        let action = tokio::time::timeout(Duration::from_secs(15), async {
            match engine.as_str() {
                "mysql" => crate::services::mysql::batch(&dsn, &statements, schema)
                    .await
                    .map_err(|_| ()),
                "mssql" => crate::services::sql_server::batch(&dsn, &statements)
                    .await
                    .map_err(|_| ()),
                _ => {
                    let mut client = postgres::connect(&dsn).await.map_err(|_| ())?;
                    let statements = statements
                        .into_iter()
                        .map(|(sql, mode)| (sql, mode == 1))
                        .collect::<Vec<_>>();
                    postgres::batch(&mut client, &statements, schema)
                        .await
                        .map_err(|_| ())
                }
            }
        })
        .await;
        let status = match &action {
            Ok(Ok(value)) if value["failed_at"].is_null() => "query.ok",
            Ok(_) => "query.failed",
            Err(_) => "query.timeout",
        };
        let summary = match &action {
            Ok(Ok(value)) => script_summary(value),
            _ => None,
        };
        db.execute(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id,summary) VALUES($1,$2,$3,$4,$5)",
            &[&actor, &status, &start, &connection, &summary],
        )
        .await?;
        return match action {
            Ok(Ok(mut value)) => {
                if let Some(results) = value["results"].as_array_mut() {
                    for result in results {
                        if let Some(statement) = result["statement"].as_u64() {
                            result["line"] = json!(lines.get(statement.saturating_sub(1) as usize));
                        }
                    }
                }
                if let Some(statement) = value["failed_at"].as_u64() {
                    value["failed_line"] = json!(lines.get(statement.saturating_sub(1) as usize));
                }
                value["request"] = json!(start);
                Ok(Json(value))
            }
            Ok(Err(_)) => Err(Error(StatusCode::UNPROCESSABLE_ENTITY)),
            Err(_) => Err(Error(StatusCode::GATEWAY_TIMEOUT)),
        };
    }
    #[derive(Clone, Copy)]
    enum DriverOutcome {
        Failed,
        Cancelled,
        Disconnected,
    }
    use DriverOutcome::*;
    let result = tokio::time::timeout(Duration::from_secs(6), async {
        if engine == "mysql" {
            if let Some(run) = &run {
                return crate::services::mysql::cancellable_read(&dsn, sql, &run.token, schema).await.map_err(|failed| if failed { Failed } else { Cancelled });
            }
            return crate::services::mysql::run(&dsn, sql, classification == Mode::Read, schema)
                .await
                .map_err(|_| Failed);
        }
        if engine == "mssql" {
            let query = crate::services::sql_server::run(&dsn, sql, classification == Mode::Read, explain);
            return if let Some(run) = &run {
                tokio::select! {
                    result = query => result.map_err(|_| Failed),
                    _ = run.token.cancelled() => Err(Disconnected),
                }
            } else {
                query.await.map_err(|_| Failed)
            };
        }
        let mut client = if let Some(run) = &run {
            tokio::select! {
                biased;
                _ = run.token.cancelled() => return Err(Cancelled),
                result = postgres::connect(&dsn) => result.map_err(|_| Failed)?,
            }
        } else {
            postgres::connect(&dsn).await.map_err(|_| Failed)?
        };
        let cancel = client.cancel_token();
        let query = postgres::run(&mut client, sql, params, classification == Mode::Read, schema);
        tokio::pin!(query);
        if let Some(run) = &run {
            tokio::select! {
                biased;
                _ = run.token.cancelled() => {
                    if let Ok(tls) = native_tls::TlsConnector::new() {
                        let encrypted = postgres_native_tls::MakeTlsConnector::new(tls);
                        let _ = tokio::time::timeout(Duration::from_secs(1),cancel.cancel_query(encrypted)).await;
                    }
                    match query.await {
                        Ok(value) => Ok(value),
                        Err(error) => Err(if error.code() == Some(&tokio_postgres::error::SqlState::QUERY_CANCELED) { Cancelled } else { Failed }),
                    }
                }
                result = &mut query => result.map_err(|_| Failed),
            }
        } else {
            query.await.map_err(|_| Failed)
        }
    })
    .await;
    let action = match (tool.is_some(), &result) {
        (true, Ok(Ok(_))) => "tool.ok",
        (true, Ok(Err(_))) => "tool.failed",
        (true, Err(_)) => "tool.timeout",
        (false, Ok(Ok(_))) => "query.ok",
        (false, Ok(Err(Cancelled))) => "query.cancelled",
        (false, Ok(Err(Disconnected))) => "query.cancel_unconfirmed",
        (false, Ok(Err(Failed))) => "query.failed",
        (false, Err(_)) => "query.timeout",
    };
    let summary = match &result {
        Ok(Ok((_columns, _types, rows, _truncated, affected))) => Some(row_summary(
            affected.unwrap_or(rows.len() as u64),
            affected.is_some(),
            Some(began.elapsed().as_millis() as i64),
        )),
        _ => None,
    };
    db.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id,summary) VALUES($1,$2,$3,$4,$5)",
        &[&actor, &action, &start, &connection, &summary],
    )
    .await?;
    if tool == Some("read_query") {
        let status = action
            .split_once('.')
            .map(|(_, status)| status)
            .unwrap_or("failed");
        db.execute(
            "UPDATE query_histories SET status=$1 WHERE request_id=$2 AND account_id=$3",
            &[&status, &start, &actor],
        )
        .await?;
    }
    match result {
        Ok(Ok((columns, types, rows, truncated, affected))) => Ok(Json(
            json!({"request":start,"columns":columns,"types":types,"rows":rows,"truncated":truncated,"affected":affected,"elapsed_ms":began.elapsed().as_millis()}),
        )),
        Ok(Err(Cancelled)) => Err(Error(StatusCode::GONE)),
        Ok(Err(Disconnected)) => Err(Error(StatusCode::PRECONDITION_FAILED)),
        Ok(Err(Failed)) => Err(Error(StatusCode::UNPROCESSABLE_ENTITY)),
        Err(_) => Err(Error(StatusCode::GATEWAY_TIMEOUT)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_server_go_only_splits_unquoted_standalone_lines() {
        let sql = "SELECT 'a\nGO\nb';\nGO\n/*\nGO\n*/\nSELECT 2;";
        let statements = script_statements(sql, "mssql").ok().unwrap();
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[1].1, 8);
        assert!(statements[0].0.to_string().contains("GO"));
    }

    #[test]
    fn safe_read_rejects_select_into_and_multiple_statements() {
        assert!(classify("SELECT 1 AS n INTO dbo.new_table", "mssql").is_err());
        assert!(classify("SELECT 1; DELETE FROM t", "mysql").is_err());
        assert_eq!(classify("SELECT 1", "mssql").ok().map(Mode::rank), Some(1));
    }
}
