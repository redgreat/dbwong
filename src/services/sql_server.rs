use futures_util::TryStreamExt;
use percent_encoding::percent_decode_str;
use std::error::Error;
use tiberius::{AuthMethod, Client, ColumnData, Config, EncryptionLevel, FromSql};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

type DriverError = Box<dyn Error + Send + Sync>;

pub async fn connect(dsn: &str) -> Result<Client<Compat<TcpStream>>, DriverError> {
    let url = url::Url::parse(dsn)?;
    if url.scheme() != "sqlserver" {
        return Err("invalid SQL Server connection scheme".into());
    }
    let mut config = Config::new();
    config.host(
        url.host_str()
            .ok_or("missing host")?
            .trim_matches(['[', ']']),
    );
    config.port(url.port().unwrap_or(1433));
    let database = percent_decode_str(url.path().trim_start_matches('/')).decode_utf8()?;
    if !database.is_empty() {
        config.database(database.as_ref());
    }
    let username = percent_decode_str(url.username()).decode_utf8()?;
    let password = percent_decode_str(url.password().unwrap_or_default()).decode_utf8()?;
    config.authentication(AuthMethod::sql_server(username.as_ref(), password.as_ref()));
    config.encryption(EncryptionLevel::Required);
    let tcp = TcpStream::connect(config.get_addr()).await?;
    tcp.set_nodelay(true)?;
    Ok(Client::connect(config, tcp.compat_write()).await?)
}

pub async fn run(
    dsn: &str,
    sql: &str,
    read_only: bool,
    explain: bool,
) -> Result<super::SqlResult, DriverError> {
    let mut connection = connect(dsn).await?;
    run_on(&mut connection, sql, read_only, explain).await
}

pub(crate) async fn run_on(
    connection: &mut Client<Compat<TcpStream>>,
    sql: &str,
    read_only: bool,
    explain: bool,
) -> Result<super::SqlResult, DriverError> {
    if !read_only {
        let affected = connection.execute(sql, &[]).await?.total();
        return Ok((vec![], vec![], vec![], false, Some(affected)));
    }
    if explain {
        // SHOWPLAN must be enabled in its own batch. Any failure stops before sending the query.
        connection
            .simple_query("SET SHOWPLAN_XML ON")
            .await?
            .into_results()
            .await?;
    }
    let mut response = if explain {
        connection.simple_query(sql).await?
    } else {
        connection.query(sql, &[]).await?
    };
    let columns = response.columns().await?.unwrap_or_default();
    let types = columns
        .iter()
        .map(|col| format!("{:?}", col.column_type()))
        .collect();
    let columns = columns.iter().map(|col| col.name().to_owned()).collect();
    let mut response = response.into_row_stream();
    let mut rows = Vec::new();
    while rows.len() < 100 {
        let Some(row) = response.try_next().await? else {
            return Ok((columns, types, rows, false, None));
        };
        rows.push(row.cells().map(|(_, value)| cell(value)).collect());
    }
    let truncated = response.try_next().await?.is_some();
    Ok((columns, types, rows, truncated, None))
}

/// 流式读取最多 `cap + 1` 行，用于 Excel 导出。
pub async fn read(
    client: &mut Client<Compat<TcpStream>>,
    sql: &str,
    parameters: &[Option<String>],
    cap: usize,
) -> Result<(Vec<String>, Vec<String>, Vec<Vec<Option<String>>>, bool), DriverError> {
    let params: Vec<&dyn tiberius::ToSql> = parameters
        .iter()
        .map(|value| value as &dyn tiberius::ToSql)
        .collect();
    let mut response = client.query(sql, &params).await?;
    let metadata = response.columns().await?.unwrap_or_default();
    let columns = metadata
        .iter()
        .map(|column| column.name().to_owned())
        .collect();
    let types = metadata
        .iter()
        .map(|column| format!("{:?}", column.column_type()))
        .collect();
    let mut stream = response.into_row_stream();
    let mut rows = Vec::new();
    while rows.len() < cap {
        let Some(row) = stream.try_next().await? else {
            return Ok((columns, types, rows, false));
        };
        rows.push(row.cells().map(|(_, value)| cell(value)).collect());
    }
    let truncated = stream.try_next().await?.is_some();
    Ok((columns, types, rows, truncated))
}

pub(crate) fn cell(data: &ColumnData<'static>) -> Option<String> {
    let display = |value: &dyn std::fmt::Display| value.to_string();
    match data {
        ColumnData::U8(v) => v.as_ref().map(|x| display(x)),
        ColumnData::I16(v) => v.as_ref().map(|x| display(x)),
        ColumnData::I32(v) => v.as_ref().map(|x| display(x)),
        ColumnData::I64(v) => v.as_ref().map(|x| display(x)),
        ColumnData::F32(v) => v.as_ref().map(|x| display(x)),
        ColumnData::F64(v) => v.as_ref().map(|x| display(x)),
        ColumnData::Bit(v) => v.as_ref().map(|x| display(x)),
        ColumnData::Numeric(v) => v.as_ref().map(|x| display(x)),
        ColumnData::Guid(v) => v.as_ref().map(|x| display(x)),
        ColumnData::Xml(v) => v
            .as_ref()
            .map(|x| x.to_string().chars().take(65536).collect()),
        ColumnData::String(v) => v.as_ref().map(|x| x.chars().take(4096).collect()),
        ColumnData::Binary(v) => v.as_ref().map(|x| {
            x.iter()
                .take(32)
                .map(|byte| format!("{byte:02x}"))
                .collect()
        }),
        ColumnData::Date(_) => chrono::NaiveDate::from_sql(data)
            .ok()
            .flatten()
            .map(|value| value.to_string()),
        ColumnData::Time(_) => chrono::NaiveTime::from_sql(data)
            .ok()
            .flatten()
            .map(|value| value.to_string()),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => {
            chrono::NaiveDateTime::from_sql(data)
                .ok()
                .flatten()
                .map(|value| value.to_string())
        }
        ColumnData::DateTimeOffset(_) => chrono::DateTime::<chrono::FixedOffset>::from_sql(data)
            .ok()
            .flatten()
            .map(|value| value.to_rfc3339()),
    }
}

pub async fn batch(
    dsn: &str,
    statements: &[(String, i32)],
) -> Result<serde_json::Value, DriverError> {
    use serde_json::json;
    let mut client = connect(dsn).await?;
    client
        .simple_query("BEGIN TRANSACTION")
        .await?
        .into_results()
        .await?;
    let mut results = Vec::new();
    for (index, (sql, level)) in statements.iter().enumerate() {
        match batch_results(&mut client, sql, *level == 1, index + 1).await {
            Ok(mut sets) => results.append(&mut sets),
            Err(_) => {
                client
                    .simple_query("IF @@TRANCOUNT > 0 ROLLBACK TRANSACTION")
                    .await?
                    .into_results()
                    .await?;
                return Ok(json!({"results":results,"failed_at":index+1,"rolled_back":true}));
            }
        }
    }
    client
        .simple_query("COMMIT TRANSACTION")
        .await?
        .into_results()
        .await?;
    Ok(json!({"results":results,"failed_at":null,"rolled_back":false}))
}

async fn batch_results(
    client: &mut Client<Compat<TcpStream>>,
    sql: &str,
    read: bool,
    statement: usize,
) -> Result<Vec<serde_json::Value>, DriverError> {
    use serde_json::json;
    use tiberius::QueryItem;
    if !read {
        let affected = client.execute(sql, &[]).await?.total();
        return Ok(vec![
            json!({"statement":statement,"result_set":1,"columns":[],"types":[],"rows":[],"affected":affected}),
        ]);
    }
    let mut stream = client.query(sql, &[]).await?;
    let mut sets = Vec::new();
    let mut current = None;
    while let Some(item) = stream.try_next().await? {
        match item {
            QueryItem::Metadata(meta) => {
                if let Some((columns, types, rows, truncated, result_set)) = current.take() {
                    sets.push(json!({"statement":statement,"result_set":result_set,"columns":columns,"types":types,"rows":rows,"truncated":truncated}));
                }
                if sets.len() == 16 {
                    return Err("SQL Server result set limit exceeded".into());
                }
                current = Some((
                    meta.columns()
                        .iter()
                        .map(|col| col.name().to_owned())
                        .collect::<Vec<_>>(),
                    meta.columns()
                        .iter()
                        .map(|col| format!("{:?}", col.column_type()))
                        .collect::<Vec<_>>(),
                    Vec::<Vec<Option<String>>>::new(),
                    false,
                    meta.result_index() + 1,
                ));
            }
            QueryItem::Row(row) => {
                let Some((_, _, rows, truncated, _)) = current.as_mut() else {
                    return Err("SQL Server row without result metadata".into());
                };
                if rows.len() < 100 {
                    rows.push(row.cells().map(|(_, value)| cell(value)).collect());
                } else {
                    *truncated = true;
                }
            }
        }
    }
    if let Some((columns, types, rows, truncated, result_set)) = current {
        sets.push(json!({"statement":statement,"result_set":result_set,"columns":columns,"types":types,"rows":rows,"truncated":truncated}));
    }
    Ok(sets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiberius::time::{Date, Time};

    #[test]
    fn renders_temporal_cells_and_preserves_null() {
        assert_eq!(
            cell(&ColumnData::Date(Some(Date::new(0)))).as_deref(),
            Some("0001-01-01")
        );
        assert_eq!(
            cell(&ColumnData::Time(Some(Time::new(12_345_678, 7)))).as_deref(),
            Some("00:00:01.234567800")
        );
        assert_eq!(cell(&ColumnData::DateTime2(None)), None);
    }
}
