//! Read-only bridge to an operator-pinned research catalogue. The Go import tool
//! validates signatures and ledger evidence; this API checks exact snapshot bytes.
//! No production model transition, filesystem write or caller-controlled path.
use crate::{tenant, AppState};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::{env, fs::File, io::Read, path::Path, sync::Arc};
use swp_api::catalogue_store;

const MAX_BYTES: usize = 2 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Catalogue {
    schema: String,
    scope: String,
    #[serde(rename = "PreviousSHA")]
    previous_sha: String,
    reviews: Vec<ReviewRef>,
    models: Vec<ModelRef>,
    nodes: Vec<serde_json::Value>,
    edges: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct ReviewRef {
    #[serde(rename = "Scope")]
    scope: String,
    #[serde(rename = "State")]
    state: String,
    #[serde(rename = "Decision")]
    decision: String,
}
#[derive(Deserialize)]
struct ModelRef {
    #[serde(rename = "State")]
    state: String,
}
#[derive(Clone)]
pub struct ResearchCatalogue {
    scope: String,
    bytes: Arc<Vec<u8>>,
    database: Option<(PgPool, String)>,
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl ResearchCatalogue {
    fn parse(bytes: Vec<u8>, pin: &str, scope: &str) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES || !digest(pin) || format!("{:x}", Sha256::digest(&bytes)) != pin
        {
            return Err("catalogue size or digest mismatch");
        }
        let c: Catalogue = serde_json::from_slice(&bytes).map_err(|_| "invalid catalogue JSON")?;
        if c.schema != "SWP-research-catalog-v1"
            || c.scope != scope
            || !digest(&c.previous_sha)
            || c.reviews.len() > 64
            || c.models.len() > 64
            || c.nodes.len() > 512
            || c.edges.len() > 512
            || c.reviews.iter().any(|r| {
                r.scope != scope
                    || r.state != "champion_retained"
                    || !matches!(r.decision.as_str(), "reject" | "defer" | "request_research")
            })
            || c.models.iter().any(|m| m.state != "research_only")
        {
            return Err("invalid research catalogue scope or state");
        }
        Ok(Self {
            scope: scope.to_owned(),
            bytes: Arc::new(bytes),
            database: None,
        })
    }
    pub async fn from_configuration(
        scope: &str,
        pool: Option<PgPool>,
    ) -> Result<Option<Self>, &'static str> {
        match env::var("SWP_RESEARCH_CATALOG_DB_SHA256") {
            Err(env::VarError::NotPresent) => {
                if env::var_os("SWP_RESEARCH_CATALOG_DB_URL").is_some() {
                    return Err("catalogue reader URL requires independent pin");
                }
                Self::from_env(scope)
            }
            Ok(pin) => {
                if env::var_os("SWP_RESEARCH_CATALOG_PATH").is_some()
                    || env::var_os("SWP_RESEARCH_CATALOG_SHA256").is_some()
                {
                    return Err("file and database catalogue modes are mutually exclusive");
                }
                pool.ok_or("database catalogue requires postgres backend")?;
                let url = env::var("SWP_RESEARCH_CATALOG_DB_URL")
                    .map_err(|_| "explicit catalogue reader URL required")?;
                let pool = PgPoolOptions::new()
                    .max_connections(4)
                    .acquire_timeout(std::time::Duration::from_secs(5))
                    .connect(&url)
                    .await
                    .map_err(|_| "catalogue reader database connection failed")?;
                let allowed: bool =
                    sqlx::query_scalar("SELECT public.swp_catalogue_identity($1,'reader')")
                        .bind(scope)
                        .fetch_one(&pool)
                        .await
                        .map_err(|_| "catalogue reader identity denied")?;
                if !allowed {
                    return Err("catalogue reader identity denied");
                }
                let snapshot = catalogue_store::read_head(&pool, scope, &pin).await?;
                let mut catalogue = Self::parse(snapshot.into_bytes(), &pin, scope)?;
                catalogue.database = Some((pool, pin));
                Ok(Some(catalogue))
            }
            Err(_) => Err("invalid database catalogue pin"),
        }
    }

    fn from_env(scope: &str) -> Result<Option<Self>, &'static str> {
        match (
            env::var("SWP_RESEARCH_CATALOG_PATH"),
            env::var("SWP_RESEARCH_CATALOG_SHA256"),
        ) {
            (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => Ok(None),
            (Ok(path), Ok(pin)) => {
                // Configuration and parent directory are trusted operator inputs.
                let path = Path::new(&path);
                let meta = path
                    .symlink_metadata()
                    .map_err(|_| "catalogue unavailable")?;
                if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
                    return Err("catalogue must be a bounded regular file");
                }
                let f = File::open(path).map_err(|_| "catalogue unavailable")?;
                if !f.metadata().map_err(|_| "catalogue unavailable")?.is_file() {
                    return Err("catalogue must be regular");
                }
                let mut bytes = Vec::new();
                f.take((MAX_BYTES + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "catalogue read failed")?;
                Self::parse(bytes, &pin, scope).map(Some)
            }
            _ => Err("catalogue path and independent SHA-256 pin must both be configured"),
        }
    }
}
pub async fn get_catalogue(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, (StatusCode, String)> {
    let tenant = tenant(&headers)?;
    let c = state.research_catalogue.as_ref().ok_or((
        StatusCode::NOT_FOUND,
        String::from("research catalogue disabled"),
    ))?;
    if c.scope != tenant.0 {
        return Err((StatusCode::FORBIDDEN, "scope mismatch".into()));
    }
    let bytes = if let Some((pool, pin)) = &c.database {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            catalogue_store::read_head(pool, &c.scope, pin),
        )
        .await
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                String::from("catalogue timed out"),
            )
        })?
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "catalogue head unavailable or stale".into(),
            )
        })?
        .into_bytes()
    } else {
        c.bytes.as_ref().clone()
    };
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (
                header::HeaderName::from_static("x-swp-catalogue-purpose"),
                "historical-research-evidence",
            ),
        ],
        bytes,
    )
        .into_response())
}

pub async fn get_registry(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<axum::Json<serde_json::Value>, (StatusCode, String)> {
    let tenant = tenant(&headers)?;
    let c = state.research_catalogue.as_ref().ok_or((
        StatusCode::NOT_FOUND,
        String::from("research catalogue disabled"),
    ))?;
    if c.scope != tenant.0 {
        return Err((StatusCode::FORBIDDEN, "scope mismatch".into()));
    }
    let (pool, pin) = c.database.as_ref().ok_or((
        StatusCode::NOT_FOUND,
        String::from("persistent research registry disabled"),
    ))?;
    let registry = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        catalogue_store::read_registry(pool, &c.scope, pin),
    )
    .await
    .map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            String::from("registry timed out"),
        )
    })?
    .map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            String::from("registry unavailable or stale"),
        )
    })?;
    Ok(axum::Json(registry))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_pin_tenant_and_research_state() {
        let raw = serde_json::to_vec(&serde_json::json!({"Schema":"SWP-research-catalog-v1","Scope":"cell-a","PreviousSHA":"0".repeat(64),"Reviews":[{"Scope":"cell-a","State":"champion_retained","Decision":"reject"}],"Models":[{"State":"research_only"}],"Nodes":[],"Edges":[]})).unwrap();
        let pin = format!("{:x}", Sha256::digest(&raw));
        assert!(ResearchCatalogue::parse(raw.clone(), &pin, "cell-a").is_ok());
        assert!(ResearchCatalogue::parse(raw.clone(), &pin, "cell-b").is_err());
        assert!(ResearchCatalogue::parse(raw, &"0".repeat(64), "cell-a").is_err());
    }
}
