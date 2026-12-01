use mysql_async::{Conn, Opts, OptsBuilder, Params, Value, prelude::Queryable};

use super::SqlResult;

pub(crate) fn options(dsn: &str, schema: Option<&str>) -> Result<Opts, mysql_async::Error> {
    let options = Opts::from_url(dsn)?;
    Ok(match schema {
        Some(schema) => OptsBuilder::from_opts(options).db_name(Some(schema)).into(),
        None => options,
    })
}

pub async fn run(
    dsn: &str,
    sql: &str,
    read_only: bool,
    schema: Option<&str>,
) -> Result<SqlResult, mysql_async::Error> {
    let mut connection = Conn::new(options(dsn, schema)?).await?;
    if read_only {
        connection.query_drop("START TRANSACTION READ ONLY").await?;
    }
    run_on(&mut connection, sql, read_only).await
}

pub async fn cancellable_read(
    dsn: &str,
    sql: &str,
    token: &tokio_util::sync::CancellationToken,
    schema: Option<&str>,
) -> Result<SqlResult, bool> {
    let options = options(dsn, schema).map_err(|_| true)?;
    let mut connection = tokio::select! {
        biased;
        _ = token.cancelled() => return Err(false),
        connection = Conn::new(options.clone()) => connection.map_err(|_| true)?,
    };
    connection
        .query_drop("START TRANSACTION READ ONLY")
        .await
        .map_err(|_| true)?;
    if token.is_cancelled() {
        return Err(false);
    }
    let id = connection.id();
    let query = run_on(&mut connection, sql, true);
    tokio::pin!(query);
    let result = tokio::select! {
        result = &mut query => result,
        _ = token.cancelled() => {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                let mut controller = Conn::new(options).await?;
                controller.query_drop(format!("KILL QUERY {id}")).await
            }).await;
            query.await
        }
    };
    result.map_err(|error| {
        !matches!(error, mysql_async::Error::Server(error) if error.code == 1317 && token.is_cancelled())
    })
}

pub(crate) async fn run_on(
    connection: &mut Conn,
    sql: &str,
    read_only: bool,
) -> Result<SqlResult, mysql_async::Error> {
    if !read_only {
        connection.exec_drop(sql, ()).await?;
        return Ok((
            vec![],
            vec![],
            vec![],
            false,
            Some(connection.affected_rows()),
        ));
    }
    let mut result = connection.exec_iter(sql, ()).await?;
    let columns = result
        .columns_ref()
        .iter()
        .map(|col| col.name_str().into_owned())
        .collect();
    let types = result
        .columns_ref()
        .iter()
        .map(|col| format!("{:?}", col.column_type()))
        .collect();
    let mut rows = Vec::new();
    while rows.len() < 100 {
        let Some(row) = result.next().await? else {
            return Ok((columns, types, rows, false, None));
        };
        rows.push(row.unwrap().into_iter().map(cell).collect());
    }
    let truncated = result.next().await?.is_some();
    Ok((columns, types, rows, truncated, None))
}

/// 流式读取最多 `cap + 1` 行，用于 Excel 导出。
pub async fn read(
    connection: &mut Conn,
    sql: &str,
    parameters: Vec<Option<String>>,
    cap: usize,
) -> Result<(Vec<String>, Vec<String>, Vec<Vec<Option<String>>>, bool), mysql_async::Error> {
    let params = Params::Positional(
        parameters
            .iter()
            .map(|value| value.as_deref().into())
            .collect(),
    );
    let mut result = connection.exec_iter(sql, params).await?;
    let columns = result
        .columns_ref()
        .iter()
        .map(|column| column.name_str().into_owned())
        .collect();
    let types = result
        .columns_ref()
        .iter()
        .map(|column| format!("{:?}", column.column_type()))
        .collect();
    let mut rows = Vec::new();
    while rows.len() < cap {
        let Some(row) = result.next().await? else {
            return Ok((columns, types, rows, false));
        };
        rows.push(row.unwrap().into_iter().map(cell).collect());
    }
    let truncated = result.next().await?.is_some();
    Ok((columns, types, rows, truncated))
}

pub(crate) fn cell(value: Value) -> Option<String> {
    Some(match value {
        Value::NULL => return None,
        Value::Bytes(value) => {
            String::from_utf8_lossy(&value[..value.len().min(4096)]).into_owned()
        }
        Value::Int(value) => value.to_string(),
        Value::UInt(value) => value.to_string(),
        Value::Float(value) => value.to_string(),
        Value::Double(value) => value.to_string(),
        Value::Date(y, m, d, h, minute, s, us) => {
            format!("{y:04}-{m:02}-{d:02} {h:02}:{minute:02}:{s:02}.{us:06}")
        }
        Value::Time(negative, days, h, m, s, us) => format!(
            "{}{}:{m:02}:{s:02}.{us:06}",
            if negative { "-" } else { "" },
            u64::from(days) * 24 + u64::from(h)
        ),
    })
}

pub async fn batch(
    dsn: &str,
    statements: &[(String, i32)],
    schema: Option<&str>,
) -> Result<serde_json::Value, mysql_async::Error> {
    use serde_json::json;
    let mut connection = Conn::new(options(dsn, schema)?).await?;
    let read_only = statements.iter().all(|(_, level)| *level == 1);
    let has_ddl = statements.iter().any(|(_, level)| *level == 3);
    connection
        .query_drop(if read_only {
            "START TRANSACTION READ ONLY"
        } else {
            "START TRANSACTION"
        })
        .await?;
    let mut results = Vec::new();
    for (index, (sql, level)) in statements.iter().enumerate() {
        match run_on(&mut connection,sql,*level==1).await {
            Ok((columns,types,rows,truncated,affected))=>results.push(json!({
                "statement":index+1,"columns":columns,"types":types,"rows":rows,"truncated":truncated,"affected":affected
            })),
            Err(_)=>{
                connection.query_drop("ROLLBACK").await?;
                return Ok(json!({"results":results,"failed_at":index+1,"rolled_back":!has_ddl,"partial_commit_possible":has_ddl}));
            }
        }
    }
    connection
        .query_drop(if read_only { "ROLLBACK" } else { "COMMIT" })
        .await?;
    Ok(json!({"results":results,"failed_at":null,"rolled_back":false}))
}
