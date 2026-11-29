use crate::{App, Error, Result, identity};
use axum::{
    Json,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;

#[derive(Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum Call {
    ListConnections,
    ListObjects {
        connection: String,
    },
    DescribeObject {
        connection: String,
        schema: String,
        table: String,
    },
    ReadQuery {
        connection: String,
        sql: String,
    },
}

pub async fn dispatch(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Call>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    match input {
        Call::ListConnections => crate::catalog(State(app), ConnectInfo(peer), headers).await,
        Call::ListObjects { connection } => {
            let sql = "SELECT table_schema,table_name,table_type FROM information_schema.tables
                WHERE table_schema NOT IN ('pg_catalog','information_schema') ORDER BY table_schema,table_name";
            super::query::execute(
                app,
                peer,
                headers,
                connection,
                sql,
                &[],
                Some("list_objects"),
            )
            .await
        }
        Call::DescribeObject {
            connection,
            schema,
            table,
        } => {
            let sql = "SELECT column_name,data_type,is_nullable FROM information_schema.columns
                WHERE table_schema=$1 AND table_name=$2 ORDER BY ordinal_position";
            super::query::execute(
                app,
                peer,
                headers,
                connection,
                sql,
                &[&schema, &table],
                Some("describe_object"),
            )
            .await
        }
        Call::ReadQuery { connection, sql } => {
            super::query::execute(
                app,
                peer,
                headers,
                connection,
                &sql,
                &[],
                Some("read_query"),
            )
            .await
        }
    }
}

#[derive(Deserialize)]
pub struct Grant {
    account: String,
    connection: String,
    tool: String,
    allow: bool,
}

#[derive(Deserialize)]
pub struct GrantFilter {
    account: Option<String>,
}

pub async fn list(
    State(app): State<App>,
    headers: HeaderMap,
    Query(filter): Query<GrantFilter>,
) -> Result<Json<Value>> {
    let db = app.db().await?;
    identity(&db, &headers, true).await?;
    let rows = db
        .query(
            "SELECT t.account_id,t.connection_id,t.tool FROM account_tool_grants t
        JOIN connections c ON c.id=t.connection_id WHERE c.deleted IS FALSE AND NOT t.deleted AND ($1::char(12) IS NULL OR t.account_id=$1) ORDER BY 1,2,3",
            &[&filter.account],
        )
        .await?;
    Ok(Json(json!(rows.iter().map(|r| json!({
        "account":r.get::<_,String>(0),"connection":r.get::<_,String>(1),"tool":r.get::<_,String>(2)
    })).collect::<Vec<_>>())))
}

pub async fn grant(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<Grant>,
) -> Result<StatusCode> {
    app.same_origin(&headers)?;
    if !matches!(
        input.tool.as_str(),
        "list_objects" | "describe_object" | "read_query"
    ) {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let mut db = app.db().await?;
    let actor = identity(&db, &headers, true).await?;
    let tx = db.transaction().await?;
    let action = if input.allow {
        crate::verify_account(&tx, &input.account).await?;
        let row=tx.query_opt("SELECT id FROM connections WHERE id=$1 AND engine='postgres' AND deleted IS FALSE FOR SHARE",&[&input.connection]).await?;
        if row.is_none() {
            return Err(Error(StatusCode::BAD_REQUEST));
        }
        tx.execute(
            "INSERT INTO account_tool_grants(account_id,connection_id,tool) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            &[&input.account, &input.connection, &input.tool],
        )
        .await?;
        "tool.grant"
    } else {
        tx.execute(
            "UPDATE account_tool_grants SET deleted=true WHERE NOT deleted AND account_id=$1 AND connection_id=$2 AND tool=$3",
            &[&input.account, &input.connection, &input.tool],
        )
        .await?;
        "tool.revoke"
    };
    tx.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,$2,$3,$4)",
        &[&actor, &action, &input.account, &input.connection],
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
