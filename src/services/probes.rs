use std::error::Error;

type ProbeResult = Result<(), Box<dyn Error + Send + Sync>>;

pub fn supports(engine: &str) -> bool {
    matches!(engine, "postgres" | "mysql" | "mssql" | "mongo" | "redis")
}

pub async fn check(engine: &str, dsn: &str) -> bool {
    match engine {
        "postgres" => super::postgres::check(dsn).await,
        "mysql" => mysql(dsn).await.is_ok(),
        "mssql" => sql_server(dsn).await.is_ok(),
        "mongo" => mongo(dsn).await.is_ok(),
        "redis" => redis(dsn).await.is_ok(),
        _ => false,
    }
}

async fn mysql(dsn: &str) -> ProbeResult {
    use mysql_async::prelude::Queryable;
    let opts = mysql_async::Opts::from_url(dsn)?;
    let mut client = mysql_async::Conn::new(opts).await?;
    client.query_drop("SELECT 1").await?;
    client.disconnect().await?;
    Ok(())
}

async fn sql_server(dsn: &str) -> ProbeResult {
    let mut client = super::sql_server::connect(dsn).await?;
    client.simple_query("SELECT 1").await?.into_row().await?;
    Ok(())
}

async fn mongo(dsn: &str) -> ProbeResult {
    let client = mongodb::Client::with_uri_str(dsn).await?;
    let database = client
        .default_database()
        .unwrap_or_else(|| client.database("admin"));
    database
        .run_command(mongodb::bson::doc! {"ping": 1})
        .await?;
    Ok(())
}

async fn redis(dsn: &str) -> ProbeResult {
    let client = redis::Client::open(dsn)?;
    let mut connection = client.get_multiplexed_async_connection().await?;
    let response: String = redis::cmd("PING").query_async(&mut connection).await?;
    if response != "PONG" {
        return Err("unexpected Redis ping response".into());
    }
    Ok(())
}
