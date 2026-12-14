use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};
use swp_core_types::{EntityId, TenantId};
use swp_knowledge::{Chunk, Document, EvidenceLink, KnowledgeEdge, KnowledgeRepository};
use swp_retrieval::{rank, route_query, uuid_like::Key, RetrievalRoute};
use swp_world_state::{WorldEntityRevision, WorldError, WorldRepository};
use tokio::sync::RwLock;
use uuid::Uuid;

const MAX_CAPTURE_BYTES: usize = 4 * 1024 * 1024;
const MAX_LINKS: usize = 256;
const MAX_DOCUMENTS: usize = 64;
const MAX_CHUNKS: usize = 2048;
pub const MAX_MODEL_EVIDENCE: usize = 20;

/// Exact replay receipt with the independently persisted association metadata.
/// This is context-only evidence; it does not certify physical source claims.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelEvidence {
    pub tenant_id: TenantId,
    pub entity_id: EntityId,
    pub revision_id: Uuid,
    pub capture_id: String,
    pub capture_sha256: String,
    pub engine_sha256: String,
    pub receipt_sha256: String,
    pub epistemic_status: String,
    pub valid_at: DateTime<Utc>,
    pub context_known_at: DateTime<Utc>,
    pub linked_at: DateTime<Utc>,
    pub sealed_receipt: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEvidenceView {
    pub capture_id: String,
    pub capture_sha256: String,
    pub engine_sha256: String,
    pub receipt_sha256: String,
    pub epistemic_status: String,
    pub linked_at: DateTime<Utc>,
    pub output: serde_json::Value,
    pub support: String,
    pub source_claims_verified: bool,
    pub production_activation_authorized: bool,
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ModelEvidence {
    fn view(&self, capture: &ContextCapture) -> Result<ModelEvidenceView, String> {
        let invalid = || "model evidence scope, integrity or type mismatch".to_owned();
        if self.tenant_id != capture.entity.tenant_id
            || self.entity_id != capture.entity.entity_id
            || self.revision_id != capture.entity.revision_id
            || self.linked_at > capture.known_at
            || self.context_known_at > self.linked_at
            || self.valid_at > self.linked_at
            || !hex(&self.capture_id, 32)
            || !hex(&self.capture_sha256, 64)
            || !hex(&self.engine_sha256, 64)
            || self.sealed_receipt.len() > 128 * 1024
            || format!("{:x}", Sha256::digest(self.sealed_receipt.as_bytes()))
                != self.receipt_sha256
        {
            return Err(invalid());
        }
        let receipt: serde_json::Value =
            serde_json::from_str(&self.sealed_receipt).map_err(|_| invalid())?;
        let output = &receipt["output"];
        let kind = match output["model"].as_str() {
            Some("environment.scalar-forecast.v1")
                if output["confidence"] == "empirical_interval_uncalibrated" =>
            {
                "predicted"
            }
            Some("environment.forecast-evaluation.v1")
                if output["confidence"] == "uncalibrated" =>
            {
                "evaluation"
            }
            Some(
                "environment.series-mad.v1"
                | "environment.ndvi-summary.v1"
                | "environment.sar-power-summary.v1"
                | "environment.scalar-fusion.v1",
            ) if output["confidence"] == "uncalibrated" => "estimated",
            _ => return Err(invalid()),
        };
        if receipt["id"] != self.capture_id
            || receipt["sha256"] != self.capture_sha256
            || receipt["engine_sha256"] != self.engine_sha256
            || receipt["reproducibility"] != "same_binary_offline_reexecution"
            || !output["metrics"].is_object()
            || self.epistemic_status != kind
        {
            return Err(invalid());
        }
        Ok(ModelEvidenceView {
            capture_id: self.capture_id.clone(),
            capture_sha256: self.capture_sha256.clone(),
            engine_sha256: self.engine_sha256.clone(),
            receipt_sha256: self.receipt_sha256.clone(),
            epistemic_status: self.epistemic_status.clone(),
            linked_at: self.linked_at,
            output: output.clone(),
            support: "context".into(),
            source_claims_verified: false,
            production_activation_authorized: false,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Citation {
    pub document_id: String,
    pub chunk_id: String,
    pub excerpt: String,
    pub score: f32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextBundle {
    pub entity: WorldEntityRevision,
    pub route: RetrievalRoute,
    pub citations: Vec<Citation>,
    pub evidence: Vec<EvidenceLink>,
    pub facts: Vec<String>,
    pub unresolved: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_evidence: Vec<ModelEvidenceView>,
}

/// The exact scoped inputs consumed by the deterministic context renderer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextCapture {
    pub entity: WorldEntityRevision,
    pub valid_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub question: String,
    pub top_k: usize,
    pub documents: Vec<Document>,
    pub chunks: Vec<Chunk>,
    pub edges: Vec<KnowledgeEdge>,
    pub evidence: Vec<EvidenceLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_evidence: Vec<ModelEvidence>,
}
impl ContextCapture {
    fn validate(&self) -> Result<(), String> {
        let t = &self.entity.tenant_id;
        if self.entity.validate().is_err()
            || !self
                .entity
                .temporal
                .visible_at(self.valid_at, self.known_at)
            || self.question.len() > 512
            || self.top_k > 25
            || self.documents.len() > MAX_DOCUMENTS
            || self.evidence.len() > MAX_LINKS
            || self.chunks.len() > MAX_CHUNKS
            || self.edges.len() > 500
        {
            return Err("invalid or oversized context capture".into());
        }
        let docs: HashSet<_> = self.documents.iter().map(|d| d.document_id).collect();
        let chunks: HashSet<_> = self
            .chunks
            .iter()
            .map(|c| (c.document_id, c.chunk_id))
            .collect();
        if docs.len() != self.documents.len()
            || chunks.len() != self.chunks.len()
            || self
                .documents
                .iter()
                .any(|d| &d.tenant_id != t || d.ingested_at > self.known_at)
            || self
                .chunks
                .iter()
                .any(|c| &c.tenant_id != t || !docs.contains(&c.document_id))
            || self.evidence.iter().any(|e| {
                &e.tenant_id != t
                    || e.entity_id != self.entity.entity_id
                    || e.linked_at > self.known_at
                    || !chunks.contains(&(e.document_id, e.chunk_id))
            })
            || self
                .edges
                .iter()
                .any(|e| &e.tenant_id != t || !chunks.contains(&(e.document_id, e.chunk_id)))
        {
            return Err("context scope or provenance mismatch".into());
        }
        if self.model_evidence.len() > MAX_MODEL_EVIDENCE
            || self
                .model_evidence
                .windows(2)
                .any(|p| p[0].capture_id >= p[1].capture_id)
        {
            return Err("model evidence capacity or ordering mismatch".into());
        }
        for item in &self.model_evidence {
            item.view(self)?;
        }
        if serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > MAX_CAPTURE_BYTES {
            return Err("context capture byte limit".into());
        }
        Ok(())
    }
    fn query(&self) -> String {
        if self.question.trim().is_empty() {
            format!(
                "{} {} documentation",
                self.entity.entity_type, self.entity.entity_id.0
            )
        } else {
            self.question.clone()
        }
    }
}

#[derive(Debug, Clone)]
pub struct ContextRequest<'a> {
    pub tenant: &'a TenantId,
    pub entity: &'a EntityId,
    pub valid_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub question: &'a str,
    pub top_k: usize,
}

pub async fn capture_entity_context<
    W: WorldRepository + ?Sized,
    K: KnowledgeRepository + ?Sized,
>(
    world: &W,
    knowledge: &K,
    request: ContextRequest<'_>,
) -> Result<Option<ContextCapture>, String> {
    let ContextRequest {
        tenant,
        entity: id,
        valid_at,
        known_at,
        question,
        top_k,
    } = request;
    if question.len() > 512 || top_k > 25 {
        return Err("invalid context parameters".into());
    }
    let Some(entity) = world
        .entity_at(tenant, id, valid_at, known_at)
        .await
        .map_err(|e: WorldError| e.to_string())?
    else {
        return Ok(None);
    };
    if &entity.tenant_id != tenant || &entity.entity_id != id {
        return Err("entity scope mismatch".into());
    }
    let mut links = knowledge
        .evidence_for_entity(tenant, id)
        .await
        .map_err(|e| e.to_string())?;
    if links.len() > MAX_LINKS {
        return Err("context link limit".into());
    }
    links.sort_by_key(|e| e.evidence_id);
    let mut docs = BTreeMap::new();
    let mut chunks = Vec::new();
    let mut evidence = Vec::new();
    let mut bytes = 0usize;
    for link in links {
        if &link.tenant_id != tenant || &link.entity_id != id {
            return Err("evidence scope mismatch".into());
        }
        if link.linked_at > known_at {
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(slot) = docs.entry(link.document_id) {
            let Some(doc) = knowledge
                .document(tenant, link.document_id)
                .await
                .map_err(|e| e.to_string())?
            else {
                return Err("missing linked document".into());
            };
            if doc.ingested_at > known_at {
                continue;
            }
            let rows = knowledge
                .chunks(tenant, doc.document_id)
                .await
                .map_err(|e| e.to_string())?;
            bytes = bytes
                .saturating_add(serde_json::to_vec(&rows).map_err(|e| e.to_string())?.len())
                .saturating_add(serde_json::to_vec(&doc).map_err(|e| e.to_string())?.len());
            if bytes > MAX_CAPTURE_BYTES || chunks.len() + rows.len() > MAX_CHUNKS {
                return Err("context capture limit".into());
            }
            chunks.extend(rows);
            slot.insert(doc);
            if docs.len() > MAX_DOCUMENTS {
                return Err("context document limit".into());
            }
        }
        evidence.push(link);
    }
    chunks.sort_by_key(|c| (c.document_id, c.ordinal, c.chunk_id));
    let mut capture = ContextCapture {
        entity,
        valid_at,
        known_at,
        question: question.into(),
        top_k,
        documents: docs.into_values().collect(),
        chunks,
        edges: vec![],
        evidence,
        model_evidence: vec![],
    };
    let terms = capture
        .query()
        .split_whitespace()
        .map(|x| x.to_lowercase())
        .collect::<Vec<_>>();
    let mut edges = knowledge
        .edges_for_terms(tenant, &terms)
        .await
        .map_err(|e| e.to_string())?;
    let parents: HashSet<_> = capture
        .chunks
        .iter()
        .map(|c| (c.document_id, c.chunk_id))
        .collect();
    edges.retain(|e| parents.contains(&(e.document_id, e.chunk_id)));
    edges.sort_by_key(|e| e.edge_id);
    capture.edges = edges;
    capture.validate()?;
    Ok(Some(capture))
}

pub fn render_context(capture: &ContextCapture) -> Result<ContextBundle, String> {
    capture.validate()?;
    let query = capture.query();
    let semantic: HashMap<Key, f32> = HashMap::new();
    let ranked = rank(
        &query,
        capture.chunks.clone(),
        &capture.edges,
        &semantic,
        capture.top_k,
    );
    let mut citations = ranked
        .into_iter()
        .map(|r| Citation {
            document_id: r.chunk.document_id.to_string(),
            chunk_id: r.chunk.chunk_id.to_string(),
            excerpt: r.chunk.text.chars().take(280).collect(),
            score: r.score,
        })
        .collect::<Vec<_>>();
    if capture.question.trim().is_empty() && citations.is_empty() {
        for c in capture.chunks.iter().take(capture.top_k) {
            citations.push(Citation {
                document_id: c.document_id.to_string(),
                chunk_id: c.chunk_id.to_string(),
                excerpt: c.text.chars().take(280).collect(),
                score: 0.0,
            });
        }
    }
    let entity = &capture.entity;
    let mut facts = vec![
        format!("entity_type={}", entity.entity_type),
        format!("epistemic_status={:?}", entity.epistemic_status),
        format!("confidence={:.3}", entity.confidence),
    ];
    if let Some(status) = entity.attributes.get("status") {
        facts.push(format!("status={status}"))
    }
    let mut unresolved = if citations.is_empty() {
        vec!["No supporting document chunk retrieved; do not synthesize undocumented maintenance guidance.".into()]
    } else {
        vec![]
    };
    let model_evidence = capture
        .model_evidence
        .iter()
        .map(|e| e.view(capture))
        .collect::<Result<Vec<_>, _>>()?;
    if !model_evidence.is_empty() {
        unresolved.push("Model outputs are operator-associated context only; source assertions and uncertainty are not independently validated.".into());
    }
    Ok(ContextBundle {
        entity: entity.clone(),
        route: route_query(&query),
        citations,
        evidence: capture.evidence.clone(),
        facts,
        unresolved,
        model_evidence,
    })
}

pub async fn build_entity_context<W: WorldRepository + ?Sized, K: KnowledgeRepository + ?Sized>(
    world: &W,
    knowledge: &K,
    request: ContextRequest<'_>,
) -> Result<Option<ContextBundle>, String> {
    capture_entity_context(world, knowledge, request)
        .await?
        .as_ref()
        .map(render_context)
        .transpose()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextSnapshot {
    pub schema_version: u32,
    pub snapshot_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub engine_version: String,
    pub capture: ContextCapture,
    pub outcome: ContextBundle,
    pub digest: String,
}
impl ContextSnapshot {
    pub fn new(capture: ContextCapture) -> Result<Self, String> {
        let outcome = render_context(&capture)?;
        let mut row = Self {
            schema_version: 1,
            snapshot_id: Uuid::new_v4(),
            created_at: Utc::now(),
            engine_version: env!("CARGO_PKG_VERSION").into(),
            capture,
            outcome,
            digest: String::new(),
        };
        if row.capture.known_at > row.created_at {
            return Err("future knowledge cutoff".into());
        }
        row.digest = row.compute_digest()?;
        Ok(row)
    }
    fn compute_digest(&self) -> Result<String, String> {
        let mut copy = self.clone();
        copy.digest.clear();
        Ok(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&copy).map_err(|e| e.to_string())?)
        ))
    }
    pub fn verify(&self) -> Result<bool, String> {
        self.capture.validate()?;
        Ok(self.schema_version == 1
            && self.capture.known_at <= self.created_at
            && self.outcome.entity == self.capture.entity
            && self.outcome.model_evidence
                == self
                    .capture
                    .model_evidence
                    .iter()
                    .map(|e| e.view(&self.capture))
                    .collect::<Result<Vec<_>, _>>()?
            && self.digest == self.compute_digest()?)
    }
    pub fn tenant(&self) -> &TenantId {
        &self.capture.entity.tenant_id
    }
}
#[async_trait]
pub trait ContextSnapshotRepository: Send + Sync {
    async fn put(&self, snapshot: ContextSnapshot) -> Result<(), String>;
    async fn get(&self, tenant: &TenantId, id: Uuid) -> Result<Option<ContextSnapshot>, String>;
}
#[derive(Default, Clone)]
pub struct MemoryContextSnapshotRepository {
    rows: Arc<RwLock<HashMap<(TenantId, Uuid), ContextSnapshot>>>,
}
#[async_trait]
impl ContextSnapshotRepository for MemoryContextSnapshotRepository {
    async fn put(&self, row: ContextSnapshot) -> Result<(), String> {
        if !row.verify()? {
            return Err("invalid snapshot digest".into());
        }
        let key = (row.tenant().clone(), row.snapshot_id);
        let mut rows = self.rows.write().await;
        if rows.contains_key(&key) {
            return Err("duplicate snapshot".into());
        }
        rows.insert(key, row);
        Ok(())
    }
    async fn get(&self, t: &TenantId, id: Uuid) -> Result<Option<ContextSnapshot>, String> {
        let row = self.rows.read().await.get(&(t.clone(), id)).cloned();
        if let Some(r) = &row {
            if !r.verify()? {
                return Err("invalid snapshot digest".into());
            }
        }
        Ok(row)
    }
}
