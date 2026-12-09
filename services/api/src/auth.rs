use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{env, sync::Arc};
use subtle::ConstantTimeEq;

pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
pub struct AuthConfig {
    tenant: String,
    read: [u8; 32],
    write: [u8; 32],
}
impl AuthConfig {
    fn new(tenant: &str, read: &str, write: &str) -> Result<Self, &'static str> {
        if !valid_id(tenant)
            || read.len() < 32
            || write.len() < 32
            || read == write
            || !read.bytes().all(|b| b.is_ascii_graphic())
            || !write.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err("invalid cell identity or credentials");
        }
        Ok(Self {
            tenant: tenant.into(),
            read: Sha256::digest(read.as_bytes()).into(),
            write: Sha256::digest(write.as_bytes()).into(),
        })
    }
    pub fn scope(&self) -> &str {
        &self.tenant
    }
    pub fn from_env() -> Result<Self, &'static str> {
        Self::new(
            &env::var("SWP_CELL_TENANT").map_err(|_| "missing cell tenant")?,
            &env::var("SWP_READ_TOKEN").map_err(|_| "missing read token")?,
            &env::var("SWP_INGEST_TOKEN").map_err(|_| "missing ingestion token")?,
        )
    }
    fn authorize(
        &self,
        h: &HeaderMap,
        method: &Method,
        path: &str,
    ) -> Result<&'static str, StatusCode> {
        if h.get_all("authorization").iter().count() != 1 {
            return Err(StatusCode::UNAUTHORIZED);
        }
        if h.get_all("x-swp-tenant").iter().count() > 1 {
            return Err(StatusCode::FORBIDDEN);
        }
        let raw = h
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| v.len() <= 1024)
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let digest: [u8; 32] = Sha256::digest(raw.as_bytes()).into();
        let is_read = bool::from(digest.ct_eq(&self.read));
        let is_write = bool::from(digest.ct_eq(&self.write));
        if !is_read && !is_write {
            return Err(StatusCode::UNAUTHORIZED);
        }
        if let Some(v) = h.get("x-swp-tenant") {
            if v.to_str().ok() != Some(self.tenant.as_str()) {
                return Err(StatusCode::FORBIDDEN);
            }
        }
        let ingest = *method == Method::POST
            && matches!(
                path,
                "/api/v1/sources" | "/api/v1/ingest/geojson" | "/api/v1/knowledge/documents"
            );
        let read = (*method == Method::GET
            && (path == "/api/v1/world/snapshot"
                || path == "/api/v1/knowledge/search"
                || path.starts_with("/api/v1/world/entities/")
                || path.starts_with("/api/v1/context/entities/")
                || path.starts_with("/api/v1/decisions/")
                || path.starts_with("/api/v1/time-machine/snapshots/")))
            || (*method == Method::POST
                && matches!(
                    path,
                    "/api/v1/geo/compile"
                        | "/api/v1/geo/preview"
                        | "/api/v1/geo/execute"
                        | "/api/v1/assurance/evaluate"
                        | "/api/v1/voice/intent"
                ))
            || (*method == Method::POST
                && path.starts_with("/api/v1/decisions/")
                && (path.ends_with("/replay") || path.ends_with("/compare")))
            || (*method == Method::POST
                && path.starts_with("/api/v1/time-machine/entities/")
                && path.ends_with("/capture"))
            || (*method == Method::POST
                && path.starts_with("/api/v1/time-machine/snapshots/")
                && path.ends_with("/replay"));
        let read = read
            || (*method == Method::GET
                && matches!(
                    path,
                    "/api/v1/models/registry"
                        | "/api/v1/research/catalog"
                        | "/api/v1/research/registry"
                ))
            || (*method == Method::POST
                && (path == "/api/v1/models/infer"
                    || (path.starts_with("/api/v1/models/captures/")
                        && (path.ends_with("/replay")
                            || path.ends_with("/evaluate")
                            || path.ends_with("/evidence")))));
        if is_write && ingest {
            Ok("ingestor")
        } else if is_read && read {
            Ok("operator")
        } else {
            Err(StatusCode::FORBIDDEN)
        }
    }
}
pub async fn enforce(State(c): State<Arc<AuthConfig>>, mut req: Request, next: Next) -> Response {
    if req.uri().path() == "/healthz" && req.method() == Method::GET {
        return next.run(req).await;
    }
    let actor = match c.authorize(req.headers(), req.method(), req.uri().path()) {
        Ok(a) => a,
        Err(s) => return (s, "access denied").into_response(),
    };
    req.headers_mut().remove("authorization");
    req.headers_mut().insert(
        "x-swp-tenant",
        HeaderValue::from_str(&c.tenant).expect("validated tenant"),
    );
    req.headers_mut()
        .insert("x-swp-actor", HeaderValue::from_static(actor));
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert("cache-control", HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue, Method};
    #[test]
    fn tokens_are_bound_to_cell_and_role() {
        let c = AuthConfig::new("cell-a", &"r".repeat(40), &"w".repeat(40)).unwrap();
        let mut h = HeaderMap::new();
        assert!(c
            .authorize(&h, &Method::GET, "/api/v1/world/snapshot")
            .is_err());
        h.insert(
            "authorization",
            HeaderValue::from_str(&format!("Bearer {}", "r".repeat(40))).unwrap(),
        );
        assert_eq!(
            c.authorize(&h, &Method::GET, "/api/v1/world/snapshot")
                .unwrap(),
            "operator"
        );
        h.insert("x-swp-tenant", HeaderValue::from_static("cell-b"));
        assert!(c
            .authorize(&h, &Method::GET, "/api/v1/world/snapshot")
            .is_err());
        h.remove("x-swp-tenant");
        assert!(c
            .authorize(&h, &Method::POST, "/api/v1/ingest/geojson")
            .is_err());
        h.insert(
            "authorization",
            HeaderValue::from_str(&format!("Bearer {}", "w".repeat(40))).unwrap(),
        );
        assert_eq!(
            c.authorize(&h, &Method::POST, "/api/v1/ingest/geojson")
                .unwrap(),
            "ingestor"
        );
        assert!(c
            .authorize(&h, &Method::GET, "/api/v1/world/snapshot")
            .is_err());
        assert!(c
            .authorize(&h, &Method::POST, "/api/v1/models/infer")
            .is_err());
        h.insert(
            "authorization",
            HeaderValue::from_str(&format!("Bearer {}", "r".repeat(40))).unwrap(),
        );
        assert_eq!(
            c.authorize(&h, &Method::POST, "/api/v1/models/infer")
                .unwrap(),
            "operator"
        );
        assert!(c
            .authorize(&h, &Method::POST, "/api/v1/models/train")
            .is_err());
        assert_eq!(
            c.authorize(&h, &Method::GET, "/api/v1/research/catalog")
                .unwrap(),
            "operator"
        );
        assert!(c
            .authorize(&h, &Method::POST, "/api/v1/research/catalog")
            .is_err());
    }
}
