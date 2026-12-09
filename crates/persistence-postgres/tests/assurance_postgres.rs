use chrono::Utc;
use serde_json::json;
use sqlx::PgPool;
use swp_agent_runtime::{Capability, ExecutionPlan, PlanStep, RiskClass};
use swp_assurance::{DecisionEnvelope, DecisionRepository, ReproducibilityLevel};
use swp_confidence::{ConfidenceInterval, ConfidenceReport};
use swp_core_types::TenantId;
use swp_persistence_postgres::PostgresDecisionRepository;
use swp_policy::{PolicyEffect, PolicyReport};
use uuid::Uuid;

fn envelope(tenant: &str, id: Uuid) -> DecisionEnvelope {
    let now = Utc::now();
    DecisionEnvelope {
        decision_id: id,
        tenant_id: TenantId(tenant.into()),
        created_at: now,
        request_kind: "test.geo".into(),
        request_digest: "request-digest".into(),
        request: json!({"query":"test"}),
        valid_at: now,
        known_at: now,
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
            policy_version: "test".into(),
            decision: PolicyEffect::Permit,
            matched_rule_id: None,
            reasons: vec![],
        },
        verifications: vec![],
        confidence: ConfidenceReport {
            raw_probability: 0.9,
            calibrated_confidence: 0.8,
            interval: ConfidenceInterval {
                lower: 0.7,
                upper: 0.9,
            },
            evidence_quality: "test".into(),
            ood_risk: "low".into(),
            abstain: false,
            reasons: vec![],
            calibration_method: "test".into(),
        },
        outcome: json!({"ok":true}),
        human_actions: vec![],
        software: vec![],
        reproducibility: ReproducibilityLevel::R1,
        replay_trace: None,
        envelope_digest: String::new(),
    }
    .seal()
    .unwrap()
}

#[tokio::test]
async fn assurance_store_is_immutable_and_tenant_scoped() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let repo = PostgresDecisionRepository::new(pool.clone());
    let decision_id = Uuid::new_v4();
    let row = envelope("assurance-test-a", decision_id);

    repo.put(row.clone()).await.unwrap();
    assert!(repo
        .get(&TenantId("assurance-test-a".into()), decision_id)
        .await
        .unwrap()
        .is_some());
    assert!(repo
        .get(&TenantId("assurance-test-b".into()), decision_id)
        .await
        .unwrap()
        .is_none());
    assert!(repo.put(row).await.is_err());

    let mutation = sqlx::query(
        "UPDATE decision_envelopes SET reproducibility='r2' WHERE tenant_id=$1 AND decision_id=$2",
    )
    .bind("assurance-test-a")
    .bind(decision_id)
    .execute(&pool)
    .await;
    assert!(mutation.is_err());
}
