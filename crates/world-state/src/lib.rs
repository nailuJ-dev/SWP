use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId, TenantId};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub lon: f64,
    pub lat: f64,
}

impl Point {
    pub fn validate(&self) -> Result<(), WorldError> {
        if !(-180.0..=180.0).contains(&self.lon) || !(-90.0..=90.0).contains(&self.lat) {
            return Err(WorldError::InvalidGeometry);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldEntityRevision {
    pub revision_id: Uuid,
    pub tenant_id: TenantId,
    pub entity_id: EntityId,
    pub entity_type: String,
    pub point: Point,
    pub attributes: Value,
    pub epistemic_status: EpistemicStatus,
    pub confidence: f32,
    pub source_id: SourceId,
    pub temporal: BitemporalWindow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldEvent {
    pub event_id: Uuid,
    pub tenant_id: TenantId,
    pub event_type: String,
    pub entity_id: Option<EntityId>,
    pub occurred_at: DateTime<Utc>,
    pub observed_at: DateTime<Utc>,
    pub source_id: SourceId,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldRelation {
    pub relation_id: Uuid,
    pub tenant_id: TenantId,
    pub subject_id: EntityId,
    pub predicate: String,
    pub object_id: EntityId,
    pub confidence: f32,
    pub source_id: SourceId,
    pub temporal: BitemporalWindow,
}

#[derive(Debug, Error)]
pub enum WorldError {
    #[error("invalid geometry")]
    InvalidGeometry,
    #[error("confidence must be between zero and one")]
    InvalidConfidence,
    #[error("invalid or out-of-order temporal update")]
    InvalidTemporal,
    #[error("repository error: {0}")]
    Repository(String),
}

impl WorldEntityRevision {
    pub fn validate(&self) -> Result<(), WorldError> {
        self.point.validate()?;
        if !(0.0..=1.0).contains(&self.confidence) {
            return Err(WorldError::InvalidConfidence);
        }
        if self
            .temporal
            .valid_to
            .is_some_and(|t| t <= self.temporal.valid_from)
            || self
                .temporal
                .system_to
                .is_some_and(|t| t <= self.temporal.system_from)
        {
            return Err(WorldError::InvalidTemporal);
        }
        Ok(())
    }
}

/// Shared deterministic transition for the supported open-ended observation model.
/// Returns (revision to close, preserved valid-time prefix, new revision).
/// Older-than-latest observations are rejected rather than corrupting history.
pub type RevisionTransition = (
    Option<Uuid>,
    Option<WorldEntityRevision>,
    Option<WorldEntityRevision>,
);
pub fn transition(
    current: Option<&WorldEntityRevision>,
    next: WorldEntityRevision,
) -> Result<RevisionTransition, WorldError> {
    next.validate()?;
    if next.temporal.valid_to.is_some() || next.temporal.system_to.is_some() {
        return Err(WorldError::InvalidTemporal);
    }
    let Some(old) = current else {
        return Ok((None, None, Some(next)));
    };
    if old.source_id != next.source_id
        || old.tenant_id != next.tenant_id
        || old.entity_id != next.entity_id
        || old.temporal.valid_to.is_some()
        || old.temporal.system_to.is_some()
    {
        return Err(WorldError::InvalidTemporal);
    }
    if old.temporal.valid_from == next.temporal.valid_from
        && old.point == next.point
        && old.attributes == next.attributes
        && old.entity_type == next.entity_type
        && old.confidence == next.confidence
        && old.epistemic_status == next.epistemic_status
    {
        return Ok((None, None, None));
    }
    if next.temporal.valid_from < old.temporal.valid_from
        || next.temporal.system_from <= old.temporal.system_from
    {
        return Err(WorldError::InvalidTemporal);
    }
    let prefix = if next.temporal.valid_from > old.temporal.valid_from {
        let mut p = old.clone();
        p.revision_id = Uuid::new_v4();
        p.temporal.valid_to = Some(next.temporal.valid_from);
        p.temporal.system_from = next.temporal.system_from;
        Some(p)
    } else {
        None
    };
    Ok((Some(old.revision_id), prefix, Some(next)))
}

#[async_trait]
pub trait WorldRepository: Send + Sync {
    async fn upsert_entity_revision(
        &self,
        revision: WorldEntityRevision,
    ) -> Result<(), WorldError> {
        self.upsert_entity_revisions(vec![revision]).await
    }
    async fn upsert_entity_revisions(
        &self,
        revisions: Vec<WorldEntityRevision>,
    ) -> Result<(), WorldError>;
    async fn entity_at(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Option<WorldEntityRevision>, WorldError>;
    async fn snapshot_at(
        &self,
        tenant: &TenantId,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError>;
    async fn entity_history(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
        valid_from: DateTime<Utc>,
        valid_to: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError>;
    async fn append_event(&self, event: WorldEvent) -> Result<(), WorldError>;
    async fn append_relation(&self, relation: WorldRelation) -> Result<(), WorldError>;
}

#[derive(Default, Clone)]
pub struct MemoryWorldRepository {
    revisions: Arc<RwLock<Vec<WorldEntityRevision>>>,
    events: Arc<RwLock<Vec<WorldEvent>>>,
    relations: Arc<RwLock<Vec<WorldRelation>>>,
}

#[async_trait]
impl WorldRepository for MemoryWorldRepository {
    async fn upsert_entity_revisions(
        &self,
        revisions: Vec<WorldEntityRevision>,
    ) -> Result<(), WorldError> {
        let mut rows = self.revisions.write().await;
        let mut staged = rows.clone();
        for revision in revisions {
            let current = staged
                .iter()
                .filter(|r| {
                    r.tenant_id == revision.tenant_id
                        && r.entity_id == revision.entity_id
                        && r.temporal.system_to.is_none()
                })
                .max_by_key(|r| r.temporal.valid_from);
            let at = revision.temporal.system_from;
            let (close, prefix, new) = transition(current, revision)?;
            if let Some(id) = close {
                staged
                    .iter_mut()
                    .find(|r| r.revision_id == id)
                    .ok_or(WorldError::InvalidTemporal)?
                    .temporal
                    .system_to = Some(at);
            }
            for row in prefix.into_iter().chain(new) {
                if staged.iter().any(|r| r.revision_id == row.revision_id) {
                    return Err(WorldError::InvalidTemporal);
                }
                staged.push(row);
            }
        }
        *rows = staged;
        Ok(())
    }

    async fn entity_at(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Option<WorldEntityRevision>, WorldError> {
        let rows = self.revisions.read().await;
        Ok(rows
            .iter()
            .filter(|r| {
                &r.tenant_id == tenant
                    && &r.entity_id == entity
                    && r.temporal.visible_at(valid_at, known_at)
            })
            .max_by_key(|r| r.temporal.system_from)
            .cloned())
    }

    async fn snapshot_at(
        &self,
        tenant: &TenantId,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        let rows = self.revisions.read().await;
        let mut latest: HashMap<Uuid, WorldEntityRevision> = HashMap::new();
        for r in rows
            .iter()
            .filter(|r| &r.tenant_id == tenant && r.temporal.visible_at(valid_at, known_at))
        {
            let k = r.entity_id.0;
            if latest
                .get(&k)
                .map(|x| x.temporal.system_from < r.temporal.system_from)
                .unwrap_or(true)
            {
                latest.insert(k, r.clone());
            }
        }
        let mut out: Vec<_> = latest.into_values().collect();
        if out.len() > 10000 {
            return Err(WorldError::Repository("snapshot size limit".into()));
        }
        out.sort_by_key(|r| r.entity_id.0);
        Ok(out)
    }

    async fn entity_history(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
        valid_from: DateTime<Utc>,
        valid_to: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        let rows = self.revisions.read().await;
        let mut out = rows
            .iter()
            .filter(|r| {
                &r.tenant_id == tenant
                    && &r.entity_id == entity
                    && r.temporal.valid_from < valid_to
                    && r.temporal.valid_to.map(|v| valid_from < v).unwrap_or(true)
                    && r.temporal.system_from <= known_at
                    && r.temporal.system_to.map(|v| known_at < v).unwrap_or(true)
            })
            .cloned()
            .collect::<Vec<_>>();
        if out.len() > 1000 {
            return Err(WorldError::Repository("history size limit".into()));
        }
        out.sort_by_key(|r| (r.temporal.valid_from, r.temporal.system_from));
        Ok(out)
    }

    async fn append_event(&self, event: WorldEvent) -> Result<(), WorldError> {
        self.events.write().await.push(event);
        Ok(())
    }
    async fn append_relation(&self, relation: WorldRelation) -> Result<(), WorldError> {
        self.relations.write().await.push(relation);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn revision(system_from: DateTime<Utc>, status: &str) -> WorldEntityRevision {
        WorldEntityRevision {
            revision_id: Uuid::new_v4(),
            tenant_id: TenantId("demo".into()),
            entity_id: EntityId(Uuid::from_u128(1)),
            entity_type: "asset".into(),
            point: Point {
                lon: -1.7,
                lat: 48.1,
            },
            attributes: json!({"status": status}),
            epistemic_status: EpistemicStatus::Observed,
            confidence: 1.0,
            source_id: SourceId("feed".into()),
            temporal: BitemporalWindow {
                valid_from: Utc.with_ymd_and_hms(2026, 9, 8, 10, 0, 0).unwrap(),
                valid_to: None,
                system_from,
                system_to: None,
            },
        }
    }

    #[tokio::test]
    async fn later_correction_does_not_leak_into_earlier_known_at() {
        let repo = MemoryWorldRepository::default();
        repo.upsert_entity_revision(revision(
            Utc.with_ymd_and_hms(2026, 9, 8, 10, 5, 0).unwrap(),
            "operational",
        ))
        .await
        .unwrap();
        repo.upsert_entity_revision(revision(
            Utc.with_ymd_and_hms(2026, 9, 8, 10, 20, 0).unwrap(),
            "degraded",
        ))
        .await
        .unwrap();
        let valid_at = Utc.with_ymd_and_hms(2026, 9, 8, 10, 15, 0).unwrap();
        let early = repo
            .snapshot_at(
                &TenantId("demo".into()),
                valid_at,
                Utc.with_ymd_and_hms(2026, 9, 8, 10, 10, 0).unwrap(),
            )
            .await
            .unwrap();
        let late = repo
            .snapshot_at(
                &TenantId("demo".into()),
                valid_at,
                Utc.with_ymd_and_hms(2026, 9, 8, 10, 25, 0).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(early[0].attributes["status"], "operational");
        assert_eq!(late[0].attributes["status"], "degraded");
    }
    #[tokio::test]
    async fn later_observation_preserves_earlier_valid_state_and_retries() {
        let repo = MemoryWorldRepository::default();
        let a = revision(
            Utc.with_ymd_and_hms(2026, 9, 8, 10, 5, 0).unwrap(),
            "operational",
        );
        let mut b = revision(
            Utc.with_ymd_and_hms(2026, 9, 8, 10, 20, 0).unwrap(),
            "degraded",
        );
        b.temporal.valid_from = Utc.with_ymd_and_hms(2026, 9, 8, 10, 18, 0).unwrap();
        repo.upsert_entity_revision(a).await.unwrap();
        repo.upsert_entity_revision(b.clone()).await.unwrap();
        repo.upsert_entity_revision(b.clone()).await.unwrap();
        let t = TenantId("demo".into());
        let known = b.temporal.system_from;
        assert_eq!(
            repo.snapshot_at(&t, known - chrono::Duration::minutes(5), known)
                .await
                .unwrap()[0]
                .attributes["status"],
            "operational"
        );
        assert_eq!(
            repo.snapshot_at(&t, known, known).await.unwrap()[0].attributes["status"],
            "degraded"
        );
        let mut late = b.clone();
        late.temporal.valid_from -= chrono::Duration::minutes(10);
        late.temporal.system_from += chrono::Duration::minutes(1);
        assert!(repo.upsert_entity_revision(late).await.is_err());
        assert_eq!(
            repo.entity_history(
                &t,
                &b.entity_id,
                known - chrono::Duration::hours(1),
                known + chrono::Duration::hours(1),
                known
            )
            .await
            .unwrap()
            .len(),
            2
        );
    }
}
