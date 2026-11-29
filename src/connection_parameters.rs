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

pub fn display_fields(dsn: &str) -> Option<serde_json::Value> {
    use percent_encoding::percent_decode_str;
    let parsed = Url::parse(dsn).ok()?;
    let host = parsed.host_str()?;
    let port = parsed.port().unwrap_or(match parsed.scheme() {
        "mysql" => 3306,
        "postgres" | "postgresql" => 5432,
        "sqlserver" => 1433,
        "mongodb" => 27017,
        "redis" | "rediss" => 6379,
        _ => return None,
    });
    Some(serde_json::json!({
        "host":host, "port":port,
        "database":percent_decode_str(parsed.path().trim_start_matches('/')).decode_utf8().ok()?,
        "username":percent_decode_str(parsed.username()).decode_utf8().ok()?,
    }))
}

impl Parameters {
    pub fn replace_dsn(mut self, engine: &str, previous: &str) -> Result<String> {
        let previous = Url::parse(previous).ok();
        if self.password.is_empty() {
            if let Some(password) = previous.as_ref().and_then(Url::password) {
                let fields = previous
                    .as_ref()
                    .and_then(|url| display_fields(url.as_str()))
                    .ok_or(Error(StatusCode::BAD_REQUEST))?;
                let same_host = fields["host"].as_str().is_some_and(|host| {
                    host.trim_matches(['[', ']'])
                        .eq_ignore_ascii_case(self.host.trim().trim_matches(['[', ']']))
                });
                if !same_host
                    || fields["port"].as_u64() != Some(u64::from(self.port))
                    || fields["username"].as_str() != Some(self.username.trim())
                {
                    return Err(Error(StatusCode::BAD_REQUEST));
                }
                self.password = percent_encoding::percent_decode_str(password)
                    .decode_utf8()
                    .map_err(|_| Error(StatusCode::BAD_REQUEST))?
                    .into_owned();
            }
        }
        let updated = self.to_dsn(engine)?;
        let Some(previous) = previous else {
            return Ok(updated);
        };
        let mut url = Url::parse(&updated).map_err(|_| Error(StatusCode::BAD_REQUEST))?;
        url.set_query(previous.query());
        if matches!(previous.scheme(), "rediss") && engine == "redis" {
            url.set_scheme(previous.scheme())
                .map_err(|_| Error(StatusCode::BAD_REQUEST))?;
        }
        Ok(url.into())
    }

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
