use super::{App, Error, Result, identity, password_ok};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::json;

pub async fn current(State(app): State<App>, headers: HeaderMap) -> Result<impl IntoResponse> {
    let db = app.db().await?;
    let id = identity(&db, &headers, false).await?;
    let row = db
        .query_one("SELECT name,admin FROM accounts WHERE id=$1", &[&id])
        .await?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "name": row.get::<_, String>(0), "admin": row.get::<_, bool>(1) })),
    ))
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current_password: String,
    new_password: String,
}

pub async fn change(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<PasswordChange>,
) -> Result<impl IntoResponse> {
    app.same_origin(&headers)?;
    if !crate::admin_password_ok(&input.current_password)
        || !password_ok(&input.new_password)
        || input.current_password == input.new_password
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let mut db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let tx = db.transaction().await?;
    let changed = tx
        .execute(
            "UPDATE accounts SET password_hash=crypt($3,gen_salt('bf',12))
         WHERE id=$1 AND NOT deleted AND enabled AND password_hash=crypt($2,password_hash)",
            &[&actor, &input.current_password, &input.new_password],
        )
        .await?;
    if changed == 0 {
        return Err(Error(StatusCode::FORBIDDEN));
    }
    tx.execute(
        "UPDATE sessions SET deleted=true WHERE NOT deleted AND account_id=$1",
        &[&actor],
    )
    .await?;
    tx.execute(
        "INSERT INTO admin_events(actor_id,action,subject) VALUES($1,'account.change_password',$1::char(12)::text)",
        &[&actor],
    )
    .await?;
    tx.commit().await?;
    Ok((
        [(header::SET_COOKIE, app.cookie("", 0))],
        StatusCode::NO_CONTENT,
    ))
}
