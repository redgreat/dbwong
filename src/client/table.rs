use crate::{App, Error, Result, identity, services::postgres};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};

#[derive(Deserialize)]
pub struct TableRequest {
    connection: String,
    pub(super) schema: String,
    pub(super) table: String,
    #[serde(flatten)]
    pub(super) operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Operation {
    Browse {
        #[serde(default)]
        offset: i64,
        #[serde(default = "default_page_limit")]
        limit: i64,
        sort: Option<String>,
        #[serde(default)]
        descending: bool,
        filter_column: Option<String>,
        filter: Option<String>,
    },
    Edit {
        action: Action,
        values: Option<String>,
        original: Option<String>,
        #[serde(default)]
        apply: bool,
    },
    /// 单元格级批量编辑：一次事务内更新多行的单个字段。
    Patch { changes: Vec<CellChange> },
}

#[derive(Deserialize)]
pub(super) struct CellChange {
    pub(super) original: String,
    pub(super) column: String,
    pub(super) value: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Insert,
    Update,
    Delete,
}

fn identifier(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn default_page_limit() -> i64 {
    50
}
fn valid_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.contains('\0')
}

pub async fn handle(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<TableRequest>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    if !crate::valid_id(&input.connection, "CN")
        || !valid_name(&input.schema)
        || !valid_name(&input.table)
    {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let source = super::access::source(&app, peer, &headers);
    let target = super::access::target(
        &db,
        &actor,
        &input.connection,
        &source,
        Some(app.key.as_str()),
        None,
    )
    .await?
    .ok_or(Error(StatusCode::FORBIDDEN))?;
    let engine: String = target.get(0);
    if !matches!(engine.as_str(), "postgres" | "mysql" | "mssql") {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let edit = matches!(
        input.operation,
        Operation::Edit { .. } | Operation::Patch { .. }
    );
    let may_edit = target.get::<_, i32>(2) >= 2 && target.get::<_, String>(3) == "test";
    if edit && !may_edit {
        return Err(Error(StatusCode::FORBIDDEN));
    }
    let dsn: String = target.get(1);
    let request: String = db
        .query_one(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
      VALUES($1,'query.start',$2::char(12)::text,$2) RETURNING id",
            &[&actor, &input.connection],
        )
        .await?
        .get(0);
    let result = tokio::time::timeout(Duration::from_secs(6), async {
        if engine == "postgres" {
            perform(&dsn, &input, may_edit).await
        } else {
            super::portable_table::perform(&dsn, &input, may_edit, engine == "mysql").await
        }
    })
    .await;
    if let Ok(Ok(value)) = &result {
        if let Some(sql) = value
            .get("sql")
            .and_then(Value::as_str)
            .filter(|_| value.get("affected").is_some())
        {
            db.execute(
                "INSERT INTO query_histories(account_id,connection_id,encrypted_statement,mode,status,request_id,createduser)
                 VALUES($1,$2,pgp_sym_encrypt($3,$4,'cipher-algo=aes256'),'write','ok',$5,$1::char(12)::text)",
                &[&actor, &input.connection, &sql, app.key.as_ref(), &request],
            ).await?;
        }
    }
    let status = match &result {
        Ok(Ok(_)) => "query.ok",
        Ok(Err(_)) => "query.failed",
        Err(_) => "query.timeout",
    };
    db.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id) VALUES($1,$2,$3,$4)",
        &[&actor, &status, &request, &input.connection],
    )
    .await?;
    result
        .map_err(|_| Error(StatusCode::GATEWAY_TIMEOUT))?
        .map(|value| Json(json!({"request":request,"data":value})))
}

async fn perform(dsn: &str, input: &TableRequest, may_edit: bool) -> Result<Value> {
    let mut client = postgres::connect(dsn)
        .await
        .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
    let apply = matches!(
        input.operation,
        Operation::Edit { apply: true, .. } | Operation::Patch { .. }
    );
    let tx = client
        .build_transaction()
        .read_only(!apply)
        .start()
        .await
        .map_err(target_error)?;
    tx.batch_execute("SET LOCAL statement_timeout='4s'; SET LOCAL lock_timeout='2s'")
        .await
        .map_err(target_error)?;
    let qualified = format!("{}.{}", identifier(&input.schema), identifier(&input.table));
    let columns=tx.query("SELECT a.attname::text,a.attgenerated='',a.attidentity <> 'a',
        EXISTS(SELECT 1 FROM pg_catalog.pg_index i WHERE i.indrelid=c.oid AND i.indisprimary AND a.attnum=ANY(i.indkey))
        FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON c.oid=a.attrelid
        JOIN pg_catalog.pg_namespace s ON s.oid=c.relnamespace
        WHERE s.nspname=$1 AND c.relname=$2 AND c.relkind IN ('r','p') AND a.attnum>0 AND NOT a.attisdropped
        ORDER BY a.attnum", &[&input.schema,&input.table]).await.map_err(target_error)?;
    if columns.is_empty() {
        return Err(Error(StatusCode::NOT_FOUND));
    }
    let columns: Vec<_> = columns
        .iter()
        .map(|r| {
            (
                r.get::<_, String>(0),
                r.get::<_, bool>(1) && r.get::<_, bool>(2),
                r.get::<_, bool>(3),
            )
        })
        .collect();
    let keys: Vec<_> = columns
        .iter()
        .filter(|(_, _, pk)| *pk)
        .map(|(name, _, _)| name.as_str())
        .collect();
    match &input.operation {
        Operation::Browse {
            offset,
            limit,
            sort,
            descending,
            filter_column,
            filter,
        } => {
            if !(0..=100_000).contains(offset)
                || !(1..=200).contains(limit)
                || filter.as_ref().is_some_and(|text| text.len() > 2048)
            {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let check = |name: &str| columns.iter().any(|(field, _, _)| field == name);
            let predicate = match filter_column {
                Some(name) if check(name) => format!(
                    "WHERE strpos(COALESCE(t.{}::text,''),$1::text)>0",
                    identifier(name)
                ),
                Some(_) => return Err(Error(StatusCode::BAD_REQUEST)),
                None => "WHERE $1::text IS NOT NULL".into(),
            };
            let direction = if *descending { "DESC" } else { "ASC" };
            let mut ordering = Vec::new();
            if let Some(name) = sort {
                if !check(name) {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                ordering.push(format!("t.{} {direction}", identifier(name)));
            }
            for key in &keys {
                if sort.as_deref() != Some(key) {
                    ordering.push(format!("t.{}", identifier(key)));
                }
            }
            let order = if ordering.is_empty() {
                "ORDER BY t.ctid".into()
            } else {
                format!("ORDER BY {}", ordering.join(", "))
            };
            let text = filter.as_deref().unwrap_or("");
            let page = *limit as usize;
            let sql = format!(
                "SELECT to_jsonb(t)::text FROM {qualified} t {predicate} {order} LIMIT {} OFFSET $2",
                page + 1
            );
            let raw = tx
                .query(&sql, &[&text, offset])
                .await
                .map_err(target_error)?;
            let items: Vec<String> = raw.iter().take(page).map(|row| row.get(0)).collect();
            Ok(
                json!({"columns":columns,"items":items,"next_offset":(raw.len()>page).then(||offset+page as i64),"page_limit":page,
                "editable":may_edit&&!keys.is_empty()}),
            )
        }
        Operation::Edit {
            action,
            values,
            original,
            apply,
        } => {
            if keys.is_empty() {
                return Err(Error(StatusCode::FORBIDDEN));
            }
            let values = values.as_deref().unwrap_or("{}");
            let original = original.as_deref().unwrap_or("{}");
            let fields = parse_object(values)?;
            let before = parse_object(original)?;
            if !matches!(action, Action::Insert)
                && keys
                    .iter()
                    .any(|key| before.get(*key).is_none_or(Value::is_null))
            {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            if !matches!(action, Action::Delete)
                && (fields.is_empty()
                    || fields.keys().any(|field| {
                        !columns
                            .iter()
                            .any(|(name, editable, _)| name == field && *editable)
                    }))
            {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let names = fields
                .keys()
                .map(|field| identifier(field))
                .collect::<Vec<_>>();
            let predicate = keys
                .iter()
                .map(|field| {
                    format!(
                        "(to_jsonb(t)->{}) = ($1::text::jsonb->{})",
                        sql_string(field),
                        sql_string(field)
                    )
                })
                .collect::<Vec<_>>()
                .join(" AND ");
            let sql=match action {
                Action::Insert=>format!("INSERT INTO {qualified} ({}) SELECT {} FROM jsonb_populate_record(NULL::{qualified},$1::text::jsonb) AS p",
                    names.join(", "),names.iter().map(|n|format!("p.{n}")).collect::<Vec<_>>().join(", ")),
                Action::Update=>format!("UPDATE {qualified} t SET {} FROM jsonb_populate_record(NULL::{qualified},$2::text::jsonb) p
                    WHERE {predicate} AND to_jsonb(t)=$1::text::jsonb",
                    names.iter().map(|n|format!("{n}=p.{n}")).collect::<Vec<_>>().join(", ")),
                Action::Delete=>format!("DELETE FROM {qualified} t WHERE {predicate} AND to_jsonb(t)=$1::text::jsonb"),
            };
            if !apply {
                return Ok(json!({"sql":sql}));
            }
            let affected = match action {
                Action::Insert => tx.execute(&sql, &[&values]).await,
                Action::Update => tx.execute(&sql, &[&original, &values]).await,
                Action::Delete => tx.execute(&sql, &[&original]).await,
            }
            .map_err(target_error)?;
            if affected != 1 {
                return Err(Error(StatusCode::CONFLICT));
            }
            tx.commit().await.map_err(target_error)?;
            Ok(json!({"sql":sql,"affected":affected}))
        }
        Operation::Patch { changes } => {
            if keys.is_empty() || changes.is_empty() || changes.len() > 200 {
                return Err(Error(StatusCode::BAD_REQUEST));
            }
            let mut affected_total = 0u64;
            for change in changes {
                let name = change.column.as_str();
                if !columns
                    .iter()
                    .any(|(column, editable, _)| column == name && *editable)
                {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                let before = parse_object(&change.original)?;
                if keys
                    .iter()
                    .any(|key| before.get(*key).is_none_or(Value::is_null))
                {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                let predicate = keys
                    .iter()
                    .map(|field| {
                        format!(
                            "(to_jsonb(t)->{}) = ($1::text::jsonb->{})",
                            sql_string(field),
                            sql_string(field)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let mut fields = serde_json::Map::new();
                fields.insert(
                    name.to_string(),
                    match &change.value {
                        Some(value) => Value::String(value.clone()),
                        None => Value::Null,
                    },
                );
                let values =
                    serde_json::to_string(&Value::Object(fields)).map_err(|_| Error(StatusCode::BAD_REQUEST))?;
                let quoted = identifier(name);
                let sql = format!(
                    "UPDATE {qualified} t SET {quoted}=p.{quoted}
                     FROM jsonb_populate_record(NULL::{qualified},$2::text::jsonb) p
                     WHERE {predicate} AND to_jsonb(t)=$1::text::jsonb"
                );
                let affected = tx
                    .execute(&sql, &[&change.original, &values])
                    .await
                    .map_err(target_error)?;
                if affected != 1 {
                    return Err(Error(StatusCode::CONFLICT));
                }
                affected_total += affected;
            }
            tx.commit().await.map_err(target_error)?;
            Ok(json!({"affected":affected_total,"changed":changes.len() as u64}))
        }
    }
}

// Use an escaped dollar-quoted literal only for catalog-derived key names.
fn sql_string(value: &str) -> String {
    let delimiter_index = (0..)
        .find(|i| !value.contains(&format!("$dbw{i}$")))
        .unwrap();
    let delimiter = format!("$dbw{delimiter_index}$");
    format!("{delimiter}{value}{delimiter}")
}
pub(super) fn parse_object(value: &str) -> Result<serde_json::Map<String, Value>> {
    if value.len() > 65536 {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    serde_json::from_str(value).map_err(|_| Error(StatusCode::BAD_REQUEST))
}
fn target_error(_: tokio_postgres::Error) -> Error {
    Error(StatusCode::UNPROCESSABLE_ENTITY)
}
