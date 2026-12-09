use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId, TenantId};
use swp_ingestion::{IngestionError, SourceRecord, SourceRegistry};
use swp_knowledge::{
    Chunk, Document, EvidenceLink, KnowledgeEdge, KnowledgeError, KnowledgeRepository,
};
use swp_world_state::{
    Point, WorldEntityRevision, WorldError, WorldEvent, WorldRelation, WorldRepository,
};
use uuid::Uuid;

#[derive(Clone)]
pub struct PostgresWorldRepository {
    pool: PgPool,
}
impl PostgresWorldRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn status_to_str(s: EpistemicStatus) -> &'static str {
    match s {
        EpistemicStatus::Observed => "observed",
        EpistemicStatus::Estimated => "estimated",
        EpistemicStatus::Predicted => "predicted",
    }
}
fn status_from_str(s: &str) -> EpistemicStatus {
    match s {
        "estimated" => EpistemicStatus::Estimated,
        "predicted" => EpistemicStatus::Predicted,
        _ => EpistemicStatus::Observed,
    }
}

fn row_to_revision(row: &sqlx::postgres::PgRow) -> WorldEntityRevision {
    WorldEntityRevision {
        revision_id: row.get("revision_id"),
        tenant_id: TenantId(row.get("tenant_id")),
        entity_id: EntityId(row.get("entity_id")),
        entity_type: row.get("entity_type"),
        point: Point {
            lon: row.get("lon"),
            lat: row.get("lat"),
        },
        attributes: row.get("attributes"),
        epistemic_status: status_from_str(row.get::<String, _>("epistemic_status").as_str()),
        confidence: row.get::<f32, _>("confidence"),
        source_id: SourceId(row.get("source_id")),
        temporal: BitemporalWindow {
            valid_from: row.get("valid_from"),
            valid_to: row.get("valid_to"),
            system_from: row.get("system_from"),
            system_to: row.get("system_to"),
        },
    }
}

#[async_trait]
impl WorldRepository for PostgresWorldRepository {
    async fn upsert_entity_revisions(
        &self,
        mut revisions: Vec<WorldEntityRevision>,
    ) -> Result<(), WorldError> {
        // Stable lock ordering avoids deadlocks across concurrent batches.
        revisions.sort_by_key(|r| (r.tenant_id.0.clone(), r.entity_id.0, r.temporal.system_from));
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| WorldError::Repository(e.to_string()))?;
        for r in revisions {
            r.validate()?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("{}:{}", r.tenant_id.0, r.entity_id.0))
                .execute(&mut *tx)
                .await
                .map_err(|e| WorldError::Repository(e.to_string()))?;
            let row=sqlx::query("SELECT revision_id,tenant_id,entity_id,entity_type,ST_X(geom) lon,ST_Y(geom) lat,attributes,epistemic_status,confidence,source_id,valid_from,valid_to,system_from,system_to FROM world_entity_revisions WHERE tenant_id=$1 AND entity_id=$2 AND system_to IS NULL ORDER BY valid_from DESC LIMIT 1 FOR UPDATE").bind(&r.tenant_id.0).bind(r.entity_id.0).fetch_optional(&mut *tx).await.map_err(|e|WorldError::Repository(e.to_string()))?;
            let current = row.as_ref().map(row_to_revision);
            let at = r.temporal.system_from;
            let (close, prefix, new) = swp_world_state::transition(current.as_ref(), r)?;
            if let Some(id) = close {
                sqlx::query("UPDATE world_entity_revisions SET system_to=$1 WHERE revision_id=$2 AND system_to IS NULL").bind(at).bind(id).execute(&mut *tx).await.map_err(|e|WorldError::Repository(e.to_string()))?;
            }
            for r in prefix.into_iter().chain(new) {
                sqlx::query("INSERT INTO world_entity_revisions(revision_id,tenant_id,entity_id,entity_type,geom,attributes,epistemic_status,confidence,source_id,valid_from,valid_to,system_from,system_to) VALUES($1,$2,$3,$4,ST_SetSRID(ST_MakePoint($5,$6),4326),$7,$8,$9,$10,$11,$12,$13,$14)").bind(r.revision_id).bind(&r.tenant_id.0).bind(r.entity_id.0).bind(&r.entity_type).bind(r.point.lon).bind(r.point.lat).bind(&r.attributes).bind(status_to_str(r.epistemic_status)).bind(r.confidence).bind(&r.source_id.0).bind(r.temporal.valid_from).bind(r.temporal.valid_to).bind(r.temporal.system_from).bind(r.temporal.system_to).execute(&mut *tx).await.map_err(|e|WorldError::Repository(e.to_string()))?;
            }
        }
        tx.commit()
            .await
            .map_err(|e| WorldError::Repository(e.to_string()))?;
        Ok(())
    }
    async fn entity_at(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Option<WorldEntityRevision>, WorldError> {
        let row=sqlx::query("SELECT revision_id,tenant_id,entity_id,entity_type,ST_X(geom) lon,ST_Y(geom) lat,attributes,epistemic_status,confidence,source_id,valid_from,valid_to,system_from,system_to FROM world_entity_revisions WHERE tenant_id=$1 AND entity_id=$2 AND valid_from <= $3 AND (valid_to IS NULL OR $3 < valid_to) AND system_from <= $4 AND (system_to IS NULL OR $4 < system_to) ORDER BY system_from DESC LIMIT 1").bind(&tenant.0).bind(entity.0).bind(valid_at).bind(known_at).fetch_optional(&self.pool).await.map_err(|e|WorldError::Repository(e.to_string()))?;
        Ok(row.as_ref().map(row_to_revision))
    }
    async fn snapshot_at(
        &self,
        tenant: &TenantId,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        let rows=sqlx::query("SELECT DISTINCT ON (entity_id) revision_id,tenant_id,entity_id,entity_type,ST_X(geom) lon,ST_Y(geom) lat,attributes,epistemic_status,confidence,source_id,valid_from,valid_to,system_from,system_to FROM world_entity_revisions WHERE tenant_id=$1 AND valid_from <= $2 AND (valid_to IS NULL OR $2 < valid_to) AND system_from <= $3 AND (system_to IS NULL OR $3 < system_to) ORDER BY entity_id,system_from DESC LIMIT 10001").bind(&tenant.0).bind(valid_at).bind(known_at).fetch_all(&self.pool).await.map_err(|e|WorldError::Repository(e.to_string()))?;
        if rows.len() > 10000 {
            return Err(WorldError::Repository(
                "snapshot size limit; use a smaller cell".into(),
            ));
        }
        Ok(rows.iter().map(row_to_revision).collect())
    }
    async fn entity_history(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
        valid_from: DateTime<Utc>,
        valid_to: DateTime<Utc>,
        known_at: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        let rows=sqlx::query("SELECT revision_id,tenant_id,entity_id,entity_type,ST_X(geom) lon,ST_Y(geom) lat,attributes,epistemic_status,confidence,source_id,valid_from,valid_to,system_from,system_to FROM world_entity_revisions WHERE tenant_id=$1 AND entity_id=$2 AND valid_from < $4 AND (valid_to IS NULL OR $3 < valid_to) AND system_from <= $5 AND (system_to IS NULL OR $5 < system_to) ORDER BY valid_from,system_from LIMIT 1001")
            .bind(&tenant.0).bind(entity.0).bind(valid_from).bind(valid_to).bind(known_at).fetch_all(&self.pool).await.map_err(|e|WorldError::Repository(e.to_string()))?;
        if rows.len() > 1000 {
            return Err(WorldError::Repository("history size limit".into()));
        }
        Ok(rows.iter().map(row_to_revision).collect())
    }
    async fn append_event(&self, e: WorldEvent) -> Result<(), WorldError> {
        sqlx::query("INSERT INTO world_events(event_id,tenant_id,event_type,entity_id,occurred_at,observed_at,source_id,payload) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(e.event_id).bind(&e.tenant_id.0).bind(&e.event_type).bind(e.entity_id.map(|x|x.0)).bind(e.occurred_at).bind(e.observed_at).bind(&e.source_id.0).bind(e.payload).execute(&self.pool).await.map_err(|x|WorldError::Repository(x.to_string()))?;
        Ok(())
    }
    async fn append_relation(&self, r: WorldRelation) -> Result<(), WorldError> {
        sqlx::query("INSERT INTO world_relations(relation_id,tenant_id,subject_id,predicate,object_id,confidence,source_id,valid_from,valid_to,system_from,system_to) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)").bind(r.relation_id).bind(&r.tenant_id.0).bind(r.subject_id.0).bind(&r.predicate).bind(r.object_id.0).bind(r.confidence).bind(&r.source_id.0).bind(r.temporal.valid_from).bind(r.temporal.valid_to).bind(r.temporal.system_from).bind(r.temporal.system_to).execute(&self.pool).await.map_err(|x|WorldError::Repository(x.to_string()))?;
        Ok(())
    }
}

#[async_trait]
impl SourceRegistry for PostgresWorldRepository {
    async fn put_source(&self, s: SourceRecord) -> Result<(), IngestionError> {
        sqlx::query("INSERT INTO sources(tenant_id,source_id,name,kind,classification) VALUES($1,$2,$3,$4,$5) ON CONFLICT(tenant_id,source_id) DO NOTHING")
            .bind(&s.tenant_id.0).bind(&s.id.0).bind(&s.name).bind(&s.kind).bind(&s.classification).execute(&self.pool).await.map_err(|e|IngestionError::Registry(e.to_string()))?;
        if self.get_source(&s.tenant_id, &s.id).await?.as_ref() != Some(&s) {
            return Err(IngestionError::Registry("source metadata conflict".into()));
        }
        Ok(())
    }
    async fn get_source(
        &self,
        tenant: &TenantId,
        source: &SourceId,
    ) -> Result<Option<SourceRecord>, IngestionError> {
        let row=sqlx::query("SELECT source_id,name,kind,classification FROM sources WHERE tenant_id=$1 AND source_id=$2").bind(&tenant.0).bind(&source.0).fetch_optional(&self.pool).await.map_err(|e|IngestionError::Registry(e.to_string()))?;
        Ok(row.map(|r| SourceRecord {
            id: SourceId(r.get("source_id")),
            tenant_id: tenant.clone(),
            name: r.get("name"),
            kind: r.get("kind"),
            classification: r.get("classification"),
        }))
    }
}

#[derive(Clone)]
pub struct PostgresKnowledgeRepository {
    pool: PgPool,
}
impl PostgresKnowledgeRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl KnowledgeRepository for PostgresKnowledgeRepository {
    async fn put_document(
        &self,
        d: Document,
        chunks: Vec<Chunk>,
        edges: Vec<KnowledgeEdge>,
    ) -> Result<(), KnowledgeError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        sqlx::query("INSERT INTO knowledge_documents(document_id,tenant_id,source_id,title,media_type,classification,sha256,metadata,ingested_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(document_id) DO NOTHING")
            .bind(d.document_id).bind(&d.tenant_id.0).bind(&d.source_id.0).bind(&d.title).bind(&d.media_type).bind(&d.classification).bind(&d.sha256).bind(&d.metadata).bind(d.ingested_at)
            .execute(&mut *tx).await.map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        for c in chunks {
            sqlx::query("INSERT INTO knowledge_chunks(chunk_id,tenant_id,document_id,ordinal,text,token_estimate,embedding) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(chunk_id) DO NOTHING")
                .bind(c.chunk_id).bind(&c.tenant_id.0).bind(c.document_id).bind(c.ordinal as i32).bind(&c.text).bind(c.token_estimate as i32).bind(c.embedding)
                .execute(&mut *tx).await.map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        }
        for e in edges {
            sqlx::query("INSERT INTO knowledge_edges(edge_id,tenant_id,subject,predicate,object,document_id,chunk_id,confidence) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(edge_id) DO NOTHING")
                .bind(e.edge_id).bind(&e.tenant_id.0).bind(&e.subject).bind(&e.predicate).bind(&e.object).bind(e.document_id).bind(e.chunk_id).bind(e.confidence)
                .execute(&mut *tx).await.map_err(|x| KnowledgeError::Repository(x.to_string()))?;
        }
        tx.commit()
            .await
            .map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        Ok(())
    }

    async fn document(
        &self,
        tenant: &TenantId,
        id: Uuid,
    ) -> Result<Option<Document>, KnowledgeError> {
        let row = sqlx::query("SELECT document_id,source_id,title,media_type,classification,sha256,metadata,ingested_at FROM knowledge_documents WHERE tenant_id=$1 AND document_id=$2")
            .bind(&tenant.0).bind(id).fetch_optional(&self.pool).await.map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        Ok(row.map(|r| Document {
            document_id: r.get("document_id"),
            tenant_id: tenant.clone(),
            source_id: SourceId(r.get("source_id")),
            title: r.get("title"),
            media_type: r.get("media_type"),
            classification: r.get("classification"),
            sha256: r.get("sha256"),
            ingested_at: r.get("ingested_at"),
            metadata: r.get("metadata"),
        }))
    }

    async fn chunks(
        &self,
        tenant: &TenantId,
        document: Uuid,
    ) -> Result<Vec<Chunk>, KnowledgeError> {
        let rows=sqlx::query("SELECT chunk_id,document_id,ordinal,text,token_estimate,embedding FROM knowledge_chunks WHERE tenant_id=$1 AND document_id=$2 ORDER BY ordinal")
            .bind(&tenant.0).bind(document).fetch_all(&self.pool).await.map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        if rows.len() > 10000 {
            return Err(KnowledgeError::Repository("retrieval size limit".into()));
        }
        Ok(rows
            .into_iter()
            .map(|r| Chunk {
                chunk_id: r.get("chunk_id"),
                tenant_id: tenant.clone(),
                document_id: r.get("document_id"),
                ordinal: r.get::<i32, _>("ordinal") as u32,
                text: r.get("text"),
                token_estimate: r.get::<i32, _>("token_estimate") as u32,
                embedding: r.get("embedding"),
            })
            .collect())
    }

    async fn all_chunks(&self, tenant: &TenantId) -> Result<Vec<Chunk>, KnowledgeError> {
        let rows=sqlx::query("SELECT chunk_id,document_id,ordinal,text,token_estimate,embedding FROM knowledge_chunks WHERE tenant_id=$1 ORDER BY document_id,ordinal LIMIT 10001")
            .bind(&tenant.0).fetch_all(&self.pool).await.map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        if rows.len() > 10000 {
            return Err(KnowledgeError::Repository("retrieval size limit".into()));
        }
        Ok(rows
            .into_iter()
            .map(|r| Chunk {
                chunk_id: r.get("chunk_id"),
                tenant_id: tenant.clone(),
                document_id: r.get("document_id"),
                ordinal: r.get::<i32, _>("ordinal") as u32,
                text: r.get("text"),
                token_estimate: r.get::<i32, _>("token_estimate") as u32,
                embedding: r.get("embedding"),
            })
            .collect())
    }

    async fn edges_for_terms(
        &self,
        tenant: &TenantId,
        terms: &[String],
    ) -> Result<Vec<KnowledgeEdge>, KnowledgeError> {
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let patterns: Vec<String> = terms
            .iter()
            .map(|t| format!("%{}%", t.to_lowercase()))
            .collect();
        let rows=sqlx::query("SELECT edge_id,subject,predicate,object,document_id,chunk_id,confidence FROM knowledge_edges WHERE tenant_id=$1 AND (lower(subject) LIKE ANY($2) OR lower(object) LIKE ANY($2)) ORDER BY edge_id LIMIT 500")
            .bind(&tenant.0).bind(&patterns).fetch_all(&self.pool).await.map_err(|e| KnowledgeError::Repository(e.to_string()))?;
        Ok(rows
            .into_iter()
            .map(|r| KnowledgeEdge {
                edge_id: r.get("edge_id"),
                tenant_id: tenant.clone(),
                subject: r.get("subject"),
                predicate: r.get("predicate"),
                object: r.get("object"),
                document_id: r.get("document_id"),
                chunk_id: r.get("chunk_id"),
                confidence: r.get("confidence"),
            })
            .collect())
    }

    async fn link_evidence(&self, e: EvidenceLink) -> Result<(), KnowledgeError> {
        sqlx::query("INSERT INTO evidence_links(evidence_id,tenant_id,entity_id,document_id,chunk_id,relation,confidence,linked_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING")
            .bind(e.evidence_id).bind(&e.tenant_id.0).bind(e.entity_id.0).bind(e.document_id).bind(e.chunk_id).bind(&e.relation).bind(e.confidence).bind(e.linked_at)
            .execute(&self.pool).await.map_err(|x| KnowledgeError::Repository(x.to_string()))?;
        Ok(())
    }

    async fn evidence_for_entity(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
    ) -> Result<Vec<EvidenceLink>, KnowledgeError> {
        let rows=sqlx::query("SELECT evidence_id,document_id,chunk_id,relation,confidence,linked_at FROM evidence_links WHERE tenant_id=$1 AND entity_id=$2")
            .bind(&tenant.0).bind(entity.0).fetch_all(&self.pool).await.map_err(|e|KnowledgeError::Repository(e.to_string()))?;
        Ok(rows
            .into_iter()
            .map(|r| EvidenceLink {
                evidence_id: r.get("evidence_id"),
                tenant_id: tenant.clone(),
                entity_id: entity.clone(),
                document_id: r.get("document_id"),
                chunk_id: r.get("chunk_id"),
                relation: r.get("relation"),
                confidence: r.get("confidence"),
                linked_at: r.get("linked_at"),
            })
            .collect())
    }
}

#[derive(Clone)]
pub struct PostgresDecisionRepository {
    pool: PgPool,
}
impl PostgresDecisionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl swp_assurance::DecisionRepository for PostgresDecisionRepository {
    async fn put(
        &self,
        envelope: swp_assurance::DecisionEnvelope,
    ) -> Result<(), swp_assurance::AssuranceError> {
        if !envelope.verify_digest()? {
            return Err(swp_assurance::AssuranceError::InvalidDigest);
        }
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| swp_assurance::AssuranceError::Repository(e.to_string()))?;
        let sealed_bytes = serde_json::to_vec(&envelope)
            .map_err(|e| swp_assurance::AssuranceError::Serialization(e.to_string()))?;
        let reproducibility = match envelope.reproducibility {
            swp_assurance::ReproducibilityLevel::R0 => "r0",
            swp_assurance::ReproducibilityLevel::R1 => "r1",
            swp_assurance::ReproducibilityLevel::R2 => "r2",
            swp_assurance::ReproducibilityLevel::R3 => "r3",
            swp_assurance::ReproducibilityLevel::R4 => "r4",
        };
        let inserted = sqlx::query("INSERT INTO decision_envelopes(tenant_id,decision_id,created_at,reproducibility,envelope_digest,envelope,sealed_bytes) VALUES($1,$2,$3,$4,$5,convert_from($6,'UTF8')::jsonb,$6)")
            .bind(&envelope.tenant_id.0).bind(envelope.decision_id).bind(envelope.created_at).bind(reproducibility).bind(&envelope.envelope_digest).bind(sealed_bytes)
            .execute(&mut *tx).await;
        if let Err(error) = inserted {
            let duplicate = error
                .as_database_error()
                .and_then(|e| e.code())
                .map(|code| code == "23505")
                .unwrap_or(false);
            if duplicate {
                return Err(swp_assurance::AssuranceError::DuplicateDecision(
                    envelope.decision_id,
                ));
            }
            return Err(swp_assurance::AssuranceError::Repository(error.to_string()));
        }
        for evidence in &envelope.evidence {
            let support = match evidence.support {
                swp_assurance::EvidenceSupport::Supports => "supports",
                swp_assurance::EvidenceSupport::Contradicts => "contradicts",
                swp_assurance::EvidenceSupport::Context => "context",
            };
            sqlx::query("INSERT INTO decision_evidence_links(tenant_id,decision_id,evidence_id,evidence_kind,evidence_ref,support,confidence) VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(&envelope.tenant_id.0).bind(envelope.decision_id).bind(&evidence.evidence_id).bind(&evidence.kind).bind(&evidence.reference).bind(support).bind(evidence.confidence)
                .execute(&mut *tx).await.map_err(|e| swp_assurance::AssuranceError::Repository(e.to_string()))?;
        }
        tx.commit()
            .await
            .map_err(|e| swp_assurance::AssuranceError::Repository(e.to_string()))?;
        Ok(())
    }

    async fn get(
        &self,
        tenant: &TenantId,
        decision_id: Uuid,
    ) -> Result<Option<swp_assurance::DecisionEnvelope>, swp_assurance::AssuranceError> {
        let row = sqlx::query("SELECT envelope,envelope_digest,sealed_bytes FROM decision_envelopes WHERE tenant_id=$1 AND decision_id=$2")
            .bind(&tenant.0).bind(decision_id).fetch_optional(&self.pool).await.map_err(|e| swp_assurance::AssuranceError::Repository(e.to_string()))?;
        let Some(row) = row else {
            return Ok(None);
        };
        let bytes: Option<Vec<u8>> = row.get("sealed_bytes");
        let envelope: swp_assurance::DecisionEnvelope = match bytes {
            Some(bytes) => serde_json::from_slice(&bytes),
            None => serde_json::from_value(row.get::<serde_json::Value, _>("envelope")),
        }
        .map_err(|e| swp_assurance::AssuranceError::Serialization(e.to_string()))?;
        if !envelope.verify_digest()?
            || envelope.tenant_id != *tenant
            || envelope.decision_id != decision_id
            || envelope.envelope_digest != row.get::<String, _>("envelope_digest")
        {
            return Err(swp_assurance::AssuranceError::InvalidDigest);
        }
        Ok(Some(envelope))
    }
}

#[derive(Clone)]
pub struct PostgresContextSnapshotRepository {
    pool: PgPool,
}
impl PostgresContextSnapshotRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}
#[async_trait]
impl swp_context_agent::ContextSnapshotRepository for PostgresContextSnapshotRepository {
    async fn put(&self, row: swp_context_agent::ContextSnapshot) -> Result<(), String> {
        if !row.verify()? {
            return Err("invalid context snapshot digest".into());
        }
        let bytes = serde_json::to_vec(&row).map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO context_snapshots(tenant_id,snapshot_id,created_at,digest,snapshot,sealed_bytes) VALUES($1,$2,$3,$4,convert_from($5,'UTF8')::jsonb,$5)")
    .bind(&row.tenant().0).bind(row.snapshot_id).bind(row.created_at).bind(&row.digest).bind(bytes).execute(&self.pool).await.map_err(|e|e.to_string())?;
        Ok(())
    }
    async fn get(
        &self,
        tenant: &TenantId,
        id: Uuid,
    ) -> Result<Option<swp_context_agent::ContextSnapshot>, String> {
        let row=sqlx::query("SELECT sealed_bytes,digest FROM context_snapshots WHERE tenant_id=$1 AND snapshot_id=$2").bind(&tenant.0).bind(id).fetch_optional(&self.pool).await.map_err(|e|e.to_string())?;
        let Some(row) = row else {
            return Ok(None);
        };
        let bytes: Vec<u8> = row.get("sealed_bytes");
        let snapshot: swp_context_agent::ContextSnapshot =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if snapshot.tenant() != tenant
            || snapshot.snapshot_id != id
            || snapshot.digest != row.get::<String, _>("digest")
            || !snapshot.verify()?
        {
            return Err("context snapshot integrity failure".into());
        }
        Ok(Some(snapshot))
    }
}
