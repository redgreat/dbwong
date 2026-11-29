use crate::{App, Error, Result, identity};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use std::{collections::HashMap, sync::Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct Registry {
    active: Mutex<HashMap<(String, String), CancellationToken>>,
}

pub struct Run<'a> {
    pub token: CancellationToken,
    registry: &'a Registry,
    key: (String, String),
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.registry.active.lock() {
            active.remove(&self.key);
        }
    }
}

impl Registry {
    pub fn register(&self, actor: &str, id: &str) -> Result<Run<'_>> {
        if !valid_run_id(id) {
            return Err(Error(StatusCode::BAD_REQUEST));
        }
        let mut active = self
            .active
            .lock()
            .map_err(|_| Error(StatusCode::SERVICE_UNAVAILABLE))?;
        let key = (actor.to_owned(), id.to_owned());
        if active.contains_key(&key) || active.len() >= 128 {
            return Err(Error(StatusCode::CONFLICT));
        }
        let token = CancellationToken::new();
        active.insert(key.clone(), token.clone());
        Ok(Run {
            token,
            registry: self,
            key,
        })
    }
}

fn valid_run_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[derive(Deserialize)]
pub struct Cancel {
    run_id: String,
}

pub async fn cancel(
    State(app): State<App>,
    headers: HeaderMap,
    Json(input): Json<Cancel>,
) -> Result<StatusCode> {
    app.same_origin(&headers)?;
    if !valid_run_id(&input.run_id) {
        return Err(Error(StatusCode::BAD_REQUEST));
    }
    let db = app.db().await?;
    let actor = identity(&db, &headers, false).await?;
    let token = app
        .runs
        .active
        .lock()
        .map_err(|_| Error(StatusCode::SERVICE_UNAVAILABLE))?
        .get(&(actor, input.run_id))
        .cloned()
        .ok_or(Error(StatusCode::NOT_FOUND))?;
    token.cancel();
    Ok(StatusCode::ACCEPTED)
}
