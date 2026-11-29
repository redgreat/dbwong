use super::{App, Error, Result, identity};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Deserialize)]
pub struct Probe {
    connection: String,
}

pub async fn probe(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<Probe>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let db = app.db().await?;
    let actor = identity(&db, &headers, true).await?;
    let id = input.connection;
    let row = db
        .query_opt(
            "SELECT engine,enabled,pgp_sym_decrypt(encrypted_dsn,$2) FROM connections WHERE id=$1 AND deleted IS FALSE",
            &[&id, app.key.as_ref()],
        )
        .await?
        .ok_or(Error(StatusCode::NOT_FOUND))?;
    if !row.get::<_, bool>(1) {
        return Err(Error(StatusCode::CONFLICT));
    }
    let engine: String = row.get(0);
    if !crate::services::probes::supports(&engine) {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let begin = db.query_one(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,'probe.start',$2::char(12)::text,$2) RETURNING id",
        &[&actor,&id]
    ).await?;
    let request: String = begin.get(0);
    let outcome = match tokio::time::timeout(
        Duration::from_secs(5),
        crate::services::probes::check(&engine, row.get(2)),
    )
    .await
    {
        Ok(true) => "probe.ok",
        Ok(false) => "probe.failed",
        Err(_) => "probe.timeout",
    };
    db.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,$2,$3,$4)",
        &[&actor, &outcome, &request, &id],
    )
    .await?;
    Ok(Json(json!({"outcome":outcome,"request":request})))
}
