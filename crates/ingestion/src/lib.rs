use async_trait::async_trait;
use chrono::{DateTime, Utc};
use geojson::{Feature, GeoJson, Value as GeoValue};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId, TenantId};
use swp_world_state::{Point, WorldEntityRevision, WorldError, WorldRepository};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRecord {
    pub id: SourceId,
    pub tenant_id: TenantId,
    pub name: String,
    pub kind: String,
    pub classification: String,
}

#[async_trait]
pub trait SourceRegistry: Send + Sync {
    async fn put_source(&self, source: SourceRecord) -> Result<(), IngestionError>;
    async fn get_source(
        &self,
        tenant: &TenantId,
        source: &SourceId,
    ) -> Result<Option<SourceRecord>, IngestionError>;
}

#[derive(Default, Clone)]
pub struct MemorySourceRegistry {
    inner: Arc<RwLock<HashMap<(String, String), SourceRecord>>>,
}
#[async_trait]
impl SourceRegistry for MemorySourceRegistry {
    async fn put_source(&self, source: SourceRecord) -> Result<(), IngestionError> {
        let mut rows = self.inner.write().await;
        let key = (source.tenant_id.0.clone(), source.id.0.clone());
        if let Some(old) = rows.get(&key) {
            if old != &source {
                return Err(IngestionError::Registry("source metadata conflict".into()));
            }
            return Ok(());
        }
        rows.insert(key, source);
        Ok(())
    }
    async fn get_source(
        &self,
        tenant: &TenantId,
        source: &SourceId,
    ) -> Result<Option<SourceRecord>, IngestionError> {
        Ok(self
            .inner
            .read()
            .await
            .get(&(tenant.0.clone(), source.0.clone()))
            .cloned())
    }
}

#[derive(Debug, Error)]
pub enum IngestionError {
    #[error("invalid geojson: {0}")]
    InvalidGeoJson(String),
    #[error("source registry: {0}")]
    Registry(String),
    #[error("feature requires stable id")]
    MissingStableId,
    #[error("only Point geometry is supported in v0.2")]
    UnsupportedGeometry,
    #[error(transparent)]
    World(#[from] WorldError),
}

pub fn stable_entity_id(tenant: &TenantId, source: &SourceId, feature_id: &str) -> EntityId {
    let mut h = Sha256::new();
    h.update(tenant.0.as_bytes());
    h.update(b"\0");
    h.update(source.0.as_bytes());
    h.update(b"\0");
    h.update(feature_id.as_bytes());
    let digest = h.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    EntityId(Uuid::from_bytes(bytes))
}

fn feature_id(feature: &Feature) -> Option<String> {
    feature.id.as_ref().map(|id| match id {
        geojson::feature::Id::String(s) => s.clone(),
        geojson::feature::Id::Number(n) => n.to_string(),
    })
}

pub async fn ingest_geojson<R: WorldRepository + ?Sized>(
    repo: &R,
    tenant: TenantId,
    source: SourceId,
    observed_at: DateTime<Utc>,
    system_at: DateTime<Utc>,
    raw: &str,
) -> Result<Vec<EntityId>, IngestionError> {
    let geo: GeoJson = raw
        .parse()
        .map_err(|e: geojson::Error| IngestionError::InvalidGeoJson(e.to_string()))?;
    let collection = match geo {
        GeoJson::FeatureCollection(fc) => fc,
        _ => {
            return Err(IngestionError::InvalidGeoJson(
                "FeatureCollection required".into(),
            ))
        }
    };
    if collection.features.len() > 500 {
        return Err(IngestionError::InvalidGeoJson(
            "feature count exceeds 500".into(),
        ));
    }
    let mut seen = HashSet::new();
    let mut revisions = Vec::with_capacity(collection.features.len());
    let mut ids = Vec::with_capacity(collection.features.len());
    for feature in collection.features {
        let fid = feature_id(&feature).ok_or(IngestionError::MissingStableId)?;
        if fid.trim().is_empty()
            || fid.len() > 512
            || fid.contains('\0')
            || !seen.insert(fid.clone())
        {
            return Err(IngestionError::InvalidGeoJson(
                "invalid or duplicate feature ID".into(),
            ));
        }
        let geom = feature
            .geometry
            .ok_or(IngestionError::UnsupportedGeometry)?;
        let coords = match geom.value {
            GeoValue::Point(c) if c.len() >= 2 => c,
            _ => return Err(IngestionError::UnsupportedGeometry),
        };
        let entity_id = stable_entity_id(&tenant, &source, &fid);
        let props = Value::Object(feature.properties.unwrap_or_default());
        let entity_type = props
            .get("entity_type")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let revision = WorldEntityRevision {
            revision_id: Uuid::new_v4(),
            tenant_id: tenant.clone(),
            entity_id: entity_id.clone(),
            entity_type,
            point: Point {
                lon: coords[0],
                lat: coords[1],
            },
            attributes: props,
            epistemic_status: EpistemicStatus::Observed,
            confidence: 0.5,
            source_id: source.clone(),
            temporal: BitemporalWindow {
                valid_from: observed_at,
                valid_to: None,
                system_from: system_at,
                system_to: None,
            },
        };
        revision.validate()?;
        revisions.push(revision);
        ids.push(entity_id);
    }
    repo.upsert_entity_revisions(revisions).await?;
    Ok(ids)
}

pub fn source_provenance_json(source: &SourceRecord) -> Value {
    json!({"source_id":source.id.0,"kind":source.kind,"classification":source.classification})
}

#[cfg(test)]
mod audit_regressions {
    use super::*;
    use swp_world_state::MemoryWorldRepository;
    #[tokio::test]
    async fn invalid_second_feature_does_not_commit_first() {
        let repo = MemoryWorldRepository::default();
        let tenant = TenantId("test".into());
        let time = Utc::now();
        let raw = r#"{"type":"FeatureCollection","features":[{"type":"Feature","id":"valid","geometry":{"type":"Point","coordinates":[0,0]},"properties":{}},{"type":"Feature","id":"invalid","geometry":{"type":"Point","coordinates":[200,0]},"properties":{}}]}"#;
        assert!(
            ingest_geojson(&repo, tenant.clone(), SourceId("s".into()), time, time, raw)
                .await
                .is_err()
        );
        assert!(repo
            .snapshot_at(&tenant, time, time)
            .await
            .unwrap()
            .is_empty());
    }
}
