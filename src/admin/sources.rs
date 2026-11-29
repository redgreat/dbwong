use crate::{App, Error, Result, identity};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use std::net::{IpAddr, SocketAddr};

pub fn address(app: &App, peer: IpAddr, headers: &HeaderMap) -> Option<String> {
    let peer = peer.to_canonical();
    if !app.trusted_proxies.contains(&peer) {
        return Some(peer.to_string());
    }
    let mut values = headers.get_all("x-dbwong-client-ip").iter();
    let ip: IpAddr = values.next()?.to_str().ok()?.trim().parse().ok()?;
    if values.next().is_some() {
        return None;
    }
    Some(ip.to_canonical().to_string())
}

#[derive(Deserialize)]
pub struct SourcePolicy {
    connection: String,
    networks: Vec<String>,
}

pub async fn save(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<SourcePolicy>,
) -> Result<StatusCode> {
    app.same_origin(&headers)?;
    if input.networks.len() > 100 || input.networks.iter().any(|item| item.len() > 64) {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let mut db = app.db().await?;
    let actor = identity(&db, &headers, true).await?;
    let tx = db.transaction().await?;
    let count = tx.execute(
        "UPDATE connections SET source_allowlist=ARRAY(SELECT DISTINCT value::cidr FROM unnest($2::text[]) AS value)
         WHERE id=$1 AND deleted IS FALSE", &[&input.connection,&input.networks]
    ).await.map_err(|error| {
        if error.code() == Some(&tokio_postgres::error::SqlState::INVALID_TEXT_REPRESENTATION) {
            Error(StatusCode::BAD_REQUEST)
        } else { error.into() }
    })?;
    if count == 0 {
        return Err(Error(StatusCode::NOT_FOUND));
    }
    tx.execute("INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,'connection.sources',$2::char(12)::text,$2)",
        &[&actor,&input.connection]).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn caller(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>> {
    let db = app.db().await?;
    identity(&db, &headers, true).await?;
    Ok(Json(
        serde_json::json!({"ip":address(&app, peer.ip(), &headers)}),
    ))
}
