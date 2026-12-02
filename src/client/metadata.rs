use crate::{App, Result, client::query};
use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::Value;
use std::net::SocketAddr;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Namespaces {
        connection: String,
    },
    Objects {
        connection: String,
        schema: String,
    },
    Columns {
        connection: String,
        schema: String,
        object: String,
    },
    Indexes {
        connection: String,
        schema: String,
        object: String,
    },
    Search {
        connection: String,
        term: String,
    },
}

pub async fn browse(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let valid = |name: &str| !name.is_empty() && name.len() <= 512 && !name.contains('\0');
    let valid_term = |term: &str| term.trim().len() >= 1 && term.len() <= 200 && !term.contains('\0');
    match &input {
        Request::Objects { schema, .. } if !valid(schema) => {
            return Err(crate::Error(axum::http::StatusCode::BAD_REQUEST));
        }
        Request::Columns { schema, object, .. } | Request::Indexes { schema, object, .. }
            if !valid(schema) || !valid(object) =>
        {
            return Err(crate::Error(axum::http::StatusCode::BAD_REQUEST));
        }
        Request::Search { term, .. } if !valid_term(term) => {
            return Err(crate::Error(axum::http::StatusCode::BAD_REQUEST));
        }
        _ => {}
    }
    let connection = match &input {
        Request::Namespaces { connection }
        | Request::Objects { connection, .. }
        | Request::Columns { connection, .. }
        | Request::Indexes { connection, .. }
        | Request::Search { connection, .. } => connection,
    };
    let db = app.db().await?;
    let actor = crate::identity(&db, &headers, false).await?;
    let source = super::access::source(&app, peer, &headers);
    let selected = super::access::target(&db, &actor, connection, &source, None, None)
        .await?
        .ok_or(crate::Error(axum::http::StatusCode::FORBIDDEN))?;
    let engine: String = selected.get(0);
    drop(db);
    if matches!(engine.as_str(), "mysql" | "mssql") {
        let statement = other_sql(&input, &engine);
        return query::execute(
            app,
            peer,
            headers,
            connection.clone(),
            &statement,
            &[],
            None,
        )
        .await;
    }
    match input {
        Request::Namespaces { connection } => query::execute(app, peer, headers, connection,
            "SELECT schema_name FROM information_schema.schemata
             WHERE schema_name NOT IN ('pg_catalog','information_schema')
               AND schema_name NOT LIKE 'pg_toast%' AND schema_name NOT LIKE 'pg_temp_%' ORDER BY schema_name", &[], None).await,
        Request::Objects { connection, schema } => query::execute(app, peer, headers, connection,
            "SELECT table_name,table_type FROM information_schema.tables WHERE table_schema=$1 ORDER BY table_name",
            &[&schema], None).await,
        Request::Columns { connection, schema, object } => query::execute(app, peer, headers, connection,
            "SELECT c.column_name,c.data_type,c.is_nullable,
               EXISTS(SELECT 1 FROM information_schema.table_constraints t
                      JOIN information_schema.key_column_usage k USING(constraint_catalog,constraint_schema,constraint_name,table_catalog,table_schema,table_name)
                      WHERE t.constraint_type='PRIMARY KEY' AND k.table_schema=c.table_schema AND k.table_name=c.table_name AND k.column_name=c.column_name) AS primary_key
             FROM information_schema.columns c WHERE c.table_schema=$1 AND c.table_name=$2 ORDER BY c.ordinal_position",
            &[&schema,&object], None).await,
        Request::Search { connection, term } => query::execute(app, peer, headers, connection,
            "SELECT table_schema,table_name,table_type FROM information_schema.tables
             WHERE table_schema NOT IN ('pg_catalog','information_schema')
               AND table_schema NOT LIKE 'pg_toast%' AND table_schema NOT LIKE 'pg_temp_%'
               AND table_name ILIKE '%'||$1||'%' ORDER BY table_schema,table_name LIMIT 200",
            &[&term], None).await,
        Request::Indexes { connection, schema, object } => query::execute(app, peer, headers, connection,
            "SELECT i.indexname,i.indexdef FROM pg_catalog.pg_indexes i
              WHERE i.schemaname=$1 AND i.tablename=$2 AND EXISTS (
                SELECT 1 FROM information_schema.tables t WHERE t.table_schema=$1 AND t.table_name=$2)
              ORDER BY i.indexname", &[&schema,&object], None).await,
    }
}

fn other_sql(input: &Request, engine: &str) -> String {
    fn literal(text: &str, engine: &str) -> String {
        if text.is_empty() {
            return "''".into();
        }
        if engine == "mysql" {
            let hex: String = text
                .as_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            format!("CONVERT(0x{hex} USING utf8mb4)")
        } else {
            let hex: String = text
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .map(|byte| format!("{byte:02x}"))
                .collect();
            format!("CONVERT(nvarchar(max),0x{hex})")
        }
    }
    match input {
        Request::Namespaces { .. } => {
            if engine == "mysql" {
                "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA ORDER BY SCHEMA_NAME".into()
            } else {
                "SELECT name FROM sys.schemas WHERE schema_id BETWEEN 1 AND 16383 ORDER BY name"
                    .into()
            }
        }
        Request::Objects { schema, .. } => {
            let schema = literal(schema, engine);
            format!(
                "SELECT TABLE_NAME,TABLE_TYPE FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_SCHEMA={schema} ORDER BY TABLE_NAME"
            )
        }
        Request::Columns { schema, object, .. } => {
            let schema = literal(schema, engine);
            let object = literal(object, engine);
            let pk = if engine == "mysql" {
                "CASE WHEN c.COLUMN_KEY='PRI' THEN 'true' ELSE 'false' END"
            } else {
                "CASE WHEN EXISTS(SELECT 1 FROM INFORMATION_SCHEMA.TABLE_CONSTRAINTS t
                    JOIN INFORMATION_SCHEMA.KEY_COLUMN_USAGE k ON k.CONSTRAINT_SCHEMA=t.CONSTRAINT_SCHEMA AND k.CONSTRAINT_NAME=t.CONSTRAINT_NAME
                    WHERE t.CONSTRAINT_TYPE='PRIMARY KEY' AND k.TABLE_SCHEMA=c.TABLE_SCHEMA AND k.TABLE_NAME=c.TABLE_NAME
                    AND k.COLUMN_NAME=c.COLUMN_NAME) THEN 'true' ELSE 'false' END"
            };
            format!("SELECT c.COLUMN_NAME,c.DATA_TYPE,c.IS_NULLABLE,{pk} AS primary_key
                FROM INFORMATION_SCHEMA.COLUMNS c WHERE c.TABLE_SCHEMA={schema} AND c.TABLE_NAME={object} ORDER BY c.ORDINAL_POSITION")
        }
        Request::Indexes { schema, object, .. } => {
            let schema = literal(schema, engine);
            let object = literal(object, engine);
            if engine == "mysql" {
                format!("SELECT INDEX_NAME,COLUMN_NAME FROM INFORMATION_SCHEMA.STATISTICS
                    WHERE TABLE_SCHEMA={schema} AND TABLE_NAME={object} ORDER BY INDEX_NAME,SEQ_IN_INDEX")
            } else {
                format!("SELECT i.name,c.name FROM sys.indexes i
                    JOIN sys.objects o ON o.object_id=i.object_id JOIN sys.schemas s ON s.schema_id=o.schema_id
                    JOIN sys.index_columns k ON k.object_id=i.object_id AND k.index_id=i.index_id
                    JOIN sys.columns c ON c.object_id=k.object_id AND c.column_id=k.column_id
                    WHERE s.name={schema} AND o.name={object} ORDER BY i.name,k.index_column_id")
            }
        }
        Request::Search { term, .. } => {
            let term = literal(term, engine);
            if engine == "mysql" {
                format!(
                    "SELECT TABLE_SCHEMA,TABLE_NAME,TABLE_TYPE FROM INFORMATION_SCHEMA.TABLES
                     WHERE TABLE_SCHEMA NOT IN ('mysql','sys','information_schema','performance_schema')
                       AND TABLE_NAME LIKE CONCAT('%',{term},'%') ORDER BY TABLE_SCHEMA,TABLE_NAME LIMIT 200"
                )
            } else {
                format!(
                    "SELECT s.name,o.name,CASE o.type WHEN 'U' THEN 'BASE TABLE' WHEN 'V' THEN 'VIEW' ELSE o.type END
                     FROM sys.objects o JOIN sys.schemas s ON s.schema_id=o.schema_id
                     WHERE o.type IN ('U','V') AND o.name LIKE '%'+{term}+'%' ORDER BY s.name,o.name"
                )
            }
        }
    }
}
