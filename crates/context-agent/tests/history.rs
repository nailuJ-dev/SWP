use chrono::{Duration, TimeZone, Utc};
use serde_json::json;
use swp_context_agent::{
    capture_entity_context, render_context, ContextRequest, ContextSnapshot,
    ContextSnapshotRepository, MemoryContextSnapshotRepository,
};
use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId, TenantId};
use swp_knowledge::{
    prepare_text_document, ChunkingPolicy, EvidenceLink, KnowledgeRepository,
    MemoryKnowledgeRepository, TextDocumentInput,
};
use swp_world_state::{MemoryWorldRepository, Point, WorldEntityRevision, WorldRepository};
use uuid::Uuid;

#[tokio::test]
async fn historical_snapshot_excludes_late_documents_and_replays_without_repositories() {
    let t = Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap();
    let tenant = TenantId("cell-a".into());
    let id = EntityId(Uuid::from_u128(1));
    let world = MemoryWorldRepository::default();
    let knowledge = MemoryKnowledgeRepository::default();
    world
        .upsert_entity_revision(WorldEntityRevision {
            revision_id: Uuid::from_u128(2),
            tenant_id: tenant.clone(),
            entity_id: id.clone(),
            entity_type: "pump".into(),
            point: Point { lon: 1., lat: 2. },
            attributes: json!({"status":"degraded"}),
            epistemic_status: EpistemicStatus::Observed,
            confidence: 1.,
            source_id: SourceId("sensor".into()),
            temporal: BitemporalWindow {
                valid_from: t,
                valid_to: None,
                system_from: t,
                system_to: None,
            },
        })
        .await
        .unwrap();
    for (i, text) in [
        (1, "Pump requires filter A."),
        (3, "Pump requires filter B."),
    ] {
        let at = t + Duration::hours(i);
        let prepared = prepare_text_document(
            TextDocumentInput {
                tenant: tenant.clone(),
                source: SourceId("docs".into()),
                title: format!("manual-{i}"),
                media_type: "text/plain".into(),
                classification: "internal".into(),
                text,
                metadata: json!({}),
                now: at,
            },
            &ChunkingPolicy::default(),
        )
        .unwrap();
        let link = EvidenceLink {
            evidence_id: Uuid::new_v4(),
            tenant_id: tenant.clone(),
            entity_id: id.clone(),
            document_id: prepared.document.document_id,
            chunk_id: prepared.chunks[0].chunk_id,
            relation: "documents".into(),
            confidence: 0.5,
            linked_at: at,
        };
        knowledge
            .put_document(prepared.document, prepared.chunks, prepared.edges)
            .await
            .unwrap();
        knowledge.link_evidence(link).await.unwrap();
    }
    let known = t + Duration::hours(2);
    let capture = capture_entity_context(
        &world,
        &knowledge,
        ContextRequest {
            tenant: &tenant,
            entity: &id,
            valid_at: t,
            known_at: known,
            question: "pump filter",
            top_k: 5,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(capture.documents.len(), 1);
    assert_eq!(capture.evidence.len(), 1);
    assert_eq!(render_context(&capture).unwrap().citations.len(), 1);
    // Empty extensions must not change the legacy serialized digest layout.
    assert!(serde_json::to_value(&capture)
        .unwrap()
        .get("model_evidence")
        .is_none());
    let mut extended = capture.clone();
    let raw = serde_json::to_string(&json!({
        "id":"a".repeat(32),"sha256":"b".repeat(64),"engine_sha256":"c".repeat(64),
        "reproducibility":"same_binary_offline_reexecution",
        "output":{"model":"environment.scalar-forecast.v1","confidence":"empirical_interval_uncalibrated","metrics":{"point":10}}
    })).unwrap();
    use sha2::{Digest, Sha256};
    extended
        .model_evidence
        .push(swp_context_agent::ModelEvidence {
            tenant_id: tenant.clone(),
            entity_id: id.clone(),
            revision_id: extended.entity.revision_id,
            capture_id: "a".repeat(32),
            capture_sha256: "b".repeat(64),
            engine_sha256: "c".repeat(64),
            receipt_sha256: format!("{:x}", Sha256::digest(raw.as_bytes())),
            epistemic_status: "predicted".into(),
            valid_at: t,
            context_known_at: t,
            linked_at: known,
            sealed_receipt: raw,
        });
    let enriched = ContextSnapshot::new(extended.clone()).unwrap();
    assert!(enriched.verify().unwrap());
    assert_eq!(enriched.outcome.model_evidence[0].support, "context");
    assert!(!enriched.outcome.model_evidence[0].source_claims_verified);
    assert_eq!(
        enriched.outcome.facts,
        render_context(&capture).unwrap().facts
    );
    assert_eq!(render_context(&enriched.capture).unwrap(), enriched.outcome);
    let mut wrong = extended.clone();
    wrong.model_evidence[0].linked_at = known + Duration::seconds(1);
    assert!(render_context(&wrong).is_err());
    let mut wrong = extended.clone();
    wrong.model_evidence[0].tenant_id = TenantId("other".into());
    assert!(render_context(&wrong).is_err());
    let mut wrong = extended.clone();
    wrong.model_evidence[0].epistemic_status = "observed".into();
    assert!(render_context(&wrong).is_err());
    let mut wrong = extended;
    wrong.model_evidence[0].sealed_receipt.push(' ');
    assert!(render_context(&wrong).is_err());
    let snapshot = ContextSnapshot::new(capture).unwrap();
    let stored = MemoryContextSnapshotRepository::default();
    stored.put(snapshot.clone()).await.unwrap();
    assert!(stored
        .get(&TenantId("other".into()), snapshot.snapshot_id)
        .await
        .unwrap()
        .is_none());
    assert!(stored.put(snapshot.clone()).await.is_err());
    drop(world);
    drop(knowledge);
    let loaded = stored
        .get(&tenant, snapshot.snapshot_id)
        .await
        .unwrap()
        .unwrap();
    assert!(loaded.verify().unwrap());
    assert_eq!(render_context(&loaded.capture).unwrap(), loaded.outcome);
    let mut tampered = loaded;
    tampered.capture.chunks[0].text = "changed".into();
    assert!(!tampered.verify().unwrap());
}
