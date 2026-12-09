use async_trait::async_trait;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Arc};
use swp_core_types::{EntityId, SourceId, TenantId};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Document {
    pub document_id: Uuid,
    pub tenant_id: TenantId,
    pub source_id: SourceId,
    pub title: String,
    pub media_type: String,
    pub classification: String,
    pub sha256: String,
    pub ingested_at: DateTime<Utc>,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chunk {
    pub chunk_id: Uuid,
    pub tenant_id: TenantId,
    pub document_id: Uuid,
    pub ordinal: u32,
    pub text: String,
    pub token_estimate: u32,
    pub embedding: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct KnowledgeEdge {
    pub edge_id: Uuid,
    pub tenant_id: TenantId,
    pub subject: String,
    pub predicate: String,
    pub object: String,
    pub document_id: Uuid,
    pub chunk_id: Uuid,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EvidenceLink {
    pub evidence_id: Uuid,
    pub tenant_id: TenantId,
    pub entity_id: EntityId,
    pub document_id: Uuid,
    pub chunk_id: Uuid,
    pub relation: String,
    pub confidence: f32,
    pub linked_at: DateTime<Utc>,
}

#[derive(Debug, Error)]
pub enum KnowledgeError {
    #[error("invalid document: {0}")]
    Invalid(String),
    #[error("repository: {0}")]
    Repository(String),
}

#[derive(Debug, Clone)]
pub struct ChunkingPolicy {
    pub max_chars: usize,
    pub overlap_chars: usize,
}
impl Default for ChunkingPolicy {
    fn default() -> Self {
        Self {
            max_chars: 1200,
            overlap_chars: 120,
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn stable_id(bytes: &[u8]) -> Uuid {
    let digest = Sha256::digest(bytes);
    let mut id = [0u8; 16];
    id.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(id)
}

pub fn chunk_text(
    tenant: TenantId,
    document_id: Uuid,
    text: &str,
    policy: &ChunkingPolicy,
) -> Result<Vec<Chunk>, KnowledgeError> {
    if policy.max_chars == 0 || policy.overlap_chars >= policy.max_chars {
        return Err(KnowledgeError::Invalid("invalid chunking policy".into()));
    }
    if text.len() > 512_000 {
        return Err(KnowledgeError::Invalid("document too large".into()));
    }
    let normalized = text.replace("\r\n", "\n");
    if normalized.trim().is_empty() {
        return Err(KnowledgeError::Invalid("empty document".into()));
    }
    let chars: Vec<char> = normalized.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut ordinal = 0u32;
    while start < chars.len() {
        let mut end = (start + policy.max_chars).min(chars.len());
        if end < chars.len() {
            let floor = start + policy.max_chars / 2;
            let mut e = end;
            while e > floor && !chars[e - 1].is_whitespace() {
                e -= 1;
            }
            if e > floor {
                end = e;
            }
        }
        let text: String = chars[start..end]
            .iter()
            .collect::<String>()
            .trim()
            .to_string();
        if !text.is_empty() {
            out.push(Chunk {
                chunk_id: stable_id(format!("{document_id}:{ordinal}").as_bytes()),
                tenant_id: tenant.clone(),
                document_id,
                ordinal,
                text: text.clone(),
                token_estimate: (text.chars().count() as u32 / 4).max(1),
                embedding: None,
            });
            ordinal += 1;
        }
        if end == chars.len() {
            break;
        }
        start = (end - policy.overlap_chars.min(end - start - 1)).max(start + 1);
    }
    Ok(out)
}

pub fn extract_deterministic_edges(
    tenant: TenantId,
    document_id: Uuid,
    chunks: &[Chunk],
) -> Vec<KnowledgeEdge> {
    let re=Regex::new(r"(?i)\b([A-Z][A-Za-z0-9_-]{2,})\s+(is|uses|requires|connects|contains|supports)\s+([A-Za-z0-9_ -]{2,48})").unwrap();
    let mut edges = Vec::new();
    for c in chunks {
        for cap in re.captures_iter(&c.text) {
            edges.push(KnowledgeEdge {
                edge_id: stable_id(
                    format!(
                        "{}:{}:{}",
                        c.chunk_id,
                        cap.get(0).unwrap().start(),
                        cap.get(0).unwrap().as_str()
                    )
                    .as_bytes(),
                ),
                tenant_id: tenant.clone(),
                subject: cap[1].trim().to_string(),
                predicate: cap[2].to_lowercase(),
                object: cap[3].trim().trim_end_matches('.').to_string(),
                document_id,
                chunk_id: c.chunk_id,
                confidence: 0.75,
            })
        }
    }
    edges
}

#[async_trait]
pub trait KnowledgeRepository: Send + Sync {
    async fn put_document(
        &self,
        document: Document,
        chunks: Vec<Chunk>,
        edges: Vec<KnowledgeEdge>,
    ) -> Result<(), KnowledgeError>;
    async fn document(
        &self,
        tenant: &TenantId,
        id: Uuid,
    ) -> Result<Option<Document>, KnowledgeError>;
    async fn chunks(&self, tenant: &TenantId, document: Uuid)
        -> Result<Vec<Chunk>, KnowledgeError>;
    async fn all_chunks(&self, tenant: &TenantId) -> Result<Vec<Chunk>, KnowledgeError>;
    async fn edges_for_terms(
        &self,
        tenant: &TenantId,
        terms: &[String],
    ) -> Result<Vec<KnowledgeEdge>, KnowledgeError>;
    async fn link_evidence(&self, link: EvidenceLink) -> Result<(), KnowledgeError>;
    async fn evidence_for_entity(
        &self,
        tenant: &TenantId,
        entity: &EntityId,
    ) -> Result<Vec<EvidenceLink>, KnowledgeError>;
}

#[derive(Default, Clone)]
pub struct MemoryKnowledgeRepository {
    docs: Arc<RwLock<HashMap<(String, Uuid), Document>>>,
    chunks: Arc<RwLock<Vec<Chunk>>>,
    edges: Arc<RwLock<Vec<KnowledgeEdge>>>,
    evidence: Arc<RwLock<Vec<EvidenceLink>>>,
}
#[async_trait]
impl KnowledgeRepository for MemoryKnowledgeRepository {
    async fn put_document(
        &self,
        d: Document,
        c: Vec<Chunk>,
        e: Vec<KnowledgeEdge>,
    ) -> Result<(), KnowledgeError> {
        let key = (d.tenant_id.0.clone(), d.document_id);
        let mut docs = self.docs.write().await;
        if docs.contains_key(&key) {
            return Ok(());
        }
        let mut chunks = self.chunks.write().await;
        let mut edges = self.edges.write().await;
        chunks.extend(c);
        edges.extend(e);
        docs.insert(key, d);
        Ok(())
    }
    async fn document(&self, t: &TenantId, id: Uuid) -> Result<Option<Document>, KnowledgeError> {
        Ok(self.docs.read().await.get(&(t.0.clone(), id)).cloned())
    }
    async fn chunks(&self, t: &TenantId, d: Uuid) -> Result<Vec<Chunk>, KnowledgeError> {
        Ok(self
            .chunks
            .read()
            .await
            .iter()
            .filter(|c| &c.tenant_id == t && c.document_id == d)
            .cloned()
            .collect())
    }
    async fn all_chunks(&self, t: &TenantId) -> Result<Vec<Chunk>, KnowledgeError> {
        Ok(self
            .chunks
            .read()
            .await
            .iter()
            .filter(|c| &c.tenant_id == t)
            .cloned()
            .collect())
    }
    async fn edges_for_terms(
        &self,
        t: &TenantId,
        terms: &[String],
    ) -> Result<Vec<KnowledgeEdge>, KnowledgeError> {
        let terms: Vec<String> = terms.iter().map(|x| x.to_lowercase()).collect();
        Ok(self
            .edges
            .read()
            .await
            .iter()
            .filter(|e| {
                &e.tenant_id == t
                    && terms.iter().any(|x| {
                        e.subject.to_lowercase().contains(x) || e.object.to_lowercase().contains(x)
                    })
            })
            .cloned()
            .collect())
    }
    async fn link_evidence(&self, l: EvidenceLink) -> Result<(), KnowledgeError> {
        if self.document(&l.tenant_id, l.document_id).await?.is_none()
            || !self
                .chunks(&l.tenant_id, l.document_id)
                .await?
                .iter()
                .any(|c| c.chunk_id == l.chunk_id)
        {
            return Err(KnowledgeError::Invalid("evidence parent mismatch".into()));
        }
        let mut rows = self.evidence.write().await;
        if !rows.iter().any(|e| {
            e.tenant_id == l.tenant_id
                && e.entity_id == l.entity_id
                && e.document_id == l.document_id
                && e.chunk_id == l.chunk_id
                && e.relation == l.relation
        }) {
            rows.push(l);
        }
        Ok(())
    }
    async fn evidence_for_entity(
        &self,
        t: &TenantId,
        e: &EntityId,
    ) -> Result<Vec<EvidenceLink>, KnowledgeError> {
        Ok(self
            .evidence
            .read()
            .await
            .iter()
            .filter(|x| &x.tenant_id == t && &x.entity_id == e)
            .cloned()
            .collect())
    }
}

#[derive(Debug, Clone)]
pub struct IngestedDocument {
    pub document: Document,
    pub chunks: Vec<Chunk>,
    pub edges: Vec<KnowledgeEdge>,
}
#[derive(Debug, Clone)]
pub struct TextDocumentInput<'a> {
    pub tenant: TenantId,
    pub source: SourceId,
    pub title: String,
    pub media_type: String,
    pub classification: String,
    pub text: &'a str,
    pub metadata: Value,
    pub now: DateTime<Utc>,
}

pub fn prepare_text_document(
    input: TextDocumentInput<'_>,
    policy: &ChunkingPolicy,
) -> Result<IngestedDocument, KnowledgeError> {
    let TextDocumentInput {
        tenant,
        source,
        title,
        media_type,
        classification,
        text,
        metadata,
        now,
    } = input;
    if !matches!(media_type.as_str(), "text/plain" | "text/markdown") {
        return Err(KnowledgeError::Invalid("v0.3 deterministic core accepts text/plain or text/markdown; other formats require an approved extractor adapter".into()));
    }
    let document_id = stable_id(
        &serde_json::to_vec(&(
            &tenant,
            &source,
            &title,
            &media_type,
            &classification,
            sha256_hex(text.as_bytes()),
            &metadata,
        ))
        .map_err(|e| KnowledgeError::Invalid(e.to_string()))?,
    );
    let chunks = chunk_text(tenant.clone(), document_id, text, policy)?;
    let edges = extract_deterministic_edges(tenant.clone(), document_id, &chunks);
    let document = Document {
        document_id,
        tenant_id: tenant,
        source_id: source,
        title,
        media_type,
        classification,
        sha256: sha256_hex(text.as_bytes()),
        ingested_at: now,
        metadata,
    };
    Ok(IngestedDocument {
        document,
        chunks,
        edges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn chunking_is_deterministic_in_content() {
        let p = ChunkingPolicy {
            max_chars: 24,
            overlap_chars: 4,
        };
        let a = chunk_text(
            TenantId("t".into()),
            Uuid::nil(),
            "Pump P104 requires filter F2. Pump P104 supports line A.",
            &p,
        )
        .unwrap();
        let b = chunk_text(
            TenantId("t".into()),
            Uuid::nil(),
            "Pump P104 requires filter F2. Pump P104 supports line A.",
            &p,
        )
        .unwrap();
        assert_eq!(
            a.iter().map(|x| &x.text).collect::<Vec<_>>(),
            b.iter().map(|x| &x.text).collect::<Vec<_>>()
        )
    }
    #[test]
    fn document_identity_is_independent_of_ingestion_time() {
        let input = TextDocumentInput {
            tenant: TenantId("t".into()),
            source: SourceId("s".into()),
            title: "manual".into(),
            media_type: "text/plain".into(),
            classification: "internal".into(),
            text: "Pump P104 requires filter F2.",
            metadata: json!({"revision": 1}),
            now: Utc::now(),
        };
        let policy = ChunkingPolicy::default();
        let first = prepare_text_document(input.clone(), &policy).unwrap();
        let mut later = input;
        later.now += chrono::Duration::seconds(1);
        let second = prepare_text_document(later, &policy).unwrap();
        assert_eq!(first.document.document_id, second.document.document_id);
        assert_eq!(first.document.sha256, second.document.sha256);
        assert_eq!(first.chunks, second.chunks);
        assert_eq!(first.edges, second.edges);
        assert_ne!(first.document.ingested_at, second.document.ingested_at);
    }

    #[test]
    fn unsupported_binary_media_type_requires_adapter() {
        let r = prepare_text_document(
            TextDocumentInput {
                tenant: TenantId("t".into()),
                source: SourceId("s".into()),
                title: "x".into(),
                media_type: "application/pdf".into(),
                classification: "internal".into(),
                text: "pdf",
                metadata: json!({}),
                now: Utc::now(),
            },
            &ChunkingPolicy::default(),
        );
        assert!(r.is_err())
    }
}

#[cfg(test)]
mod audit_regressions {
    use super::*;
    #[test]
    fn overlap_progress_and_stable_chunk_ids() {
        let policy = ChunkingPolicy {
            max_chars: 8,
            overlap_chars: 7,
        };
        let text = "abc def ghi jkl mno";
        let a = chunk_text(TenantId("t".into()), Uuid::nil(), text, &policy).unwrap();
        let b = chunk_text(TenantId("t".into()), Uuid::nil(), text, &policy).unwrap();
        assert_eq!(a, b);
        assert!(!a.is_empty());
        assert!(a.len() <= text.chars().count());
    }
}
