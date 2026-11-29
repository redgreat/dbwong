use super::{App, Error, Result, identity};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};

const PAGE_SIZE: usize = 25;

#[derive(Deserialize)]
pub struct Filter {
    before: Option<String>,
    status: Option<ExecutionStatus>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExecutionStatus {
    NeedsReview,
}

#[derive(Serialize)]
struct Event {
    id: String,
    occurred_at: String,
    actor: String,
    action: String,
    subject: String,
    connection: Option<String>,
    request: Option<String>,
    status: Option<String>,
    sql: Option<String>,
}

#[derive(Serialize)]
pub struct AuditPage {
    events: Vec<Event>,
    next_before: Option<String>,
}

pub async fn admin_list(
    state: State<App>,
    headers: HeaderMap,
    filter: Query<Filter>,
) -> Result<impl IntoResponse> {
    let db = state.0.db().await?;
    identity(&db, &headers, true).await?;
    drop(db);
    list(state, headers, filter).await
}

pub async fn list(
    State(app): State<App>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
) -> Result<impl IntoResponse> {
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let is_admin: bool = db
        .query_one("SELECT admin FROM accounts WHERE id=$1", &[&actor])
        .await?
        .get(0);
    let owner = (!is_admin).then_some(actor);
    if filter
        .before
        .as_deref()
        .is_some_and(|id| !crate::valid_id(id, "AE"))
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let limit = (PAGE_SIZE + 1) as i64;
    let rows = db
        .query(
            "SELECT id, occurred_at, actor, action, subject, connection, request, status, sql
             FROM (
               SELECT e.id, trim(both chr(34) from to_json(e.createdat)::text) AS occurred_at,
                      a.name AS actor, e.action, e.subject, c.name AS connection,
                      CASE WHEN e.action IN ('probe.start','query.start','tool.start') THEN e.id::text
                           WHEN e.action IN ('probe.ok','probe.failed','probe.timeout',
                                             'query.ok','query.failed','query.timeout','query.cancelled','query.cancel_unconfirmed',
                                             'tool.ok','tool.failed','tool.timeout') THEN e.subject END AS request,
                      CASE
                        WHEN result.action IS NOT NULL THEN split_part(result.action,'.',2)
                        WHEN e.action IN ('probe.start','query.start','tool.start') THEN
                          CASE WHEN e.createdat <= now() - interval '30 seconds'
                               THEN 'needs_review' ELSE 'pending' END
                        WHEN e.action IN ('probe.ok','probe.failed','probe.timeout',
                                          'query.ok','query.failed','query.timeout','query.cancelled','query.cancel_unconfirmed',
                                          'tool.ok','tool.failed','tool.timeout')
                          THEN split_part(e.action,'.',2)
                      END AS status,
                      (SELECT pgp_sym_decrypt(h.encrypted_statement,$5) FROM query_histories h
                        WHERE NOT h.deleted AND h.account_id=e.actor_id AND h.request_id=e.id
                        ORDER BY h.id DESC LIMIT 1) AS sql
               FROM admin_events e
               JOIN accounts a ON a.id=e.actor_id
               LEFT JOIN connections c ON c.id=e.connection_id
               LEFT JOIN LATERAL (
                 SELECT r.action FROM admin_events r
                 WHERE e.action IN ('probe.start','query.start','tool.start')
                   AND r.subject=e.id::text AND r.actor_id=e.actor_id AND r.connection_id=e.connection_id
                   AND r.action IN ('probe.ok','probe.failed','probe.timeout',
                                    'query.ok','query.failed','query.timeout','query.cancelled','query.cancel_unconfirmed',
                                    'tool.ok','tool.failed','tool.timeout')
                   AND split_part(r.action,'.',1)=split_part(e.action,'.',1)
                 ORDER BY r.id DESC LIMIT 1
               ) result ON true
               WHERE ($4::char(12) IS NULL OR e.actor_id=$4) AND ($1::char(12) IS NULL OR e.id < $1) AND (NOT $3 OR (
                 e.action IN ('probe.start','query.start','tool.start')
                 AND e.createdat <= now() - interval '30 seconds'))
             ) AS events
             WHERE (NOT $3 OR status='needs_review')
             ORDER BY id DESC LIMIT $2",
            &[&filter.before, &limit, &filter.status.is_some(), &owner, app.key.as_ref()],
        )
        .await?;
    let has_more = rows.len() > PAGE_SIZE;
    let events: Vec<_> = rows
        .into_iter()
        .take(PAGE_SIZE)
        .map(|row| Event {
            id: row.get(0),
            occurred_at: row.get(1),
            actor: row.get(2),
            action: row.get(3),
            subject: row.get(4),
            connection: row.get(5),
            request: row.get(6),
            status: row.get(7),
            sql: row.get(8),
        })
        .collect();
    let next_before = has_more.then(|| events[PAGE_SIZE - 1].id.clone());
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(AuditPage {
            events,
            next_before,
        }),
    ))
}
