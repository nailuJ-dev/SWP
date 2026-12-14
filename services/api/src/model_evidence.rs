//! Explicit operator association of replayed environmental evidence with a world revision.
//! No world-state mutation, physical truth claim or automatic model promotion.
use crate::{models, tenant, AppState};
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use std::{env, time::Duration};
use uuid::Uuid;

type ApiError = (StatusCode, &'static str);

#[derive(Clone)]
pub struct EvidenceStore {
    pool: PgPool,
    engine: String,
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl EvidenceStore {
    pub async fn from_env(
        scope: &str,
        postgres: bool,
        models: bool,
    ) -> Result<Option<Self>, &'static str> {
        match (env::var("SWP_MODEL_EVIDENCE_DB_URL"), env::var("SWP_MODEL_EVIDENCE_ENGINE_SHA256")) {
            (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => Ok(None),
            (Ok(url), Ok(engine)) if postgres && models && hex(&engine, 64) => {
                let pool = PgPoolOptions::new()
                    .max_connections(4)
                    .acquire_timeout(Duration::from_secs(5))
                    .connect(&url)
                    .await
                    .map_err(|_| "model evidence connection failed")?;
                let allowed: bool = sqlx::query_scalar("SELECT public.swp_model_evidence_identity($1)")
                    .bind(scope)
                    .fetch_one(&pool)
                    .await
                    .map_err(|_| "model evidence identity denied")?;
                if !allowed {
                    return Err("model evidence identity denied");
                }
                Ok(Some(Self { pool, engine }))
            }
            _ => Err("model evidence requires postgres, local models, explicit URL and independent engine pin"),
        }
    }
}

impl EvidenceStore {
    /// Capture only the exact revision and links known at the requested cutoff.
    /// No worker call is made; replay will use these sealed receipt bytes.
    pub async fn capture_context(
        &self,
        context: &swp_context_agent::ContextCapture,
    ) -> Result<Vec<swp_context_agent::ModelEvidence>, String> {
        let rows = tokio::time::timeout(
            Duration::from_secs(5),
            sqlx::query("SELECT tenant_id,entity_id,revision_id,capture_id,capture_sha,engine_sha,epistemic_status,valid_at,known_at,linked_at,sealed_receipt,receipt_sha FROM model_evidence_links WHERE tenant_id=$1 AND entity_id=$2 AND revision_id=$3 AND linked_at<=$4 ORDER BY capture_id LIMIT 21")
                .bind(&context.entity.tenant_id.0)
                .bind(context.entity.entity_id.0)
                .bind(context.entity.revision_id)
                .bind(context.known_at)
                .fetch_all(&self.pool),
        ).await.map_err(|_| "model evidence capture timed out".to_owned())?
            .map_err(|_| "model evidence capture unavailable".to_owned())?;
        if rows.len() > swp_context_agent::MAX_MODEL_EVIDENCE {
            return Err("model evidence context capacity exceeded".into());
        }
        rows.iter()
            .map(|row| {
                let item = (|| -> Result<swp_context_agent::ModelEvidence, sqlx::Error> {
                    let raw: Vec<u8> = row.try_get("sealed_receipt")?;
                    Ok(swp_context_agent::ModelEvidence {
                        tenant_id: swp_core_types::TenantId(row.try_get("tenant_id")?),
                        entity_id: swp_core_types::EntityId(row.try_get("entity_id")?),
                        revision_id: row.try_get("revision_id")?,
                        capture_id: row.try_get("capture_id")?,
                        capture_sha256: row.try_get("capture_sha")?,
                        engine_sha256: row.try_get("engine_sha")?,
                        receipt_sha256: row.try_get("receipt_sha")?,
                        epistemic_status: row.try_get("epistemic_status")?,
                        valid_at: row.try_get("valid_at")?,
                        context_known_at: row.try_get("known_at")?,
                        linked_at: row.try_get("linked_at")?,
                        sealed_receipt: String::from_utf8(raw)
                            .map_err(|e| sqlx::Error::Decode(Box::new(e)))?,
                    })
                })();
                item.map_err(|_| "invalid stored model evidence".to_owned())
            })
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkRequest {
    entity_id: Uuid,
    revision_id: Uuid,
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
    capture_sha256: String,
}

fn checked_receipt<'a>(
    response: &'a Value,
    id: &str,
    pin: &str,
    engine: &str,
) -> Result<(&'a Value, &'static str), ApiError> {
    let bad = (StatusCode::CONFLICT, "model receipt replay or pin mismatch");
    let r = &response["receipt"];
    if response["match"] != true
        || !hex(id, 32)
        || !hex(pin, 64)
        || !hex(engine, 64)
        || r["id"] != id
        || r["sha256"] != pin
        || r["engine_sha256"] != engine
        || r["reproducibility"] != "same_binary_offline_reexecution"
        || !r["output"]["metrics"].is_object()
    {
        return Err(bad);
    }
    let kind = match r["output"]["model"].as_str() {
        Some("environment.scalar-forecast.v1")
            if r["output"]["confidence"] == "empirical_interval_uncalibrated" =>
        {
            "predicted"
        }
        Some("environment.forecast-evaluation.v1")
            if r["output"]["confidence"] == "uncalibrated" =>
        {
            "evaluation"
        }
        Some(
            "environment.series-mad.v1"
            | "environment.ndvi-summary.v1"
            | "environment.sar-power-summary.v1"
            | "environment.scalar-fusion.v1",
        ) if r["output"]["confidence"] == "uncalibrated" => "estimated",
        _ => return Err(bad),
    };
    Ok((r, kind))
}

fn store(s: &AppState) -> Result<&EvidenceStore, ApiError> {
    s.model_evidence
        .as_ref()
        .ok_or((StatusCode::NOT_FOUND, "model evidence disabled"))
}

fn db_error(error: sqlx::Error) -> ApiError {
    match error.as_database_error().map(|db| db.message()) {
        Some("model evidence conflict") => (StatusCode::CONFLICT, "model evidence conflict"),
        Some("model evidence revision unavailable") => {
            (StatusCode::NOT_FOUND, "model evidence revision unavailable")
        }
        Some("model evidence future context") => {
            (StatusCode::BAD_REQUEST, "model evidence future context")
        }
        Some("model evidence quota exhausted") => (
            StatusCode::INSUFFICIENT_STORAGE,
            "model evidence quota exhausted",
        ),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            "model evidence store unavailable",
        ),
    }
}

pub async fn link(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<LinkRequest>,
) -> Result<Json<Value>, ApiError> {
    let tenant = tenant(&h).map_err(|_| (StatusCode::FORBIDDEN, "access denied"))?;
    let db = store(&s)?;
    if !hex(&id, 32)
        || !hex(&req.capture_sha256, 64)
        || req.valid_at > Utc::now()
        || req.known_at > Utc::now()
    {
        return Err((StatusCode::BAD_REQUEST, "invalid model evidence request"));
    }
    let Json(response) = models::gateway(&s)?
        .call(
            &h,
            &format!("/replay/{id}"),
            Some(Bytes::from_static(b"{}")),
        )
        .await?;
    let (receipt, epistemic) = checked_receipt(&response, &id, &req.capture_sha256, &db.engine)?;
    let raw = serde_json::to_vec(receipt)
        .map_err(|_| (StatusCode::BAD_GATEWAY, "invalid model receipt"))?;
    if raw.len() > 128 * 1024 {
        return Err((StatusCode::BAD_GATEWAY, "model receipt too large"));
    }
    let inserted: bool = tokio::time::timeout(
        Duration::from_secs(5),
        sqlx::query_scalar("SELECT public.swp_link_model_evidence($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
            .bind(&tenant.0)
            .bind(req.entity_id)
            .bind(req.revision_id)
            .bind(req.valid_at)
            .bind(req.known_at)
            .bind(&id)
            .bind(&req.capture_sha256)
            .bind(&db.engine)
            .bind(epistemic)
            .bind(&raw)
            .fetch_one(&db.pool),
    )
    .await
    .map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "model evidence write timed out",
        )
    })?
    .map_err(db_error)?;
    Ok(Json(json!({
        "linked": true, "inserted": inserted, "entity_id":req.entity_id,
        "revision_id":req.revision_id, "capture_id":id, "capture_sha256":req.capture_sha256,
        "receipt_sha256":format!("{:x}", Sha256::digest(&raw)),
        "epistemic_status":epistemic, "association":"operator_declared",
        "source_claims_verified":false, "production_activation_authorized":false
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceQuery {
    known_at: DateTime<Utc>,
    after: Option<String>,
}

pub async fn list(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(entity): Path<Uuid>,
    Query(query): Query<EvidenceQuery>,
) -> Result<Json<Value>, ApiError> {
    let tenant = tenant(&h).map_err(|_| (StatusCode::FORBIDDEN, "access denied"))?;
    let db = store(&s)?;
    if query.known_at > Utc::now() || query.after.as_ref().is_some_and(|s| !hex(s, 32)) {
        return Err((StatusCode::BAD_REQUEST, "invalid evidence query"));
    }
    let rows = tokio::time::timeout(
        Duration::from_secs(5),
        sqlx::query("SELECT revision_id,capture_id,capture_sha,engine_sha,epistemic_status,valid_at,known_at,linked_at,sealed_receipt,receipt_sha FROM model_evidence_links WHERE tenant_id=$1 AND entity_id=$2 AND linked_at<=$3 AND capture_id>$4 ORDER BY capture_id LIMIT 21")
            .bind(&tenant.0)
            .bind(entity)
            .bind(query.known_at)
            .bind(query.after.as_deref().unwrap_or(""))
            .fetch_all(&db.pool),
    )
    .await
    .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "model evidence read timed out"))?
    .map_err(db_error)?;
    let more = rows.len() > 20;
    let mut links = Vec::new();
    let mut next = None;
    for row in rows.iter().take(20) {
        let raw: Vec<u8> = row.try_get("sealed_receipt").map_err(db_error)?;
        let digest: String = row.try_get("receipt_sha").map_err(db_error)?;
        let id: String = row.try_get("capture_id").map_err(db_error)?;
        let capture_sha: String = row.try_get("capture_sha").map_err(db_error)?;
        let engine: String = row.try_get("engine_sha").map_err(db_error)?;
        let epistemic: String = row.try_get("epistemic_status").map_err(db_error)?;
        let receipt: Value = serde_json::from_slice(&raw).map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "invalid stored model receipt",
            )
        })?;
        if format!("{:x}", Sha256::digest(&raw)) != digest
            || receipt["id"] != id
            || receipt["sha256"] != capture_sha
            || receipt["engine_sha256"] != engine
        {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "model evidence integrity mismatch",
            ));
        }
        next = Some(id.clone());
        links.push(json!({
            "revision_id":row.try_get::<Uuid,_>("revision_id").map_err(db_error)?,
            "capture_id":id,"capture_sha256":capture_sha,"engine_sha256":engine,
            "receipt_sha256":digest,"epistemic_status":epistemic,
            "valid_at":row.try_get::<DateTime<Utc>,_>("valid_at").map_err(db_error)?,
            "context_known_at":row.try_get::<DateTime<Utc>,_>("known_at").map_err(db_error)?,
            "linked_at":row.try_get::<DateTime<Utc>,_>("linked_at").map_err(db_error)?,
            "association":"operator_declared","source_claims_verified":false,"receipt":receipt
        }));
    }
    Ok(Json(
        json!({"entity_id":entity,"known_at":query.known_at,"links":links,
        "next_after":if more { next } else { None },"production_activation_authorized":false}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_pin_and_epistemic_type_are_required() {
        let id = "a".repeat(32);
        let pin = "b".repeat(64);
        let engine = "c".repeat(64);
        let mut r = json!({"match":true,"receipt":{"id":id,"sha256":pin,"engine_sha256":engine,
            "reproducibility":"same_binary_offline_reexecution","output":{"model":"environment.scalar-forecast.v1",
            "confidence":"empirical_interval_uncalibrated","metrics":{"point":10}}}});
        assert_eq!(
            checked_receipt(&r, &id, &pin, &engine).unwrap().1,
            "predicted"
        );
        assert!(checked_receipt(&r, &id, &pin, &"d".repeat(64)).is_err());
        r["match"] = json!(false);
        assert!(checked_receipt(&r, &id, &pin, &engine).is_err());
        r["match"] = json!(true);
        r["receipt"]["output"]["model"] = json!("unknown");
        assert!(checked_receipt(&r, &id, &pin, &engine).is_err());
    }
}
