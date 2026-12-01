use postgres_native_tls::MakeTlsConnector;
use tokio_postgres::{Client, Error};

pub async fn connect(dsn: &str) -> Result<Client, Box<dyn std::error::Error + Send + Sync>> {
    let config: tokio_postgres::Config = dsn.parse()?;
    let tls = native_tls::TlsConnector::new()?;
    let (client, connection) = config.connect(MakeTlsConnector::new(tls)).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(client)
}

pub async fn check(dsn: &str) -> bool {
    match connect(dsn).await {
        Ok(client) => client.simple_query("SELECT 1").await.is_ok(),
        Err(_) => false,
    }
}

const LIMITS: &str = "SET LOCAL statement_timeout = '4s'; SET LOCAL lock_timeout = '2s'";

pub async fn set_schema(
    client: &impl tokio_postgres::GenericClient,
    schema: &str,
    local: bool,
) -> Result<(), Error> {
    client
        .query_one(
            "SELECT pg_catalog.set_config('search_path', pg_catalog.quote_ident($1), $2)",
            &[&schema, &local],
        )
        .await?;
    Ok(())
}

pub async fn run(
    client: &mut Client,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    read_only: bool,
    schema: Option<&str>,
) -> Result<super::SqlResult, Error> {
    let tx = client
        .build_transaction()
        .read_only(read_only)
        .start()
        .await?;
    tx.batch_execute(LIMITS).await?;
    if let Some(schema) = schema {
        set_schema(&tx, schema, true).await?;
    }
    let result = statement(&tx, sql, params, read_only).await?;
    if read_only {
        tx.rollback().await?;
    } else {
        tx.commit().await?;
    }
    Ok(result)
}

pub async fn batch(
    client: &mut Client,
    statements: &[(String, bool)],
    schema: Option<&str>,
) -> Result<serde_json::Value, Error> {
    let read_only = statements.iter().all(|(_, read)| *read);
    let tx = client
        .build_transaction()
        .read_only(read_only)
        .start()
        .await?;
    tx.batch_execute(LIMITS).await?;
    if let Some(schema) = schema {
        set_schema(&tx, schema, true).await?;
    }
    let mut results = Vec::new();
    for (index, (sql, read)) in statements.iter().enumerate() {
        match statement(&tx,sql,&[],*read).await {
            Ok((columns,types,rows,truncated,affected))=>results.push(serde_json::json!({
                "statement":index+1,"columns":columns,"types":types,"rows":rows,"truncated":truncated,"affected":affected
            })),
            Err(_) => {
                tx.rollback().await?;
                return Ok(serde_json::json!({"results":results,"failed_at":index+1,"rolled_back":true}));
            }
        }
    }
    if read_only {
        tx.rollback().await?;
    } else {
        tx.commit().await?;
    }
    Ok(serde_json::json!({"results":results,"failed_at":null,"rolled_back":false}))
}

async fn statement(
    tx: &tokio_postgres::Transaction<'_>,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    read: bool,
) -> Result<super::SqlResult, Error> {
    const MAX_ROWS: i32 = 100;
    let statement = tx.prepare(sql).await?;
    if !read {
        let count = tx.execute(&statement, params).await?;
        return Ok((Vec::new(), Vec::new(), Vec::new(), false, Some(count)));
    }
    let types = statement
        .columns()
        .iter()
        .map(|column| column.type_().name().to_owned())
        .collect();
    let columns = statement
        .columns()
        .iter()
        .map(|column| column.name().to_owned())
        .collect();
    let portal = tx.bind(&statement, params).await?;
    let raw = tx.query_portal(&portal, MAX_ROWS + 1).await?;
    let truncated = raw.len() > MAX_ROWS as usize;
    let rows = raw.iter().take(MAX_ROWS as usize).map(render_row).collect();
    Ok((columns, types, rows, truncated, None))
}

pub async fn in_transaction(
    client: &Client,
    sql: &str,
    read: bool,
) -> Result<super::SqlResult, Error> {
    use futures_util::TryStreamExt;
    let statement = client.prepare(sql).await?;
    if !read {
        let affected = client.execute(&statement, &[]).await?;
        return Ok((Vec::new(), Vec::new(), Vec::new(), false, Some(affected)));
    }
    let columns = statement
        .columns()
        .iter()
        .map(|column| column.name().to_owned())
        .collect();
    let types = statement
        .columns()
        .iter()
        .map(|column| column.type_().name().to_owned())
        .collect();
    let parameters = std::iter::empty::<&(dyn tokio_postgres::types::ToSql + Sync)>();
    let stream = client.query_raw(&statement, parameters).await?;
    tokio::pin!(stream);
    let mut rows = Vec::new();
    while rows.len() < 100 {
        let Some(row) = stream.try_next().await? else {
            return Ok((columns, types, rows, false, None));
        };
        rows.push(render_row(&row));
    }
    let truncated = stream.try_next().await?.is_some();
    Ok((columns, types, rows, truncated, None))
}

/// 流式读取最多 `cap + 1` 行，用于 Excel 导出。返回列名、类型名、行和是否截断。
pub async fn read(
    client: &Client,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    cap: usize,
) -> Result<(Vec<String>, Vec<String>, Vec<Vec<Option<String>>>, bool), Error> {
    use futures_util::TryStreamExt;
    let statement = client.prepare(sql).await?;
    let columns = statement
        .columns()
        .iter()
        .map(|column| column.name().to_owned())
        .collect();
    let types = statement
        .columns()
        .iter()
        .map(|column| column.type_().name().to_owned())
        .collect();
    let stream = client.query_raw(&statement, params.iter().copied()).await?;
    tokio::pin!(stream);
    let mut rows = Vec::new();
    while rows.len() < cap {
        let Some(row) = stream.try_next().await? else {
            return Ok((columns, types, rows, false));
        };
        rows.push(render_row(&row));
    }
    let truncated = stream.try_next().await?.is_some();
    Ok((columns, types, rows, truncated))
}

fn render_row(row: &tokio_postgres::Row) -> Vec<Option<String>> {
    use tokio_postgres::types::Type;
    row.columns()
        .iter()
        .enumerate()
        .map(|(index, column)| match *column.type_() {
            Type::BOOL => cell::<bool>(row, index),
            Type::INT2 => cell::<i16>(row, index),
            Type::INT4 => cell::<i32>(row, index),
            Type::INT8 => cell::<i64>(row, index),
            Type::FLOAT4 => cell::<f32>(row, index),
            Type::FLOAT8 => cell::<f64>(row, index),
            Type::NUMERIC => cell::<Numeric>(row, index),
            Type::DATE => cell::<chrono::NaiveDate>(row, index),
            Type::TIME => cell::<chrono::NaiveTime>(row, index),
            Type::TIMESTAMP => cell::<chrono::NaiveDateTime>(row, index),
            Type::TIMESTAMPTZ => cell::<chrono::DateTime<chrono::Utc>>(row, index),
            Type::JSON | Type::JSONB => cell::<serde_json::Value>(row, index),
            Type::BYTEA => row
                .try_get::<_, Option<Vec<u8>>>(index)
                .ok()
                .flatten()
                .map(|bytes| {
                    let preview: String = bytes
                        .iter()
                        .take(64)
                        .map(|byte| format!("{byte:02x}"))
                        .collect();
                    format!("0x{preview}{}", if bytes.len() > 64 { "…" } else { "" })
                }),

            Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME => cell::<String>(row, index),
            _ => Some(format!("[{}]", column.type_().name())),
        })
        .collect()
}
fn cell<T>(row: &tokio_postgres::Row, index: usize) -> Option<String>
where
    T: tokio_postgres::types::FromSqlOwned + ToString,
{
    match row.try_get::<_, Option<T>>(index) {
        Ok(value) => value.map(|value| value.to_string().chars().take(4096).collect()),
        Err(_) => Some("[无法解码]".to_owned()),
    }
}

struct Numeric(String);
impl std::fmt::Display for Numeric {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl<'a> tokio_postgres::types::FromSql<'a> for Numeric {
    fn accepts(ty: &tokio_postgres::types::Type) -> bool {
        *ty == tokio_postgres::types::Type::NUMERIC
    }
    fn from_sql(
        _: &tokio_postgres::types::Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        if raw.len() < 8 || raw.len() % 2 != 0 {
            return Err("invalid numeric encoding".into());
        }
        let read = |i| u16::from_be_bytes([raw[i], raw[i + 1]]);
        let count = usize::from(read(0));
        if raw.len() != 8 + 2 * count {
            return Err("invalid numeric length".into());
        }
        let weight = i32::from(read(2) as i16);
        let sign = read(4);
        let scale = usize::from(read(6));
        let mut text = match sign {
            0 => String::new(),
            0x4000 => "-".into(),
            0xc000 => return Ok(Self("NaN".into())),
            0xd000 => return Ok(Self("Infinity".into())),
            0xf000 => return Ok(Self("-Infinity".into())),
            _ => return Err("invalid numeric sign".into()),
        };
        let digit = |group: i32| {
            let index = weight - group;
            if index >= 0 && (index as usize) < count {
                read(8 + 2 * index as usize)
            } else {
                0
            }
        };
        if weight > 8192 || scale > 16383 {
            return Err("numeric preview too large".into());
        }
        use std::fmt::Write;
        if weight < 0 {
            text.push('0');
        } else {
            write!(text, "{}", digit(weight))?;
            for group in (0..weight).rev() {
                write!(text, "{:04}", digit(group))?;
            }
        }
        if scale > 0 {
            text.push('.');
            let base = text.len();
            for group in 1..=scale.div_ceil(4) {
                write!(text, "{:04}", digit(-(group as i32)))?;
            }
            text.truncate(base + scale);
        }
        Ok(Self(text))
    }
}
