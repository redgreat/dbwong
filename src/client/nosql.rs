use crate::{App, Error, Result, identity};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use futures_util::{StreamExt, TryStreamExt};
use mongodb::bson::{self, Document};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};

const PAGE_SIZE: usize = 50;

#[derive(Deserialize)]
pub struct Request {
    connection: String,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Collections,
    Indexes {
        collection: String,
    },
    Documents {
        collection: String,
        #[serde(default)]
        filter: Document,
        projection: Option<Document>,
        sort: Option<Document>,
        #[serde(default)]
        offset: u64,
    },
    Keys {
        pattern: Option<String>,
        #[serde(default)]
        cursor: String,
    },
    Key {
        key: String,
        #[serde(default)]
        cursor: String,
    },
}

impl Operation {
    fn engine(&self) -> &'static str {
        match self {
            Self::Collections | Self::Indexes { .. } | Self::Documents { .. } => "mongo",
            Self::Keys { .. } | Self::Key { .. } => "redis",
        }
    }

    fn validate(&self) -> bool {
        match self {
            Self::Collections => true,
            Self::Indexes { collection } => valid_name(collection),
            Self::Documents {
                collection,
                filter,
                projection,
                sort,
                offset,
            } => {
                valid_name(collection)
                    && *offset <= 100_000
                    && safe_document(filter)
                    && projection.as_ref().is_none_or(safe_document)
                    && sort.as_ref().is_none_or(safe_document)
            }
            Self::Keys { pattern, cursor } => {
                (cursor.is_empty() || cursor.parse::<u64>().is_ok())
                    && pattern.as_ref().is_none_or(|s| s.len() <= 512)
            }
            Self::Key { key, cursor } => {
                key.len() <= 4096 && (cursor.is_empty() || cursor.parse::<u64>().is_ok())
            }
        }
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !name.contains('\0')
}

fn safe_document(document: &Document) -> bool {
    document.iter().all(|(key, value)| {
        !matches!(key.as_str(), "$where" | "$function" | "$accumulator") && safe_value(value)
    })
}

fn safe_value(value: &bson::Bson) -> bool {
    match value {
        bson::Bson::Document(document) => safe_document(document),
        bson::Bson::Array(items) => items.iter().all(safe_value),
        bson::Bson::JavaScriptCode(_) | bson::Bson::JavaScriptCodeWithScope(_) => false,
        _ => true,
    }
}

pub async fn browse(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    if !input.operation.validate() || !crate::valid_id(&input.connection, "CN") {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let source = super::access::source(&app, peer, &headers);
    let row = super::access::target(
        &db,
        &actor,
        &input.connection,
        &source,
        Some(app.key.as_str()),
        None,
    )
    .await?
    .ok_or(Error(StatusCode::FORBIDDEN))?;
    if row.get::<_, String>(0) != input.operation.engine() {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let dsn: String = row.get(1);
    let request: String = db
        .query_one(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
         VALUES($1,'query.start',$2::char(12)::text,$2) RETURNING id",
            &[&actor, &input.connection],
        )
        .await?
        .get(0);
    let result = tokio::time::timeout(Duration::from_secs(6), run(&dsn, input.operation)).await;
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
    match result {
        Ok(Ok(value)) => Ok(Json(json!({"request":request,"data":value}))),
        Ok(Err(_)) => Err(Error(StatusCode::UNPROCESSABLE_ENTITY)),
        Err(_) => Err(Error(StatusCode::GATEWAY_TIMEOUT)),
    }
}

type DriverError = Box<dyn std::error::Error + Send + Sync>;

async fn run(dsn: &str, operation: Operation) -> std::result::Result<Value, DriverError> {
    match operation {
        Operation::Collections | Operation::Indexes { .. } | Operation::Documents { .. } => {
            mongo(dsn, operation).await
        }
        Operation::Keys { .. } | Operation::Key { .. } => redis(dsn, operation).await,
    }
}

async fn mongo(dsn: &str, operation: Operation) -> std::result::Result<Value, DriverError> {
    let client = mongodb::Client::with_uri_str(dsn).await?;
    let database = client.default_database().ok_or("no default database")?;
    match operation {
        Operation::Collections => {
            let names = database.list_collection_names().await?;
            Ok(
                json!({"database":database.name(),"items":names.iter().take(100).collect::<Vec<_>>(),"truncated":names.len()>100}),
            )
        }
        Operation::Indexes { collection } => {
            let indexes: Vec<_> = database
                .collection::<Document>(&collection)
                .list_indexes()
                .await?
                .take(PAGE_SIZE)
                .try_collect()
                .await?;
            Ok(json!({"items":indexes}))
        }
        Operation::Documents {
            collection,
            filter,
            projection,
            sort,
            offset,
        } => {
            let collection = database.collection::<Document>(&collection);
            let mut find = collection
                .find(filter)
                .limit((PAGE_SIZE + 1) as i64)
                .skip(offset)
                .max_time(Duration::from_secs(4));
            if let Some(projection) = projection {
                find = find.projection(projection);
            }
            if let Some(sort) = sort {
                find = find.sort(sort);
            }
            let mut cursor = find.await?;
            let mut items = Vec::new();
            let mut bytes = 0;
            let mut has_more = false;
            while let Some(document) = cursor.try_next().await? {
                if items.len() == PAGE_SIZE {
                    has_more = true;
                    break;
                }
                let value = bson::Bson::Document(document).into_canonical_extjson();
                bytes += serde_json::to_vec(&value)?.len();
                if bytes > 1_048_576 {
                    if items.is_empty() {
                        return Err("document exceeds response budget".into());
                    }
                    has_more = true;
                    break;
                }
                items.push(value);
            }
            let next = has_more.then(|| offset + items.len() as u64);
            Ok(json!({"items":items,"next_offset":next}))
        }
        _ => unreachable!(),
    }
}

async fn redis(dsn: &str, operation: Operation) -> std::result::Result<Value, DriverError> {
    let mut connection = redis::Client::open(dsn)?
        .get_multiplexed_async_connection()
        .await?;
    let preview =
        |bytes: Vec<u8>| String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).into_owned();
    match operation {
        Operation::Keys { pattern, cursor } => {
            let cursor = cursor.parse::<u64>().unwrap_or(0);
            let (next, keys): (u64, Vec<Vec<u8>>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(pattern.as_deref().unwrap_or("*"))
                .arg("COUNT")
                .arg(PAGE_SIZE)
                .query_async(&mut connection)
                .await?;
            let items: Vec<_> = keys
                .into_iter()
                .filter_map(|key| String::from_utf8(key).ok())
                .collect();
            Ok(json!({"next_cursor":next.to_string(),"items":items}))
        }
        Operation::Key { key, cursor } => {
            let cursor = cursor.parse::<u64>().unwrap_or(0);
            if cursor > i64::MAX as u64 - PAGE_SIZE as u64 {
                return Err("invalid cursor".into());
            }
            let kind: String = redis::cmd("TYPE")
                .arg(&key)
                .query_async(&mut connection)
                .await?;
            let ttl: i64 = redis::cmd("TTL")
                .arg(&key)
                .query_async(&mut connection)
                .await?;
            let mut next = None;
            let items = if ttl == -2 || kind == "none" {
                json!([])
            } else {
                match kind.as_str() {
                    "string" => {
                        let value: Vec<u8> = redis::cmd("GETRANGE")
                            .arg(&key)
                            .arg(0)
                            .arg(4095)
                            .query_async(&mut connection)
                            .await?;
                        json!([preview(value)])
                    }
                    "list" | "zset" => {
                        let command = if kind == "list" { "LRANGE" } else { "ZRANGE" };
                        let values: Vec<Vec<u8>> = redis::cmd(command)
                            .arg(&key)
                            .arg(cursor)
                            .arg(cursor + PAGE_SIZE as u64 - 1)
                            .query_async(&mut connection)
                            .await?;
                        if values.len() == PAGE_SIZE {
                            next = Some((cursor + PAGE_SIZE as u64).to_string());
                        }
                        json!(values.into_iter().map(preview).collect::<Vec<_>>())
                    }
                    "hash" | "set" => {
                        let command = if kind == "hash" { "HSCAN" } else { "SSCAN" };
                        let (index, values): (u64, Vec<Vec<u8>>) = redis::cmd(command)
                            .arg(&key)
                            .arg(cursor)
                            .arg("COUNT")
                            .arg(PAGE_SIZE)
                            .query_async(&mut connection)
                            .await?;
                        if index != 0 {
                            next = Some(index.to_string());
                        }
                        if kind == "hash" {
                            let mut pairs = Vec::new();
                            let mut values = values.into_iter();
                            while let (Some(field), Some(value)) = (values.next(), values.next()) {
                                pairs.push([preview(field), preview(value)]);
                            }
                            json!(pairs)
                        } else {
                            json!(values.into_iter().map(preview).collect::<Vec<_>>())
                        }
                    }
                    _ => json!([]),
                }
            };
            Ok(json!({"type":kind,"ttl":ttl,"items":items,"next_cursor":next}))
        }
        _ => unreachable!(),
    }
}
