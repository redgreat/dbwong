use crate::{App, Error, Result, admin, identity};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio_postgres::Client;

pub const EFFECTIVE_ACCESS: &str = "
    CROSS JOIN LATERAL (
        SELECT max(CASE access_level WHEN 'ddl' THEN 3 WHEN 'write' THEN 2 ELSE 1 END) AS level
        FROM (
            SELECT access_level FROM connection_read_grants
              WHERE NOT deleted AND account_id=$1 AND connection_id=c.id
            UNION ALL
            SELECT g.access_level FROM account_group_grants g JOIN connection_group_members m USING(group_id)
              WHERE NOT g.deleted AND NOT m.deleted AND g.account_id=$1 AND m.connection_id=c.id
        ) AS grants
    ) effective";

pub fn source(app: &App, peer: SocketAddr, headers: &HeaderMap) -> Option<String> {
    admin::sources::address(app, peer.ip(), headers)
}

pub async fn target(
    db: &Client,
    account: &str,
    connection: &str,
    source: &Option<String>,
    key: Option<&str>,
    tool: Option<&str>,
) -> Result<Option<tokio_postgres::Row>> {
    let statement = format!(
        "SELECT c.engine,
            CASE WHEN $4::text IS NOT NULL THEN pgp_sym_decrypt(c.encrypted_dsn,$4) END,
            effective.level, c.environment
        FROM connections c {EFFECTIVE_ACCESS}
        WHERE c.id=$2 AND c.enabled AND NOT c.deleted AND effective.level IS NOT NULL
          AND ($5::text IS NULL OR EXISTS (
            SELECT 1 FROM account_tool_grants t WHERE NOT t.deleted AND t.account_id=$1
              AND t.connection_id=c.id AND t.tool=$5))
          AND EXISTS (SELECT 1 FROM accounts a WHERE a.id=$1 AND NOT a.deleted AND a.enabled
            AND (cardinality(a.source_allowlist)=0 OR $3::text::inet <<= ANY(a.source_allowlist)))"
    );
    Ok(db
        .query_opt(&statement, &[&account, &connection, source, &key, &tool])
        .await?)
}

#[derive(Deserialize)]
pub struct Selection {
    connection: String,
}

pub async fn capabilities(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Selection>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let row = target(
        &db,
        &actor,
        &input.connection,
        &source(&app, peer, &headers),
        None,
        None,
    )
    .await?
    .ok_or(Error(StatusCode::FORBIDDEN))?;
    let engine: String = row.get(0);
    let level: i32 = row.get(2);
    let environment: String = row.get(3);
    Ok(Json(json!({
      "engine":engine,"environment":environment,
      "grant":match level { 3=>"ddl",2=>"write",_=>"read" },
      "query":matches!(engine.as_str(),"postgres"|"mysql"|"mssql"),"metadata":matches!(engine.as_str(),"postgres"|"mysql"|"mssql"),"browser":matches!(engine.as_str(),"mongo"|"redis"),"excel":matches!(engine.as_str(),"postgres"|"mysql"|"mssql"),
      "write":matches!(engine.as_str(),"postgres"|"mysql"|"mssql") && environment=="test" && level>=2,"ddl":matches!(engine.as_str(),"postgres"|"mysql"|"mssql") && environment=="test" && level>=3,"transactions":matches!(engine.as_str(),"postgres"|"mysql"|"mssql"),"script":matches!(engine.as_str(),"postgres"|"mysql"|"mssql"),"cancel":matches!(engine.as_str(),"postgres"|"mysql"|"mssql"),"explain":matches!(engine.as_str(),"postgres"|"mysql"|"mssql")
    })))
}
