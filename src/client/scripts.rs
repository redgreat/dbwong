use crate::{App, Error, Result, identity};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Filter {
    before: Option<String>,
    q: Option<String>,
    engine: Option<String>,
}

async fn list(
    state: App,
    headers: HeaderMap,
    filter: Filter,
    admin: bool,
) -> Result<impl IntoResponse> {
    let db = state.db().await?;
    let actor = identity(&db, &headers, admin).await?;
    let before = filter.before;
    if before
        .as_deref()
        .is_some_and(|id| !crate::valid_id(id, "SC"))
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let q = filter.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > 160)
        || filter
            .engine
            .as_deref()
            .is_some_and(|engine| !matches!(engine, "postgres" | "mysql" | "mssql"))
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let owner = (!admin).then_some(&actor);
    let rows = db.query(
        "SELECT s.id,a.name,s.title,s.engine,max(r.revision) FROM scripts s
         JOIN accounts a ON a.id=s.owner_id JOIN script_revisions r ON r.script_id=s.id
         WHERE ($1::char(12) IS NULL OR s.id<$1) AND NOT s.deleted AND NOT r.deleted AND ($2::char(12) IS NULL OR s.owner_id=$2)
           AND ($3::text IS NULL OR strpos(lower(s.title),lower($3)) > 0
                OR ($2::char(12) IS NULL AND strpos(lower(a.name),lower($3)) > 0))
           AND ($4::text IS NULL OR s.engine=$4)
         GROUP BY s.id,a.name ORDER BY s.id DESC LIMIT 26",
        &[&before,&owner,&q,&filter.engine],
    ).await?;
    let entries: Vec<_> = rows.iter().take(25).map(|row| json!({
        "id":row.get::<_,String>(0),"owner":row.get::<_,String>(1),"title":row.get::<_,String>(2),
        "engine":row.get::<_,String>(3),"revision":row.get::<_,i32>(4)
    })).collect();
    let next = (rows.len() > 25).then(|| rows[24].get::<_, String>(0));
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"entries":entries,"next_before":next})),
    ))
}

pub async fn mine(
    State(app): State<App>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
) -> Result<impl IntoResponse> {
    list(app, headers, filter, false).await
}
pub async fn all(
    State(app): State<App>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
) -> Result<impl IntoResponse> {
    list(app, headers, filter, true).await
}

#[derive(Deserialize)]
pub struct RevisionFilter {
    before: Option<i32>,
}

pub async fn revisions(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(filter): Query<RevisionFilter>,
) -> Result<impl IntoResponse> {
    revision_catalog(app, headers, id, filter, false).await
}

pub async fn admin_revisions(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(filter): Query<RevisionFilter>,
) -> Result<impl IntoResponse> {
    revision_catalog(app, headers, id, filter, true).await
}

async fn revision_catalog(
    app: App,
    headers: HeaderMap,
    id: String,
    filter: RevisionFilter,
    admin: bool,
) -> Result<impl IntoResponse> {
    let mut db = app.db().await?;
    let actor = identity(&db, &headers, admin).await?;
    let owner = (!admin).then_some(&actor);
    if !crate::valid_id(&id, "SC") || filter.before.is_some_and(|before| before < 1) {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let tx = db.transaction().await?;
    let rows = tx
        .query(
            "SELECT r.revision,r.title,extract(epoch FROM r.createdat)::double precision
         FROM scripts s LEFT JOIN LATERAL (
             SELECT revision,title,createdat FROM script_revisions
             WHERE script_id=s.id AND NOT deleted AND ($3::integer IS NULL OR revision<$3)
             ORDER BY revision DESC LIMIT 26
         ) r ON true
         WHERE s.id=$1 AND ($2::char(12) IS NULL OR s.owner_id=$2) AND NOT s.deleted
         ORDER BY r.revision DESC",
            &[&id, &owner, &filter.before],
        )
        .await?;
    if rows.is_empty() {
        return Err(Error(StatusCode::NOT_FOUND));
    }
    if admin {
        tx.execute(
            "INSERT INTO admin_events(actor_id,action,subject) VALUES($1,'script.catalog',$2)",
            &[&actor, &id],
        )
        .await?;
    }
    tx.commit().await?;
    let entries: Vec<_> = rows
        .iter()
        .take(25)
        .filter_map(|row| {
            row.get::<_, Option<i32>>(0).map(|revision| json!({
            "revision":revision,"title":row.get::<_,String>(1),"created_at":row.get::<_,f64>(2)
        }))
        })
        .collect();
    let next = (rows.len() > 25).then(|| rows[24].get::<_, i32>(0));
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"entries":entries,"next_before":next})),
    ))
}

async fn revision(
    app: App,
    headers: HeaderMap,
    id: String,
    version: Option<i32>,
    admin: bool,
) -> Result<impl IntoResponse> {
    let mut db = app.db().await?;
    let actor = identity(&db, &headers, admin).await?;
    let owner = (!admin).then_some(&actor);
    let tx = db.transaction().await?;
    let row = tx.query_opt("SELECT r.title,s.engine,r.body,r.revision FROM scripts s JOIN script_revisions r ON r.script_id=s.id
        WHERE s.id=$1 AND ($2::int IS NULL OR r.revision=$2) AND NOT s.deleted AND NOT r.deleted AND ($3::char(12) IS NULL OR s.owner_id=$3)
        ORDER BY r.revision DESC LIMIT 1", &[&id,&version,&owner])
        .await?.ok_or(Error(StatusCode::NOT_FOUND))?;
    if admin {
        tx.execute(
            "INSERT INTO admin_events(actor_id,action,subject) VALUES($1,'script.inspect',$2)",
            &[&actor, &id],
        )
        .await?;
    }
    tx.commit().await?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "title":row.get::<_,String>(0),"engine":row.get::<_,String>(1),"body":row.get::<_,String>(2),"revision":row.get::<_,i32>(3)
        })),
    ))
}

pub async fn read(
    State(app): State<App>,
    headers: HeaderMap,
    Path((id, version)): Path<(String, i32)>,
) -> Result<impl IntoResponse> {
    revision(app, headers, id, Some(version), false).await
}
pub async fn latest(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse> {
    revision(app, headers, id, None, false).await
}
pub async fn inspect(
    State(app): State<App>,
    headers: HeaderMap,
    Path((id, version)): Path<(String, i32)>,
) -> Result<impl IntoResponse> {
    revision(app, headers, id, Some(version), true).await
}

#[derive(Deserialize)]
pub struct Save {
    id: Option<String>,
    base_revision: Option<i32>,
    title: String,
    engine: String,
    body: String,
}

pub async fn save(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<Save>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let title = input.title.trim();
    if title.is_empty()
        || title.chars().count() > 160
        || input.body.trim().is_empty()
        || input.body.len() > 1_048_576
        || !matches!(input.engine.as_str(), "mysql" | "postgres" | "mssql")
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let mut db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let tx = db.transaction().await?;
    let (id, version) = if let Some(id) = input.id {
        let row = tx
            .query_opt(
                "SELECT engine FROM scripts WHERE id=$1 AND owner_id=$2 AND NOT deleted FOR UPDATE",
                &[&id, &actor],
            )
            .await?
            .ok_or(Error(StatusCode::NOT_FOUND))?;
        if row.get::<_, String>(0) != input.engine {
            return Err(Error(StatusCode::BAD_REQUEST));
        }
        let current: i32 = tx
            .query_one(
                "SELECT max(revision) FROM script_revisions WHERE script_id=$1",
                &[&id],
            )
            .await?
            .get(0);
        if input.base_revision != Some(current) {
            return Err(Error(StatusCode::CONFLICT));
        }
        tx.execute("UPDATE scripts SET title=$2 WHERE id=$1", &[&id, &title])
            .await?;
        (id, current + 1)
    } else {
        let id = tx
            .query_one(
                "INSERT INTO scripts(owner_id,title,engine) VALUES($1,$2,$3) RETURNING id",
                &[&actor, &title, &input.engine],
            )
            .await?
            .get(0);
        (id, 1)
    };
    tx.execute(
        "INSERT INTO script_revisions(script_id,revision,title,body) VALUES($1,$2,$3,$4)",
        &[&id, &version, &title, &input.body],
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"revision":version})))
}
