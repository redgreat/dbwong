//! Excel 导入导出。浏览器上传 XLSX，服务端在工作台授权范围内解析、校验并写入目标库，
//! 或把表/查询结果导出为 XLSX。所有接触目标库的调用先写审计开始事件。

use crate::{App, Error, Result, identity, services};
use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, Multipart, State},
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, net::SocketAddr, time::Duration};

const MAX_FILE: usize = 20 * 1024 * 1024;
const MAX_ROWS: usize = 200_000;
const PREVIEW_ROWS: usize = 50;
const EXPORT_PAGE_ROWS: usize = 100;
const EXPORT_TABLE_PAGE_ROWS: usize = 50;
const EXPORT_MAX_ROWS: usize = 270_000;
const EXPORT_SHEET_ROWS: usize = 90_000;
const MAX_ERRORS: usize = 50;
const XLSX_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

fn bad() -> Error {
    Error(StatusCode::BAD_REQUEST)
}

fn yes() -> bool {
    true
}

// ---------------------------------------------------------------------------
// 上传表单
// ---------------------------------------------------------------------------

struct Form {
    file: Option<Vec<u8>>,
    fields: Vec<(String, String)>,
}

impl Form {
    fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn flag(&self, name: &str) -> bool {
        self.get(name).is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        })
    }

    fn number<T: std::str::FromStr>(&self, name: &str, default: T) -> Result<T> {
        match self.get(name) {
            Some(text) if !text.trim().is_empty() => text
                .trim()
                .parse()
                .map_err(|_| Error(StatusCode::BAD_REQUEST)),
            _ => Ok(default),
        }
    }
}

async fn parse_form(mut multipart: Multipart) -> Result<Form> {
    let mut file = None;
    let mut fields = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| Error(StatusCode::BAD_REQUEST))?
    {
        let name = field.name().unwrap_or_default().to_string();
        if name == "file" {
            let bytes = field
                .bytes()
                .await
                .map_err(|_| Error(StatusCode::BAD_REQUEST))?;
            if bytes.len() > MAX_FILE {
                return Err(Error(StatusCode::PAYLOAD_TOO_LARGE));
            }
            file = Some(bytes.to_vec());
        } else {
            let text = field
                .text()
                .await
                .map_err(|_| Error(StatusCode::BAD_REQUEST))?;
            fields.push((name, text));
        }
    }
    Ok(Form { file, fields })
}

// ---------------------------------------------------------------------------
// 授权
// ---------------------------------------------------------------------------

struct Target {
    engine: String,
    dsn: String,
    environment: String,
}

/// 校验登录会话、来源、连接启用状态和有效授权档位，返回操作者与目标连接。
async fn authorize(
    app: &App,
    peer: SocketAddr,
    headers: &HeaderMap,
    connection: &str,
    minimum: i32,
) -> Result<(String, Target)> {
    let db = app.db().await?;
    let actor = identity(&db, headers, false).await?;
    let source = super::access::source(app, peer, headers);
    let row = super::access::target(
        &db,
        &actor,
        connection,
        &source,
        Some(app.key.as_str()),
        None,
    )
    .await?;
    let Some(row) = row else {
        denied(app, &actor, &connection).await;
        return Err(Error(StatusCode::FORBIDDEN));
    };
    let engine: String = row.get(0);
    let level: i32 = row.get(2);
    let environment: String = row.get(3);
    if !matches!(engine.as_str(), "postgres" | "mysql" | "mssql") || level < minimum {
        denied(app, &actor, &connection).await;
        return Err(Error(StatusCode::FORBIDDEN));
    }
    Ok((
        actor,
        Target {
            engine,
            dsn: row.get(1),
            environment,
        },
    ))
}

async fn denied(app: &App, actor: &str, connection: &str) {
    if let Ok(db) = app.db().await {
        let _ = db
            .execute(
                "INSERT INTO admin_events(actor_id,action,subject,connection_id)
                 VALUES($1,'excel.denied',$2::char(12)::text,$2)",
                &[&actor, &connection],
            )
            .await;
    }
}

// ---------------------------------------------------------------------------
// 工作表网格
// ---------------------------------------------------------------------------

fn header_columns(grid: &services::xlsx::Grid, header_row: usize) -> Option<(Vec<String>, usize)> {
    if grid.rows.is_empty() || header_row < grid.start_row {
        return None;
    }
    let index = header_row - grid.start_row;
    if index >= grid.rows.len() {
        return None;
    }
    let width = grid.rows.iter().map(|row| row.len()).max().unwrap_or(0);
    let mut seen = HashSet::new();
    let columns = (0..width)
        .map(|column| {
            let base = grid.rows[index]
                .get(column)
                .and_then(|value| value.clone())
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| format!("列{column}"));
            let mut name = base.clone();
            let mut suffix = 2;
            while seen.contains(&name) {
                name = format!("{base}#{suffix}");
                suffix += 1;
            }
            seen.insert(name.clone());
            name
        })
        .collect();
    Some((columns, index))
}

/// 表头之后的数据行，去掉尾部整行为空的行，保留工作表行号。
fn data_rows(
    grid: &services::xlsx::Grid,
    header_index: usize,
) -> Vec<(usize, &Vec<Option<String>>)> {
    let start = header_index + 1;
    let mut end = grid.rows.len();
    while end > start && grid.rows[end - 1].iter().all(Option::is_none) {
        end -= 1;
    }
    (start..end)
        .map(|index| (grid.start_row + index, &grid.rows[index]))
        .collect()
}

// ---------------------------------------------------------------------------
// 预览
// ---------------------------------------------------------------------------

pub async fn preview(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let mut form = parse_form(multipart).await?;
    let connection = form.get("connection").unwrap_or_default().to_string();
    if !crate::valid_id(&connection, "CN") {
        return Err(bad());
    }
    let (_actor, _target) = authorize(&app, peer, &headers, &connection, 1).await?;
    let file = form.file.take().ok_or_else(bad)?;
    let header_row: usize = form.number("header_row", 1)?.max(1);
    let limit: usize = form.number("limit", PREVIEW_ROWS)?.clamp(1, 200);
    let names =
        services::xlsx::sheet_names(&file).map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
    if names.is_empty() {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let sheet = form
        .get("sheet")
        .filter(|value| !value.is_empty())
        .map(|value| value)
        .unwrap_or(&names[0]);
    if !names.iter().any(|name| name == sheet) {
        return Err(bad());
    }
    let grid = services::xlsx::read_sheet(&file, sheet)
        .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
    let Some((columns, header_index)) = header_columns(&grid, header_row) else {
        return Ok(Json(json!({
            "sheets": names, "sheet": sheet, "header_row": header_row,
            "columns": [], "sample_rows": [], "total_rows": 0, "truncated": false
        })));
    };
    let width = columns.len();
    let rows = data_rows(&grid, header_index);
    let sample_rows = rows
        .iter()
        .take(limit)
        .map(|(_, row)| {
            (0..width)
                .map(|column| row.get(column).cloned().flatten())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "sheets": names, "sheet": sheet, "header_row": header_row,
        "columns": columns, "sample_rows": sample_rows,
        "total_rows": rows.len(), "truncated": rows.len() > limit
    })))
}

// ---------------------------------------------------------------------------
// 导入
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Mapping {
    column: usize,
    target: String,
}

#[derive(serde::Serialize)]
struct CellError {
    row: usize,
    column: String,
    message: String,
}

struct TargetColumn {
    name: String,
    data_type: String,
    kind: services::xlsx::Kind,
    nullable: bool,
    auto: bool,
    key: bool,
    precision: Option<i64>,
    scale: Option<i64>,
}

impl TargetColumn {
    fn required(&self) -> bool {
        !self.nullable && !self.auto
    }
}

fn flag(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "t"
        )
    })
}

fn column_text(row: &[Option<String>], index: usize) -> Option<String> {
    row.get(index).and_then(|value| value.clone())
}

fn parse_targets(rows: Vec<Vec<Option<String>>>) -> Vec<TargetColumn> {
    rows.into_iter()
        .filter_map(|row| {
            let precision = column_text(&row, 3).and_then(|value| value.parse().ok());
            let scale = column_text(&row, 4).and_then(|value| value.parse().ok());
            Some(TargetColumn {
                name: column_text(&row, 0)?,
                data_type: column_text(&row, 1)?,
                kind: services::xlsx::kind(&column_text(&row, 1)?),
                nullable: flag(column_text(&row, 2).as_deref()),
                precision,
                scale,
                auto: flag(column_text(&row, 5).as_deref()),
                key: flag(column_text(&row, 6).as_deref()),
            })
        })
        .collect()
}

async fn target_columns(target: &Target, schema: &str, table: &str) -> Result<Vec<TargetColumn>> {
    let rows = match target.engine.as_str() {
        "mysql" => {
            let options = services::mysql::options(&target.dsn, None)
                .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
            let mut connection = mysql_async::Conn::new(options)
                .await
                .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
            services::mysql::read(
                &mut connection,
                "SELECT c.COLUMN_NAME, c.COLUMN_TYPE, c.IS_NULLABLE,
                        COALESCE(c.NUMERIC_PRECISION,0), COALESCE(c.NUMERIC_SCALE,0),
                        (c.EXTRA LIKE '%auto_increment%' OR c.COLUMN_DEFAULT IS NOT NULL
                         OR c.GENERATION_EXPRESSION <> ''),
                        CASE WHEN c.COLUMN_KEY='PRI' THEN 'true' ELSE 'false' END
                 FROM INFORMATION_SCHEMA.COLUMNS c
                 WHERE c.TABLE_SCHEMA=? AND c.TABLE_NAME=? ORDER BY c.ORDINAL_POSITION",
                vec![Some(schema.to_string()), Some(table.to_string())],
                1000,
            )
            .await
            .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?
        }
        "mssql" => {
            let mut connection = services::sql_server::connect(&target.dsn)
                .await
                .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
            services::sql_server::read(
                &mut connection,
                "SELECT c.name, t.name, CASE WHEN c.is_nullable=1 THEN 'YES' ELSE 'NO' END,
                        c.precision, c.scale,
                        CASE WHEN c.is_identity=1 OR c.is_computed=1 OR c.default_object_id<>0
                             THEN 'true' ELSE 'false' END,
                        CASE WHEN EXISTS(SELECT 1 FROM sys.indexes i JOIN sys.index_columns k
                            ON k.object_id=i.object_id AND k.index_id=i.index_id
                            WHERE i.object_id=c.object_id AND i.is_primary_key=1
                              AND k.column_id=c.column_id) THEN 'true' ELSE 'false' END
                 FROM sys.columns c
                 JOIN sys.types t ON t.user_type_id=c.user_type_id
                 JOIN sys.tables o ON o.object_id=c.object_id
                 JOIN sys.schemas s ON s.schema_id=o.schema_id
                 WHERE s.name=@P1 AND o.name=@P2 ORDER BY c.column_id",
                &[Some(schema.to_string()), Some(table.to_string())],
                1000,
            )
            .await
            .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?
        }
        _ => {
            let connection = services::postgres::connect(&target.dsn)
                .await
                .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
            let params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = vec![&schema, &table];
            services::postgres::read(
                &connection,
                "SELECT c.column_name, pg_catalog.format_type(a.atttypid, a.atttypmod),
                        c.is_nullable, COALESCE(c.numeric_precision,0)::int,
                        COALESCE(c.numeric_scale,0)::int,
                        (a.attidentity <> '' OR a.attgenerated <> '' OR a.atthasdef),
                        EXISTS(SELECT 1 FROM pg_catalog.pg_index i
                               WHERE i.indrelid=a.attrelid AND i.indisprimary
                                 AND a.attnum=ANY(i.indkey))
                 FROM information_schema.columns c
                 JOIN pg_catalog.pg_class r ON r.relname=c.table_name
                 JOIN pg_catalog.pg_namespace n ON n.oid=r.relnamespace
                                                AND n.nspname=c.table_schema
                 JOIN pg_catalog.pg_attribute a ON a.attrelid=r.oid
                                                AND a.attname=c.column_name
                 WHERE c.table_schema=$1 AND c.table_name=$2
                   AND a.attnum>0 AND NOT a.attisdropped
                 ORDER BY c.ordinal_position",
                &params,
                1000,
            )
            .await
            .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?
        }
    };
    let (_, _, rows, _) = rows;
    let columns = parse_targets(rows);
    if columns.is_empty() {
        return Err(Error(StatusCode::NOT_FOUND));
    }
    Ok(columns)
}

fn valid_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.contains('\0')
}

fn quote(engine: &str, name: &str) -> String {
    match engine {
        "mysql" => format!("`{}`", name.replace('`', "``")),
        "mssql" => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

fn bind(engine: &str, params: &mut Vec<Option<String>>, value: String) -> String {
    params.push(Some(value));
    match engine {
        "mysql" => "?".to_string(),
        "mssql" => format!("@P{}", params.len()),
        _ => format!("${}", params.len()),
    }
}

fn text_cast(engine: &str, identifier: &str) -> String {
    match engine {
        "mysql" => format!("CAST({identifier} AS CHAR CHARACTER SET utf8mb4)"),
        "mssql" => format!("CONVERT(nvarchar(max), {identifier}, 126)"),
        _ => format!("{identifier}::text"),
    }
}

fn parse_date(value: &str) -> bool {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
        || chrono::NaiveDate::parse_from_str(value, "%Y/%m/%d").is_ok()
}

fn parse_datetime(value: &str) -> bool {
    const FORMATS: [&str; 5] = [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d",
    ];
    FORMATS
        .iter()
        .any(|format| chrono::NaiveDateTime::parse_from_str(value, format).is_ok())
}

fn check_precision(text: &str, precision: usize, scale: usize) -> std::result::Result<(), String> {
    let cleaned = text.trim().trim_start_matches(['+', '-']);
    if cleaned.contains(['e', 'E']) {
        return Ok(());
    }
    let (integer, fraction) = cleaned.split_once('.').unwrap_or((cleaned, ""));
    let fraction: String = fraction.chars().take_while(char::is_ascii_digit).collect();
    if fraction.len() > scale {
        return Err(format!("小数位数为 {}，超过精度 {}", fraction.len(), scale));
    }
    let integer_digits = integer.chars().filter(char::is_ascii_digit).count();
    let integer_limit = precision.saturating_sub(scale);
    if integer_digits > integer_limit {
        return Err(format!(
            "整数位数为 {}，超过精度 {}",
            integer_digits, integer_limit
        ));
    }
    Ok(())
}

fn validate_value(
    target: &TargetColumn,
    raw: Option<String>,
    empty_as_null: bool,
) -> std::result::Result<Option<String>, String> {
    let Some(raw) = raw else {
        return if target.required() {
            Err("必填项为空".to_string())
        } else {
            Ok(None)
        };
    };
    if raw.trim().is_empty() {
        if empty_as_null {
            return Ok(None);
        }
        if target.required() {
            return Err("必填项为空".to_string());
        }
        return Ok(Some(raw));
    }
    match target.kind {
        services::xlsx::Kind::Numeric => {
            let text = raw.trim();
            match text.parse::<f64>() {
                Ok(number) if number.is_finite() => {}
                _ => return Err(format!("“{text}”不是有效数字")),
            }
            if let (Some(precision), Some(scale)) = (target.precision, target.scale) {
                if precision > 0 && scale >= 0 {
                    check_precision(text, precision as usize, scale as usize)?;
                }
            }
            Ok(Some(text.to_string()))
        }
        services::xlsx::Kind::Date => {
            let text = raw.trim();
            if !parse_date(text) {
                return Err(format!("“{text}”不是有效日期"));
            }
            Ok(Some(text.to_string()))
        }
        services::xlsx::Kind::DateTime => {
            let text = raw.trim();
            if !parse_datetime(text) {
                return Err(format!("“{text}”不是有效日期时间"));
            }
            Ok(Some(text.to_string()))
        }
        services::xlsx::Kind::Text => Ok(Some(raw)),
    }
}

fn insert_sql(engine: &str, schema: &str, table: &str, columns: &[String]) -> String {
    let qualified = format!("{}.{}", quote(engine, schema), quote(engine, table));
    let names = columns
        .iter()
        .map(|name| quote(engine, name))
        .collect::<Vec<_>>()
        .join(", ");
    if engine == "postgres" {
        // 文本参数经 jsonb_populate_record 按目标列类型转换，避免把字符串直接绑定到数值/日期列。
        let selection = columns
            .iter()
            .map(|name| format!("p.{}", quote(engine, name)))
            .collect::<Vec<_>>()
            .join(", ");
        return format!(
            "INSERT INTO {qualified} ({names}) SELECT {selection}
             FROM jsonb_populate_record(NULL::{qualified}, $1::text::jsonb) AS p"
        );
    }
    let placeholders = (1..=columns.len())
        .map(|index| match engine {
            "mysql" => "?".to_string(),
            "mssql" => format!("@P{index}"),
            _ => format!("${index}"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("INSERT INTO {qualified} ({names}) VALUES ({placeholders})")
}

/// 在单个事务内逐行插入。任一失败即回滚整批，并返回失败的工作表行号。
async fn insert_rows(
    target: &Target,
    schema: &str,
    table: &str,
    columns: &[String],
    rows: &[Vec<Option<String>>],
) -> std::result::Result<usize, (usize, String)> {
    let sql = insert_sql(&target.engine, schema, table, columns);
    let failed = |message: String| (0usize, message);
    match target.engine.as_str() {
        "mysql" => {
            use mysql_async::prelude::Queryable;
            let options = services::mysql::options(&target.dsn, None)
                .map_err(|_| failed("无法解析目标连接".to_string()))?;
            let mut connection = mysql_async::Conn::new(options)
                .await
                .map_err(|_| failed("无法连接目标数据库".to_string()))?;
            connection
                .query_drop("START TRANSACTION")
                .await
                .map_err(|error| failed(error.to_string()))?;
            for (index, values) in rows.iter().enumerate() {
                let params = mysql_async::Params::Positional(
                    values.iter().map(|value| value.as_deref().into()).collect(),
                );
                if let Err(error) = connection.exec_drop(&sql, params).await {
                    let _ = connection.query_drop("ROLLBACK").await;
                    return Err((index + 1, error.to_string()));
                }
            }
            connection
                .query_drop("COMMIT")
                .await
                .map_err(|error| failed(error.to_string()))?;
        }
        "mssql" => {
            let mut connection = services::sql_server::connect(&target.dsn)
                .await
                .map_err(|_| failed("无法连接目标数据库".to_string()))?;
            connection
                .simple_query("BEGIN TRANSACTION")
                .await
                .map_err(|error| failed(error.to_string()))?
                .into_results()
                .await
                .map_err(|error| failed(error.to_string()))?;
            for (index, values) in rows.iter().enumerate() {
                let params: Vec<&dyn tiberius::ToSql> = values
                    .iter()
                    .map(|value| value as &dyn tiberius::ToSql)
                    .collect();
                if let Err(error) = connection.execute(&sql, &params).await {
                    let _ = connection
                        .simple_query("IF @@TRANCOUNT > 0 ROLLBACK TRANSACTION")
                        .await;
                    return Err((index + 1, error.to_string()));
                }
            }
            connection
                .simple_query("COMMIT TRANSACTION")
                .await
                .map_err(|error| failed(error.to_string()))?
                .into_results()
                .await
                .map_err(|error| failed(error.to_string()))?;
        }
        _ => {
            let mut connection = services::postgres::connect(&target.dsn)
                .await
                .map_err(|_| failed("无法连接目标数据库".to_string()))?;
            let transaction = connection
                .build_transaction()
                .read_only(false)
                .start()
                .await
                .map_err(|error| failed(error.to_string()))?;
            transaction
                .batch_execute("SET LOCAL statement_timeout='30s'")
                .await
                .map_err(|error| failed(error.to_string()))?;
            let statement = transaction
                .prepare(&sql)
                .await
                .map_err(|error| failed(error.to_string()))?;
            for (index, values) in rows.iter().enumerate() {
                let mut object = serde_json::Map::new();
                for (name, value) in columns.iter().zip(values) {
                    object.insert(
                        name.clone(),
                        value
                            .as_ref()
                            .map(|text| Value::String(text.clone()))
                            .unwrap_or(Value::Null),
                    );
                }
                let json = serde_json::to_string(&Value::Object(object))
                    .map_err(|error| failed(error.to_string()))?;
                if let Err(error) = transaction.execute(&statement, &[&json]).await {
                    let _ = transaction.rollback().await;
                    return Err((index + 1, error.to_string()));
                }
            }
            transaction
                .commit()
                .await
                .map_err(|error| failed(error.to_string()))?;
        }
    }
    Ok(rows.len())
}

pub async fn import(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Result<Json<Value>> {
    app.same_origin(&headers)?;
    let mut form = parse_form(multipart).await?;
    let connection = form.get("connection").unwrap_or_default().to_string();
    if !crate::valid_id(&connection, "CN") {
        return Err(bad());
    }
    let schema = form.get("schema").unwrap_or_default().to_string();
    let table = form.get("table").unwrap_or_default().to_string();
    if !valid_name(&schema) || !valid_name(&table) {
        return Err(bad());
    }
    let (actor, target) = authorize(&app, peer, &headers, &connection, 2).await?;
    if target.environment != "test" {
        denied(&app, &actor, &connection).await;
        return Err(Error(StatusCode::FORBIDDEN));
    }
    let mapping: Vec<Mapping> = serde_json::from_str(form.get("mapping").unwrap_or("[]"))
        .map_err(|_| Error(StatusCode::BAD_REQUEST))?;
    if mapping.is_empty() || mapping.len() > 200 {
        return Err(bad());
    }
    if mapping
        .iter()
        .any(|item| !valid_name(&item.target) || item.target.len() > 512)
    {
        return Err(bad());
    }
    let mut seen_targets = HashSet::new();
    if !mapping
        .iter()
        .all(|item| seen_targets.insert(item.target.clone()))
    {
        return Err(bad());
    }
    let file = form.file.take().ok_or_else(bad)?;
    let header_row: usize = form.number("header_row", 1)?.max(1);
    let empty_as_null = form.flag("empty_as_null");
    let apply = form.flag("apply");
    let names =
        services::xlsx::sheet_names(&file).map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
    if names.is_empty() {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let sheet = form
        .get("sheet")
        .filter(|value| !value.is_empty())
        .map(|value| value)
        .unwrap_or(&names[0]);
    if !names.iter().any(|name| name == sheet) {
        return Err(bad());
    }
    let grid = services::xlsx::read_sheet(&file, sheet)
        .map_err(|_| Error(StatusCode::UNPROCESSABLE_ENTITY))?;
    let Some((columns, header_index)) = header_columns(&grid, header_row) else {
        return Err(Error(StatusCode::UNPROCESSABLE_ENTITY));
    };
    if mapping.iter().any(|item| item.column >= columns.len()) {
        return Err(bad());
    }
    if grid.rows.len().saturating_sub(header_index + 1) > MAX_ROWS {
        return Err(Error(StatusCode::BAD_REQUEST));
    }

    let db = app.db().await?;
    let start: String = db
        .query_one(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
             VALUES($1,'excel.import.start',$2::char(12)::text,$2) RETURNING id",
            &[&actor, &connection],
        )
        .await?
        .get(0);
    drop(db);

    let outcome = tokio::time::timeout(
        Duration::from_secs(60),
        import_inner(
            &target,
            &schema,
            &table,
            &grid,
            header_index,
            &mapping,
            empty_as_null,
            apply,
        ),
    )
    .await;

    let (ok, errors, inserted, summary) = match outcome {
        Ok(Ok((inserted, errors))) => {
            let summary = if errors.is_empty() {
                if apply {
                    format!("导入 {inserted} 行")
                } else {
                    format!(
                        "预览校验通过，共 {} 行",
                        grid.rows
                            .len()
                            .saturating_sub(header_index + 1)
                            .min(MAX_ROWS)
                    )
                }
            } else {
                format!("导入失败，{} 行存在错误", errors.len())
            };
            (errors.is_empty(), errors, inserted, summary)
        }
        Ok(Err((row, message))) => {
            let errors = vec![CellError {
                row,
                column: String::new(),
                message,
            }];
            (false, errors, 0, "导入失败，已回滚整批".to_string())
        }
        Err(_) => (
            false,
            Vec::new(),
            0,
            "导入超时，目标库状态待核查".to_string(),
        ),
    };

    let db = app.db().await?;
    let action = if ok {
        "excel.import.ok"
    } else {
        "excel.import.failed"
    };
    db.execute(
        "INSERT INTO admin_events(actor_id,action,subject,connection_id,summary)
         VALUES($1,$2,$3,$4,$5)",
        &[&actor, &action, &start, &connection, &summary],
    )
    .await?;

    Ok(Json(json!({
        "ok": ok, "request": start, "sheet": sheet, "header_row": header_row,
        "rows": grid.rows.len().saturating_sub(header_index + 1).min(MAX_ROWS),
        "inserted": inserted, "errors": errors
    })))
}

async fn import_inner(
    target: &Target,
    schema: &str,
    table: &str,
    grid: &services::xlsx::Grid,
    header_index: usize,
    mapping: &[Mapping],
    empty_as_null: bool,
    apply: bool,
) -> std::result::Result<(usize, Vec<CellError>), (usize, String)> {
    let targets = target_columns(target, schema, table)
        .await
        .map_err(|error| (0, error_message(error)))?;
    let mut by_name = std::collections::HashMap::new();
    for column in &targets {
        by_name.insert(column.name.clone(), column);
    }
    let mut errors = Vec::new();
    for item in mapping {
        if !by_name.contains_key(&item.target) {
            errors.push(CellError {
                row: 0,
                column: item.target.clone(),
                message: "目标表不存在该字段".to_string(),
            });
        }
    }
    let mapped: HashSet<&str> = mapping.iter().map(|item| item.target.as_str()).collect();
    for column in &targets {
        if column.required() && !mapped.contains(column.name.as_str()) {
            errors.push(CellError {
                row: 0,
                column: column.name.clone(),
                message: "必填列未映射".to_string(),
            });
        }
    }
    if !errors.is_empty() {
        return Ok((0, errors));
    }

    let rows = data_rows(grid, header_index);
    let mut prepared: Vec<Vec<Option<String>>> = Vec::with_capacity(rows.len());
    for (sheet_row, source) in &rows {
        let mut values = vec![None; mapping.len()];
        for (position, item) in mapping.iter().enumerate() {
            let raw = source.get(item.column).cloned().flatten();
            let Some(column) = by_name.get(&item.target) else {
                break;
            };
            match validate_value(column, raw, empty_as_null) {
                Ok(value) => values[position] = value,
                Err(message) => {
                    errors.push(CellError {
                        row: *sheet_row,
                        column: column.name.clone(),
                        message,
                    });
                    if errors.len() >= MAX_ERRORS {
                        break;
                    }
                }
            }
        }
        if errors.len() >= MAX_ERRORS {
            prepared.clear();
            return Ok((0, errors));
        }
        prepared.push(values);
    }
    if !errors.is_empty() {
        return Ok((0, errors));
    }
    if !apply {
        return Ok((0, Vec::new()));
    }
    let names = mapping
        .iter()
        .map(|item| item.target.clone())
        .collect::<Vec<_>>();
    match insert_rows(target, schema, table, &names, &prepared).await {
        Ok(inserted) => Ok((inserted, Vec::new())),
        Err((row, message)) => {
            let errors = vec![CellError {
                row: rows
                    .get(row.saturating_sub(1))
                    .map(|(sheet_row, _)| *sheet_row)
                    .unwrap_or(row),
                column: String::new(),
                message,
            }];
            Ok((0, errors))
        }
    }
}

fn error_message(error: Error) -> String {
    match error.0 {
        StatusCode::NOT_FOUND => "目标表不存在".to_string(),
        StatusCode::UNPROCESSABLE_ENTITY => "数据库拒绝操作或无法建立连接".to_string(),
        _ => "无法读取目标表结构".to_string(),
    }
}

// ---------------------------------------------------------------------------
// 导出
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Page,
    All,
}

impl Scope {
    fn label(self) -> &'static str {
        match self {
            Self::Page => "当前页",
            Self::All => "完整结果",
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Export {
    Table {
        connection: String,
        schema: String,
        table: String,
        #[serde(default)]
        columns: Vec<String>,
        #[serde(default = "yes")]
        header: bool,
        #[serde(default)]
        scope: Scope,
        #[serde(default)]
        offset: i64,
        sort: Option<String>,
        #[serde(default)]
        descending: bool,
        filter_column: Option<String>,
        filter: Option<String>,
        sheet: Option<String>,
    },
    Query {
        connection: String,
        sql: String,
        #[serde(default = "yes")]
        header: bool,
        #[serde(default)]
        scope: Scope,
        sheet: Option<String>,
    },
}

impl Export {
    fn connection(&self) -> &str {
        match self {
            Self::Table { connection, .. } | Self::Query { connection, .. } => connection,
        }
    }

    fn header(&self) -> bool {
        match self {
            Self::Table { header, .. } | Self::Query { header, .. } => *header,
        }
    }

    fn scope(&self) -> Scope {
        match self {
            Self::Table { scope, .. } | Self::Query { scope, .. } => *scope,
        }
    }

    fn sheet(&self) -> String {
        match self {
            Self::Table { sheet, table, .. } => sheet
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| table.clone()),
            Self::Query { sheet, .. } => sheet
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "查询结果".to_string()),
        }
    }
}

fn select_columns<'a>(
    targets: &'a [TargetColumn],
    requested: &[String],
) -> Result<Vec<&'a TargetColumn>> {
    if requested.is_empty() {
        return Ok(targets.iter().collect());
    }
    let mut selected = Vec::new();
    for name in requested {
        let Some(column) = targets.iter().find(|column| &column.name == name) else {
            return Err(bad());
        };
        selected.push(column);
    }
    Ok(selected)
}

fn table_plan(
    engine: &str,
    schema: &str,
    table: &str,
    selected: &[&TargetColumn],
    scope: Scope,
    offset: i64,
    sort: &Option<String>,
    descending: bool,
    filter_column: &Option<String>,
    filter: &Option<String>,
) -> Result<(String, Vec<Option<String>>, usize, Vec<String>)> {
    if selected.is_empty() {
        return Err(Error(StatusCode::NOT_FOUND));
    }
    if let Some(name) = sort {
        if !selected.iter().any(|column| &column.name == name) {
            return Err(bad());
        }
    }
    if let Some(name) = filter_column {
        if !selected.iter().any(|column| &column.name == name) {
            return Err(bad());
        }
    }
    if filter.as_ref().is_some_and(|value| value.len() > 2048) {
        return Err(bad());
    }
    let (limit, offset) = match scope {
        Scope::Page => (EXPORT_TABLE_PAGE_ROWS, offset.max(0) as usize),
        Scope::All => (EXPORT_MAX_ROWS, 0),
    };
    let qualified = format!("{}.{}", quote(engine, schema), quote(engine, table));
    let projection = selected
        .iter()
        .map(|column| text_cast(engine, &quote(engine, &column.name)))
        .collect::<Vec<_>>()
        .join(", ");
    let mut params = Vec::new();
    let mut clause = String::new();
    if let Some(name) = filter_column {
        let text = text_cast(engine, &quote(engine, name));
        let placeholder = bind(engine, &mut params, filter.clone().unwrap_or_default());
        let predicate = match engine {
            "mysql" => format!("LOCATE({placeholder}, COALESCE({text}, '')) > 0"),
            "mssql" => format!("CHARINDEX({placeholder}, COALESCE({text}, N'')) > 0"),
            _ => format!("strpos(COALESCE({text}, ''), {placeholder}) > 0"),
        };
        clause = format!(" WHERE {predicate}");
    }
    let mut order = Vec::new();
    if let Some(name) = sort {
        order.push(format!(
            "{} {}",
            quote(engine, name),
            if descending { "DESC" } else { "ASC" }
        ));
    }
    for column in selected.iter().filter(|column| column.key) {
        if sort.as_deref() != Some(column.name.as_str()) {
            order.push(quote(engine, &column.name));
        }
    }
    if order.is_empty() {
        order.extend(selected.iter().map(|column| quote(engine, &column.name)));
    }
    let order = format!(" ORDER BY {}", order.join(", "));
    let sql = match engine {
        "mysql" => format!(
            "SELECT {projection} FROM {qualified}{clause}{order} LIMIT {limit} OFFSET {offset}"
        ),
        "mssql" => format!(
            "SELECT {projection} FROM {qualified}{clause}{order} OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"
        ),
        _ => format!(
            "SELECT {projection} FROM {qualified}{clause}{order} LIMIT {limit} OFFSET {offset}"
        ),
    };
    Ok((
        sql,
        params,
        limit,
        selected
            .iter()
            .map(|column| column.data_type.clone())
            .collect(),
    ))
}

fn query_plan(target: &Target, sql: &str, scope: Scope) -> Result<(String, usize)> {
    let sql = sql.trim().to_string();
    if sql.is_empty() || sql.len() > 65536 {
        return Err(bad());
    }
    match super::query::classify(&sql, &target.engine) {
        Ok(super::query::Mode::Read) => {}
        Ok(_) => return Err(Error(StatusCode::FORBIDDEN)),
        Err(_) => return Err(bad()),
    }
    let cap = match scope {
        Scope::Page => EXPORT_PAGE_ROWS,
        Scope::All => EXPORT_MAX_ROWS,
    };
    Ok((sql, cap))
}

async fn read_export(
    target: &Target,
    sql: &str,
    params: Vec<Option<String>>,
    cap: usize,
) -> Result<(Vec<String>, Vec<String>, Vec<Vec<Option<String>>>, bool)> {
    let failed = || Error(StatusCode::UNPROCESSABLE_ENTITY);
    match target.engine.as_str() {
        "mysql" => {
            let options = services::mysql::options(&target.dsn, None).map_err(|_| failed())?;
            let mut connection = mysql_async::Conn::new(options)
                .await
                .map_err(|_| failed())?;
            services::mysql::read(&mut connection, sql, params, cap)
                .await
                .map_err(|_| failed())
        }
        "mssql" => {
            let mut connection = services::sql_server::connect(&target.dsn)
                .await
                .map_err(|_| failed())?;
            services::sql_server::read(&mut connection, sql, &params, cap)
                .await
                .map_err(|_| failed())
        }
        _ => {
            let connection = services::postgres::connect(&target.dsn)
                .await
                .map_err(|_| failed())?;
            let refs: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = params
                .iter()
                .map(|value| value as &(dyn tokio_postgres::types::ToSql + Sync))
                .collect();
            services::postgres::read(&connection, sql, &refs, cap)
                .await
                .map_err(|_| failed())
        }
    }
}

pub async fn export(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<Export>,
) -> Result<Response> {
    app.same_origin(&headers)?;
    let connection = request.connection().to_string();
    if !crate::valid_id(&connection, "CN") {
        return Err(bad());
    }
    let (actor, target) = authorize(&app, peer, &headers, &connection, 1).await?;
    let scope = request.scope();
    let sheet = request.sheet();

    let db = app.db().await?;
    let start: String = db
        .query_one(
            "INSERT INTO admin_events(actor_id,action,subject,connection_id)
             VALUES($1,'excel.export.start',$2::char(12)::text,$2) RETURNING id",
            &[&actor, &connection],
        )
        .await?
        .get(0);
    drop(db);

    let plan = match &request {
        Export::Table {
            schema,
            table,
            columns,
            offset,
            sort,
            descending,
            filter_column,
            filter,
            ..
        } => {
            let built = async {
                if !valid_name(schema) || !valid_name(table) {
                    return Err(bad());
                }
                let targets = target_columns(&target, schema, table).await?;
                let selected = select_columns(&targets, columns)?;
                table_plan(
                    &target.engine,
                    schema,
                    table,
                    &selected,
                    scope,
                    *offset,
                    sort,
                    *descending,
                    filter_column,
                    filter,
                )
            }
            .await;
            match built {
                Ok(plan) => plan,
                Err(error) => {
                    finish_export(
                        &app,
                        &actor,
                        &connection,
                        &start,
                        "excel.export.failed",
                        "导出失败，无法读取目标表",
                    )
                    .await;
                    return Err(error);
                }
            }
        }
        Export::Query { sql, .. } => match query_plan(&target, sql, scope) {
            Ok((sql, cap)) => (sql, Vec::new(), cap, Vec::new()),
            Err(error) => {
                finish_export(
                    &app,
                    &actor,
                    &connection,
                    &start,
                    "excel.export.failed",
                    "导出失败，查询不可执行",
                )
                .await;
                return Err(error);
            }
        },
    };

    let outcome = tokio::time::timeout(
        Duration::from_secs(60),
        read_export(&target, &plan.0, plan.1, plan.2),
    )
    .await;

    let (columns, types, rows, truncated) = match outcome {
        Ok(Ok((columns, types, rows, truncated))) => {
            let types = if plan.3.is_empty() {
                types
            } else {
                plan.3.clone()
            };
            (columns, types, rows, truncated)
        }
        Ok(Err(error)) => {
            finish_export(
                &app,
                &actor,
                &connection,
                &start,
                "excel.export.failed",
                "导出失败，数据库拒绝操作",
            )
            .await;
            return Err(error);
        }
        Err(_) => {
            finish_export(
                &app,
                &actor,
                &connection,
                &start,
                "excel.export.failed",
                "导出超时，目标库状态待核查",
            )
            .await;
            return Err(Error(StatusCode::GATEWAY_TIMEOUT));
        }
    };

    // 超过单表上限时按工作表分批，避免大结果集被截断。
    let chunks: Vec<&[Vec<Option<String>>]> = rows.chunks(EXPORT_SHEET_ROWS).collect();
    let summary = format!(
        "{}导出 {} 行{}{}",
        scope.label(),
        rows.len(),
        if chunks.len() > 1 {
            format!("（{} 个工作表）", chunks.len())
        } else {
            String::new()
        },
        if truncated { "（已截断）" } else { "" }
    );
    let data = match if chunks.len() > 1 {
        services::xlsx::write_sheets(&sheet, &columns, &types, &chunks, request.header())
    } else {
        services::xlsx::write(&sheet, &columns, &types, &rows, request.header())
    } {
        Ok(data) => data,
        Err(_) => {
            finish_export(
                &app,
                &actor,
                &connection,
                &start,
                "excel.export.failed",
                "导出失败，无法生成工作簿",
            )
            .await;
            return Err(Error(StatusCode::INTERNAL_SERVER_ERROR));
        }
    };
    finish_export(
        &app,
        &actor,
        &connection,
        &start,
        "excel.export.ok",
        &summary,
    )
    .await;

    let filename = format!("{sheet}.xlsx");
    let encoded =
        percent_encoding::utf8_percent_encode(&filename, &percent_encoding::NON_ALPHANUMERIC);
    let disposition =
        format!("attachment; filename=\"dbwong-export.xlsx\"; filename*=UTF-8''{encoded}");
    let mut response = Response::new(Body::from(data));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static(XLSX_CONTENT_TYPE),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_str(&disposition)
            .map_err(|_| Error(StatusCode::INTERNAL_SERVER_ERROR))?,
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        "X-Dbwong-Rows",
        header::HeaderValue::from_str(&rows.len().to_string())
            .map_err(|_| Error(StatusCode::INTERNAL_SERVER_ERROR))?,
    );
    response.headers_mut().insert(
        "X-Dbwong-Truncated",
        header::HeaderValue::from_str(if truncated { "1" } else { "0" })
            .map_err(|_| Error(StatusCode::INTERNAL_SERVER_ERROR))?,
    );
    Ok(response)
}

async fn finish_export(
    app: &App,
    actor: &str,
    connection: &str,
    start: &str,
    action: &str,
    summary: &str,
) {
    if let Ok(db) = app.db().await {
        let _ = db
            .execute(
                "INSERT INTO admin_events(actor_id,action,subject,connection_id,summary)
                 VALUES($1,$2,$3,$4,$5)",
                &[&actor, &action, &start, &connection, &summary],
            )
            .await;
    }
}
