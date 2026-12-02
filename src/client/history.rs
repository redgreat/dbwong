use crate::{App, Error, Result, identity};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Filter {
    before: Option<String>,
}

pub async fn list(
    State(app): State<App>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
) -> Result<impl IntoResponse> {
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    if filter
        .before
        .as_deref()
        .is_some_and(|id| !crate::valid_id(id, "QH"))
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let rows=db.query("SELECT h.id,h.connection_id,pgp_sym_decrypt(h.encrypted_statement,$3),h.mode,h.status,h.request_id,to_json(h.createdat)::text,c.name,h.row_count,h.elapsed_ms
      FROM query_histories h LEFT JOIN connections c ON c.id=h.connection_id
      WHERE h.account_id=$1 AND h.deleted IS FALSE AND ($2::char(12) IS NULL OR h.id<$2)
      ORDER BY h.id DESC LIMIT 26",&[&actor,&filter.before,app.key.as_ref()]).await?;
    let entries:Vec<_>=rows.iter().take(25).map(|row|json!({
        "id":row.get::<_,String>(0),"connection":row.get::<_,String>(1),"sql":row.get::<_,String>(2),
        "mode":row.get::<_,String>(3),"status":row.get::<_,String>(4),"request":row.get::<_,Option<String>>(5),
        "created_at":row.get::<_,String>(6).trim_matches('"'),"name":row.get::<_,Option<String>>(7),
        "row_count":row.get::<_,Option<i32>>(8),"elapsed_ms":row.get::<_,Option<i32>>(9)
    })).collect();
    let next_before = (rows.len() > 25).then(|| rows[24].get::<_, String>(0));
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"entries":entries,"next_before":next_before})),
    ))
}
