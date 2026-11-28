use super::{Error, Result};
use axum::http::StatusCode;
use serde::Deserialize;
use url::{Host, Url};

#[derive(Deserialize)]
pub struct Parameters {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
}

impl Parameters {
    pub fn to_dsn(&self, engine: &str) -> Result<String> {
        let invalid = || Error(StatusCode::BAD_REQUEST);
        let scheme = match engine {
            "mysql" => "mysql",
            "postgres" => "postgresql",
            "mssql" => "sqlserver",
            "mongo" => "mongodb",
            "redis" => "redis",
            _ => return Err(invalid()),
        };
        let host = self.host.trim();
        let host = if host.parse::<std::net::Ipv6Addr>().is_ok() {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        let host = Host::parse(&host).map_err(|_| invalid())?;
        let database = self.database.trim();
        if self.port == 0
            || (engine != "redis" && (database.is_empty() || self.username.trim().is_empty()))
            || (engine == "redis" && database.parse::<u32>().is_err())
            || (self.username.is_empty() && !self.password.is_empty() && engine != "redis")
            || self.password.contains('\0')
            || matches!(database, "." | "..")
        {
            return Err(invalid());
        }
        let mut dsn =
            Url::parse(&format!("{scheme}://{host}:{}", self.port)).map_err(|_| invalid())?;
        dsn.set_username(&self.username.trim().replace('%', "%25"))
            .map_err(|_| invalid())?;
        if !self.password.is_empty() {
            dsn.set_password(Some(&self.password.replace('%', "%25")))
                .map_err(|_| invalid())?;
        }
        dsn.path_segments_mut()
            .map_err(|_| invalid())?
            .push(database);
        Ok(dsn.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_parameters_round_trip() {
        let params = Parameters {
            host: "::1".into(),
            port: 5432,
            database: "data set/1".into(),
            username: "dba@example%".into(),
            password: "p@ss:#/%20".into(),
        };
        let dsn = params.to_dsn("postgres").ok().unwrap();
        let cfg: tokio_postgres::Config = dsn.parse().unwrap();
        assert_eq!(cfg.get_user(), Some(params.username.as_str()));
        assert_eq!(cfg.get_dbname(), Some(params.database.as_str()));
        assert_eq!(cfg.get_password(), Some(params.password.as_bytes()));
    }
}
