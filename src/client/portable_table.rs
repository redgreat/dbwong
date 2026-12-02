use crate::{Error, Result, services::sql_server};
use axum::http::StatusCode;
use mysql_async::{Conn, Opts, Params, prelude::Queryable};
use serde_json::{Value, json};
use tiberius::ToSql;
use tokio::net::TcpStream;
use tokio_util::compat::Compat;

use super::table::{Action, Operation, TableRequest, parse_object};

enum Driver {
    Mysql(Conn),
    Mssql(tiberius::Client<Compat<TcpStream>>),
}
impl Driver {
    async fn open(dsn: &str, mysql: bool) -> Result<Self> {
        if mysql {
            let opts = Opts::from_url(dsn).map_err(|_| failed())?;
            Ok(Self::Mysql(Conn::new(opts).await.map_err(|_| failed())?))
        } else {
            Ok(Self::Mssql(
                sql_server::connect(dsn).await.map_err(|_| failed())?,
            ))
        }
    }

    async fn read(
        &mut self,
        sql: &str,
        parameters: &[Option<String>],
    ) -> Result<Vec<Vec<Option<String>>>> {
        match self {
            Self::Mysql(connection) => {
                let params =
                    Params::Positional(parameters.iter().map(|v| v.as_deref().into()).collect());
                let rows: Vec<mysql_async::Row> =
                    connection.exec(sql, params).await.map_err(|_| failed())?;
                Ok(rows
                    .into_iter()
                    .map(|row| {
                        row.unwrap()
                            .into_iter()
                            .map(crate::services::mysql::cell)
                            .collect()
                    })
                    .collect())
            }
            Self::Mssql(connection) => {
                let params: Vec<&dyn ToSql> =
                    parameters.iter().map(|value| value as &dyn ToSql).collect();
                let rows = connection
                    .query(sql, &params)
                    .await
                    .map_err(|_| failed())?
                    .into_first_result()
                    .await
                    .map_err(|_| failed())?;
                Ok(rows
                    .into_iter()
                    .map(|row| {
                        row.cells()
                            .map(|(_, cell)| sql_server::cell(cell))
                            .collect()
                    })
                    .collect())
            }
        }
    }

    async fn control(&mut self, sql: &str) -> Result<()> {
        match self {
            Self::Mysql(c) => c.query_drop(sql).await.map_err(|_| failed()),
            Self::Mssql(c) => {
                c.simple_query(sql)
                    .await
                    .map_err(|_| failed())?
                    .into_results()
                    .await
                    .map_err(|_| failed())?;
                Ok(())
            }
        }
    }

    async fn modify(&mut self, sql: &str, parameters: &[Option<String>]) -> Result<u64> {
        match self {
            Self::Mysql(c) => {
                let params =
                    Params::Positional(parameters.iter().map(|v| v.as_deref().into()).collect());
                c.exec_drop(sql, params).await.map_err(|_| failed())?;
                Ok(c.affected_rows())
            }
            Self::Mssql(c) => {
                let params: Vec<&dyn ToSql> = parameters.iter().map(|v| v as &dyn ToSql).collect();
                Ok(c.execute(sql, &params).await.map_err(|_| failed())?.total())
            }
        }
    }
}

fn failed() -> Error {
    Error(StatusCode::UNPROCESSABLE_ENTITY)
}
fn bad() -> Error {
    Error(StatusCode::BAD_REQUEST)
}

struct Sql {
    mysql: bool,
    parameters: Vec<Option<String>>,
}
impl Sql {
    fn identifier(&self, name: &str) -> String {
        if self.mysql {
            format!("`{}`", name.replace('`', "``"))
        } else {
            format!("[{}]", name.replace(']', "]]"))
        }
    }
    fn bind(&mut self, value: Option<String>) -> String {
        self.parameters.push(value);
        if self.mysql {
            "?".into()
        } else {
            format!("@P{}", self.parameters.len())
        }
    }
    fn text(&self, column: &str) -> String {
        if self.mysql {
            format!("CAST({column} AS CHAR CHARACTER SET utf8mb4)")
        } else {
            format!("CONVERT(nvarchar(max),{column},126)")
        }
    }
    fn bytes(&self, value: &str) -> String {
        if self.mysql {
            format!("CAST({value} AS BINARY)")
        } else {
            format!("CONVERT(varbinary(max),{value})")
        }
    }
}
pub async fn perform(
    dsn: &str,
    input: &TableRequest,
    may_edit: bool,
    mysql: bool,
) -> Result<Value> {
    let mut driver = Driver::open(dsn, mysql).await?;
    let metadata = if mysql {
        "SELECT c.COLUMN_NAME,CASE WHEN c.EXTRA LIKE '%GENERATED%' THEN 'false' ELSE 'true' END,
            CASE WHEN c.COLUMN_KEY='PRI' THEN 'true' ELSE 'false' END,
            CASE WHEN t.ENGINE='InnoDB' THEN 'true' ELSE 'false' END
         FROM INFORMATION_SCHEMA.COLUMNS c JOIN INFORMATION_SCHEMA.TABLES t
          ON t.TABLE_SCHEMA=c.TABLE_SCHEMA AND t.TABLE_NAME=c.TABLE_NAME AND t.TABLE_TYPE='BASE TABLE'
         WHERE c.TABLE_SCHEMA=? AND c.TABLE_NAME=? ORDER BY c.ORDINAL_POSITION"
    } else {
        "SELECT c.name,CASE WHEN c.is_computed=0 AND c.is_identity=0 AND c.system_type_id<>189 THEN 'true' ELSE 'false' END,
            CASE WHEN EXISTS(SELECT 1 FROM sys.indexes i JOIN sys.index_columns k
              ON k.object_id=i.object_id AND k.index_id=i.index_id WHERE i.object_id=o.object_id
              AND i.is_primary_key=1 AND k.column_id=c.column_id) THEN 'true' ELSE 'false' END, 'true'
         FROM sys.columns c JOIN sys.tables o ON o.object_id=c.object_id JOIN sys.schemas s ON s.schema_id=o.schema_id
         WHERE s.name=@P1 AND o.name=@P2 ORDER BY c.column_id"
    };
    let metadata_rows = driver
        .read(
            metadata,
            &[Some(input.schema.clone()), Some(input.table.clone())],
        )
        .await?;
    let may_edit = may_edit
        && metadata_rows
            .first()
            .and_then(|row| row.get(3))
            .and_then(|value| value.as_deref())
            == Some("true");
    let columns: Vec<_> = metadata_rows
        .into_iter()
        .filter_map(|row| {
            let [Some(name), Some(edit), Some(key), _] =
                <[Option<String>; 4]>::try_from(row).ok()?
            else {
                return None;
            };
            Some((name, edit == "true", key == "true"))
        })
        .collect();
    if columns.is_empty() {
        return Err(Error(StatusCode::NOT_FOUND));
    }
    let keys: Vec<_> = columns
        .iter()
        .filter(|(_, _, key)| *key)
        .map(|(name, _, _)| name.as_str())
        .collect();
    let mut sql = Sql {
        mysql,
        parameters: Vec::new(),
    };
    let table = format!(
        "{}.{}",
        sql.identifier(&input.schema),
        sql.identifier(&input.table)
    );
    let allowed = |name: &str| columns.iter().any(|(field, _, _)| field == name);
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
                || filter.as_ref().is_some_and(|value| value.len() > 2048)
            {
                return Err(bad());
            }
            let mut order = Vec::new();
            if let Some(sort) = sort {
                if !allowed(sort) {
                    return Err(bad());
                }
                order.push(format!(
                    "{} {}",
                    sql.identifier(sort),
                    if *descending { "DESC" } else { "ASC" }
                ));
            }
            for key in &keys {
                if sort.as_deref() != Some(key) {
                    order.push(sql.identifier(key));
                }
            }
            if order.is_empty() {
                order.push(sql.identifier(&columns[0].0));
            }
            let filters = match filter_column {
                Some(field) if allowed(field) => {
                    let text = sql.text(&sql.identifier(field));
                    let parameter = sql.bind(Some(filter.clone().unwrap_or_default()));
                    if mysql {
                        format!("WHERE LOCATE({parameter},COALESCE({text},''))>0")
                    } else {
                        format!("WHERE CHARINDEX({parameter},COALESCE({text},N''))>0")
                    }
                }
                Some(_) => return Err(bad()),
                None => String::new(),
            };
            let projection = columns
                .iter()
                .map(|(name, _, _)| sql.text(&sql.identifier(name)))
                .collect::<Vec<_>>()
                .join(", ");
            let page = *limit as usize;
            let limits = if mysql {
                format!("LIMIT {} OFFSET {offset}", page + 1)
            } else {
                format!("OFFSET {offset} ROWS FETCH NEXT {} ROWS ONLY", page + 1)
            };
            let statement = format!(
                "SELECT {projection} FROM {table} {filters} ORDER BY {} {limits}",
                order.join(", ")
            );
            let rows = driver.read(&statement, &sql.parameters).await?;
            let items = rows
                .iter()
                .take(page)
                .map(|row| {
                    serde_json::to_string(
                        &columns
                            .iter()
                            .zip(row)
                            .map(|((name, _, _), value)| (name, value))
                            .collect::<std::collections::BTreeMap<_, _>>(),
                    )
                    .map_err(|_| failed())
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(
                json!({"columns":columns,"items":items,"next_offset":(rows.len()>page).then(||offset+page as i64),"page_limit":page,"editable":may_edit&&!keys.is_empty()}),
            )
        }
        Operation::Edit {
            action,
            values,
            original,
            apply,
        } => {
            if !may_edit || keys.is_empty() {
                return Err(Error(StatusCode::FORBIDDEN));
            }
            let fields = parse_object(values.as_deref().unwrap_or("{}"))?;
            let before = parse_object(original.as_deref().unwrap_or("{}"))?;
            if !matches!(action, Action::Insert)
                && (columns
                    .iter()
                    .any(|(name, _, _)| !before.contains_key(name))
                    || keys
                        .iter()
                        .any(|name| before.get(*name).is_none_or(Value::is_null)))
            {
                return Err(bad());
            }
            if !matches!(action, Action::Delete)
                && (fields.is_empty()
                    || fields.keys().any(|field| {
                        !columns
                            .iter()
                            .any(|(name, editable, _)| name == field && *editable)
                    }))
            {
                return Err(bad());
            }
            let mut names = Vec::new();
            let mut placeholders = Vec::new();
            if !matches!(action, Action::Delete) {
                for (name, value) in &fields {
                    names.push(sql.identifier(name));
                    placeholders.push(sql.bind(scalar(value)?));
                }
            }
            let predicate = if matches!(action, Action::Insert) {
                String::new()
            } else {
                let mut parts = Vec::new();
                for (name, _, _) in &columns {
                    let identifier = sql.identifier(name);
                    match scalar(&before[name])? {
                        None => parts.push(format!("{identifier} IS NULL")),
                        Some(value) => {
                            let lhs = sql.bytes(&sql.text(&identifier));
                            let param = sql.bind(Some(value));
                            parts.push(format!("{lhs}={}", sql.bytes(&param)));
                        }
                    }
                }
                parts.join(" AND ")
            };
            let statement = match action {
                Action::Insert => format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    names.join(", "),
                    placeholders.join(", ")
                ),
                Action::Update => format!(
                    "UPDATE {table} SET {} WHERE {predicate}",
                    names
                        .iter()
                        .zip(placeholders)
                        .map(|(name, param)| format!("{name}={param}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Action::Delete => format!("DELETE FROM {table} WHERE {predicate}"),
            };
            if !apply {
                return Ok(json!({"sql":statement}));
            }
            driver
                .control(if mysql {
                    "START TRANSACTION"
                } else {
                    "BEGIN TRANSACTION"
                })
                .await?;
            let count = driver.modify(&statement, &sql.parameters).await?;
            if count != 1 {
                driver.control("ROLLBACK").await?;
                return Err(Error(StatusCode::CONFLICT));
            }
            driver.control("COMMIT").await?;
            Ok(json!({"sql":statement,"affected":count}))
        }
        Operation::Patch { changes } => {
            if !may_edit || keys.is_empty() || changes.is_empty() || changes.len() > 200 {
                return Err(bad());
            }
            // 先构建全部语句，再开事务逐条执行，任一条失败即整体回滚。
            let mut planned = Vec::new();
            for change in changes {
                let mut sql = Sql {
                    mysql,
                    parameters: Vec::new(),
                };
                let name = change.column.as_str();
                if !columns
                    .iter()
                    .any(|(column, editable, _)| column == name && *editable)
                {
                    return Err(bad());
                }
                let before = parse_object(&change.original)?;
                if columns
                    .iter()
                    .any(|(column, _, _)| !before.contains_key(column))
                    || keys
                        .iter()
                        .any(|key| before.get(*key).is_none_or(Value::is_null))
                {
                    return Err(bad());
                }
                let mut parts = Vec::new();
                for (column, _, _) in &columns {
                    let identifier = sql.identifier(column);
                    match scalar(&before[column])? {
                        None => parts.push(format!("{identifier} IS NULL")),
                        Some(value) => {
                            let lhs = sql.bytes(&sql.text(&identifier));
                            let param = sql.bind(Some(value));
                            parts.push(format!("{lhs}={}", sql.bytes(&param)));
                        }
                    }
                }
                let value_param = sql.bind(change.value.clone());
                let statement = format!(
                    "UPDATE {table} SET {}={} WHERE {}",
                    sql.identifier(name),
                    value_param,
                    parts.join(" AND ")
                );
                planned.push((statement, sql.parameters));
            }
            driver
                .control(if mysql {
                    "START TRANSACTION"
                } else {
                    "BEGIN TRANSACTION"
                })
                .await?;
            let mut affected_total = 0u64;
            for (statement, parameters) in planned {
                match driver.modify(&statement, &parameters).await {
                    Ok(1) => affected_total += 1,
                    _ => {
                        let _ = driver.control("ROLLBACK").await;
                        return Err(Error(StatusCode::CONFLICT));
                    }
                }
            }
            driver.control("COMMIT").await?;
            Ok(json!({"affected":affected_total,"changed":changes.len() as u64}))
        }
    }
}

fn scalar(value: &Value) -> Result<Option<String>> {
    match value {
        Value::Null => Ok(None),
        Value::String(value) => Ok(Some(value.clone())),
        Value::Number(value) => Ok(Some(value.to_string())),
        Value::Bool(value) => Ok(Some(if *value { "1" } else { "0" }.into())),
        _ => Err(bad()),
    }
}
