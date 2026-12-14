use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Arc};
use swp_agent_runtime::{ExecutionPlan, RiskClass};
use swp_confidence::ConfidenceReport;
use swp_core_types::TenantId;
use swp_policy::{PolicyContext, PolicyEffect, PolicyReport, PolicySet};
use swp_verification::{
    CompositeVerifier, ConfidenceVerifier, ConfirmationVerifier, EvidenceVerifier,
    PlanInvariantVerifier, VerificationContext, VerificationReport, VerificationStatus,
};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreflightReport {
    pub policy: PolicyReport,
    pub verification: VerificationReport,
    pub allowed: bool,
}

#[derive(Debug, Clone)]
pub struct AssuranceGate {
    policy: PolicySet,
}

impl Default for AssuranceGate {
    fn default() -> Self {
        Self {
            policy: PolicySet::default_embedded(),
        }
    }
}

impl AssuranceGate {
    pub fn from_policy(policy: PolicySet) -> Self {
        Self { policy }
    }

    pub fn preflight(
        &self,
        plan: &ExecutionPlan,
        confirmed: bool,
        data_classification: &str,
    ) -> PreflightReport {
        let policy = self.policy.evaluate(&PolicyContext {
            action: "geo.execute".into(),
            risk: plan.risk,
            confirmed,
            data_classification: data_classification.into(),
        });
        let verifier = CompositeVerifier {
            verifiers: vec![
                Box::new(PlanInvariantVerifier),
                Box::new(ConfirmationVerifier),
            ],
        };
        let verification = verifier.verify_all(&VerificationContext {
            plan,
            confirmed,
            evidence_count: 0,
            confidence: None,
        });
        let allowed = policy.decision == PolicyEffect::Permit
            && verification.status == VerificationStatus::Pass;
        PreflightReport {
            policy,
            verification,
            allowed,
        }
    }

    pub fn postflight(
        &self,
        plan: &ExecutionPlan,
        confirmed: bool,
        evidence_count: usize,
        confidence: &ConfidenceReport,
    ) -> VerificationReport {
        let verifier = CompositeVerifier {
            verifiers: vec![
                Box::new(EvidenceVerifier { minimum: 1 }),
                Box::new(ConfidenceVerifier { minimum: 0.55 }),
            ],
        };
        verifier.verify_all(&VerificationContext {
            plan,
            confirmed,
            evidence_count,
            confidence: Some(confidence),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReproducibilityLevel {
    R0,
    R1,
    R2,
    R3,
    R4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSupport {
    Supports,
    Contradicts,
    Context,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRef {
    pub evidence_id: String,
    pub kind: String,
    pub reference: String,
    pub support: EvidenceSupport,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaimRecord {
    pub claim_id: String,
    pub text: String,
    pub evidence_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRecord {
    pub tool_id: String,
    pub input_digest: String,
    pub output_digest: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HumanAction {
    pub actor: String,
    pub action: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftwareRef {
    pub component: String,
    pub version: String,
    pub digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionEnvelope {
    pub decision_id: Uuid,
    pub tenant_id: TenantId,
    pub created_at: DateTime<Utc>,
    pub request_kind: String,
    pub request_digest: String,
    pub request: Value,
    pub valid_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub plan: ExecutionPlan,
    pub risk: RiskClass,
    pub evidence: Vec<EvidenceRef>,
    pub claims: Vec<ClaimRecord>,
    pub tools: Vec<ToolRecord>,
    pub policy: PolicyReport,
    pub verifications: Vec<VerificationReport>,
    pub confidence: ConfidenceReport,
    pub outcome: Value,
    pub human_actions: Vec<HumanAction>,
    pub software: Vec<SoftwareRef>,
    pub reproducibility: ReproducibilityLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay_trace: Option<swp_replay::ReplayTrace>,
    pub envelope_digest: String,
}

impl DecisionEnvelope {
    fn validate_capture(&self) -> Result<(), AssuranceError> {
        if let Some(trace) = &self.replay_trace {
            trace
                .validate()
                .map_err(|_| AssuranceError::InvalidDigest)?;
            if self.reproducibility != ReproducibilityLevel::R2
                || self.request_kind != "geo.execute"
                || trace.tenant != self.tenant_id
                || trace.valid_at != self.valid_at
                || trace.known_at != self.known_at
                || trace.known_at > self.created_at
                || trace.preview.plan != self.plan
                || self.risk != self.plan.risk
                || self.request.get("text").and_then(Value::as_str)
                    != Some(trace.preview.original.as_str())
                || self.request.get("confirmed").and_then(Value::as_bool) != Some(trace.confirmed)
                || digest_json(&self.request)? != self.request_digest
            {
                return Err(AssuranceError::InvalidDigest);
            }
        } else if self.reproducibility == ReproducibilityLevel::R2 {
            return Err(AssuranceError::InvalidDigest);
        }
        let mut contexts = self
            .evidence
            .iter()
            .filter(|e| e.kind == "sealed_context_snapshot");
        if let Some(attachment) = self.request.get("context_snapshot") {
            let id = attachment["snapshot_id"]
                .as_str()
                .ok_or(AssuranceError::InvalidDigest)?;
            let digest = attachment["digest"]
                .as_str()
                .ok_or(AssuranceError::InvalidDigest)?;
            let evidence = contexts.next().ok_or(AssuranceError::InvalidDigest)?;
            if Uuid::parse_str(id).is_err()
                || digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || self.replay_trace.is_none()
                || evidence.evidence_id != format!("context-snapshot:{id}")
                || evidence.reference != format!("{id}:{digest}")
                || evidence.support != EvidenceSupport::Context
                || evidence.confidence != 0.0
                || !self.confidence.abstain
                || self
                    .claims
                    .iter()
                    .any(|c| c.evidence_ids.contains(&evidence.evidence_id))
            {
                return Err(AssuranceError::InvalidDigest);
            }
        }
        if contexts.next().is_some() {
            return Err(AssuranceError::InvalidDigest);
        }
        Ok(())
    }
    pub fn seal(mut self) -> Result<Self, AssuranceError> {
        self.validate_capture()?;
        if self.reproducibility > ReproducibilityLevel::R2 {
            return Err(AssuranceError::InvalidDigest);
        }
        self.envelope_digest.clear();
        self.envelope_digest = digest_json(&self)?;
        Ok(self)
    }

    pub fn verify_digest(&self) -> Result<bool, AssuranceError> {
        // Old envelopes did not contain the optional field. Do not rewrite their digest.
        if self.replay_trace.is_some()
            || self.request.get("context_snapshot").is_some()
            || self
                .evidence
                .iter()
                .any(|e| e.kind == "sealed_context_snapshot")
        {
            self.validate_capture()?;
        }
        let expected = self.envelope_digest.clone();
        let mut unsigned = self.clone();
        unsigned.envelope_digest.clear();
        Ok(expected == digest_json(&unsigned)?)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReasoningRecord {
    pub decision_id: Uuid,
    pub tenant_id: TenantId,
    pub claims: Vec<ClaimRecord>,
    pub evidence: Vec<EvidenceRef>,
    pub tools: Vec<ToolRecord>,
    pub policy: PolicyReport,
    pub verifications: Vec<VerificationReport>,
    pub confidence: ConfidenceReport,
    pub unsupported_claim_ids: Vec<String>,
    pub reproducibility: ReproducibilityLevel,
    pub compliance_note: String,
}

pub fn reasoning_record(envelope: &DecisionEnvelope) -> ReasoningRecord {
    let unsupported_claim_ids = envelope
        .claims
        .iter()
        .filter(|c| {
            c.evidence_ids.is_empty()
                || !c.evidence_ids.iter().all(|id| {
                    envelope
                        .evidence
                        .iter()
                        .any(|e| &e.evidence_id == id && e.support == EvidenceSupport::Supports)
                })
        })
        .map(|c| c.claim_id.clone())
        .collect();
    ReasoningRecord {
        decision_id: envelope.decision_id,
        tenant_id: envelope.tenant_id.clone(),
        claims: envelope.claims.clone(),
        evidence: envelope.evidence.clone(),
        tools: envelope.tools.clone(),
        policy: envelope.policy.clone(),
        verifications: envelope.verifications.clone(),
        confidence: envelope.confidence.clone(),
        unsupported_claim_ids,
        reproducibility: envelope.reproducibility,
        compliance_note: "Compliance projection contains externally verifiable evidence, tool records, policy decisions, confidence and verifier outputs.".into(),
    }
}

pub fn digest_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn digest_json<T: Serialize>(value: &T) -> Result<String, AssuranceError> {
    Ok(digest_bytes(&serde_json::to_vec(value).map_err(|e| {
        AssuranceError::Serialization(e.to_string())
    })?))
}

#[derive(Debug, Error)]
pub enum AssuranceError {
    #[error("duplicate immutable decision: {0}")]
    DuplicateDecision(Uuid),
    #[error("decision not found")]
    NotFound,
    #[error("serialization: {0}")]
    Serialization(String),
    #[error("repository: {0}")]
    Repository(String),
    #[error("decision envelope digest is invalid")]
    InvalidDigest,
}

#[async_trait]
pub trait DecisionRepository: Send + Sync {
    async fn put(&self, envelope: DecisionEnvelope) -> Result<(), AssuranceError>;
    async fn get(
        &self,
        tenant: &TenantId,
        decision_id: Uuid,
    ) -> Result<Option<DecisionEnvelope>, AssuranceError>;
}

#[derive(Default, Clone)]
pub struct MemoryDecisionRepository {
    rows: Arc<RwLock<HashMap<(TenantId, Uuid), DecisionEnvelope>>>,
}

#[async_trait]
impl DecisionRepository for MemoryDecisionRepository {
    async fn put(&self, envelope: DecisionEnvelope) -> Result<(), AssuranceError> {
        if !envelope.verify_digest()? {
            return Err(AssuranceError::InvalidDigest);
        }
        let mut rows = self.rows.write().await;
        let key = (envelope.tenant_id.clone(), envelope.decision_id);
        if rows.contains_key(&key) {
            return Err(AssuranceError::DuplicateDecision(envelope.decision_id));
        }
        rows.insert(key, envelope);
        Ok(())
    }

    async fn get(
        &self,
        tenant: &TenantId,
        decision_id: Uuid,
    ) -> Result<Option<DecisionEnvelope>, AssuranceError> {
        Ok(self
            .rows
            .read()
            .await
            .get(&(tenant.clone(), decision_id))
            .cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swp_agent_runtime::{Capability, PlanStep};
    use swp_confidence::{ConfidenceInterval, ConfidenceReport};
    use swp_policy::{PolicyEffect, PolicyReport};

    fn envelope() -> DecisionEnvelope {
        DecisionEnvelope {
            decision_id: Uuid::from_u128(1),
            tenant_id: TenantId("demo".into()),
            created_at: Utc::now(),
            request_kind: "geo.execute".into(),
            request_digest: "abc".into(),
            request: serde_json::json!({"q":"x"}),
            valid_at: Utc::now(),
            known_at: Utc::now(),
            plan: ExecutionPlan {
                steps: vec![PlanStep {
                    tool_id: "geo.find_entities".into(),
                    required_capability: Capability::GeoRead,
                    risk: RiskClass::Read,
                }],
                risk: RiskClass::Read,
                confirmation_required: false,
            },
            risk: RiskClass::Read,
            evidence: vec![],
            claims: vec![],
            tools: vec![],
            policy: PolicyReport {
                policy_version: "v".into(),
                decision: PolicyEffect::Permit,
                matched_rule_id: None,
                reasons: vec![],
            },
            verifications: vec![],
            confidence: ConfidenceReport {
                raw_probability: 1.0,
                calibrated_confidence: 0.8,
                interval: ConfidenceInterval {
                    lower: 0.7,
                    upper: 0.9,
                },
                evidence_quality: "medium".into(),
                ood_risk: "low".into(),
                abstain: false,
                reasons: vec![],
                calibration_method: "test".into(),
            },
            outcome: serde_json::json!({}),
            human_actions: vec![],
            software: vec![],
            reproducibility: ReproducibilityLevel::R1,
            replay_trace: None,
            envelope_digest: String::new(),
        }
        .seal()
        .unwrap()
    }

    #[test]
    fn legacy_envelope_is_not_rewritten_and_r2_requires_capture() {
        let old = envelope();
        let json = serde_json::to_value(&old).unwrap();
        assert!(json.get("replay_trace").is_none());
        let restored: DecisionEnvelope = serde_json::from_value(json).unwrap();
        assert!(restored.verify_digest().unwrap());
        let mut false_r2 = restored;
        false_r2.reproducibility = ReproducibilityLevel::R2;
        assert!(false_r2.seal().is_err());
    }
    #[test]
    fn legacy_envelope_cannot_claim_sealed_model_context() {
        let mut invalid = envelope();
        invalid.request["context_snapshot"] =
            serde_json::json!({"snapshot_id":Uuid::nil(),"digest":"a".repeat(64)});
        assert!(invalid.seal().is_err());
        let mut invalid = envelope();
        invalid.evidence.push(EvidenceRef {
            evidence_id: "context-snapshot:unbound".into(),
            kind: "sealed_context_snapshot".into(),
            reference: "unbound".into(),
            support: EvidenceSupport::Supports,
            confidence: 1.0,
        });
        assert!(invalid.seal().is_err());
    }
    #[tokio::test]
    async fn immutable_store_rejects_duplicate() {
        let repo = MemoryDecisionRepository::default();
        let e = envelope();
        repo.put(e.clone()).await.unwrap();
        assert!(matches!(
            repo.put(e).await,
            Err(AssuranceError::DuplicateDecision(_))
        ));
    }
}
