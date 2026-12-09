use chrono::{Duration, TimeZone, Utc};
use serde_json::json;
use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId, TenantId};
use swp_map_agent::MapAgent;
use swp_replay::{replay, semantic_diff, RecordingWorld, ReplayTrace};
use swp_world_state::{MemoryWorldRepository, Point, WorldEntityRevision, WorldRepository};
use uuid::Uuid;

fn row(
    id: u128,
    revision: u128,
    tenant: &TenantId,
    status: &str,
    at: chrono::DateTime<Utc>,
) -> WorldEntityRevision {
    WorldEntityRevision {
        revision_id: Uuid::from_u128(revision),
        entity_id: EntityId(Uuid::from_u128(id)),
        tenant_id: tenant.clone(),
        entity_type: "pump".into(),
        point: Point { lon: 1.0, lat: 2.0 },
        attributes: json!({"status":status}),
        confidence: 1.0,
        source_id: SourceId("fixture".into()),
        epistemic_status: EpistemicStatus::Observed,
        temporal: BitemporalWindow {
            valid_from: at,
            valid_to: None,
            system_from: at,
            system_to: None,
        },
    }
}

#[tokio::test]
async fn replay_uses_exact_recorded_reads_not_live_database() {
    let t = Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap();
    let tenant = TenantId("cell-a".into());
    let world = MemoryWorldRepository::default();
    world
        .upsert_entity_revisions(vec![
            row(1, 11, &tenant, "degraded", t),
            row(2, 12, &tenant, "operational", t),
        ])
        .await
        .unwrap();
    let agent = MapAgent::default();
    let at = t + Duration::hours(1);
    let preview = agent
        .compile_preview(
            "FIND entity WHERE status = degraded INCLUDE history LIMIT 10",
            None,
            at,
        )
        .unwrap();
    let recorder = RecordingWorld::new(&world, tenant.clone());
    let result = agent
        .execute(&recorder, &tenant, &preview, at, at, false)
        .await
        .unwrap();
    let trace = recorder.finish(preview, at, at, false).unwrap();
    assert_eq!(trace.reads.len(), 2);
    assert_eq!(trace.reads[0].rows.len(), 2); // rejected by filter is also recorded
    let serialized = serde_json::to_string(&trace).unwrap();
    let trace: ReplayTrace = serde_json::from_str(&serialized).unwrap();
    world
        .upsert_entity_revision(row(1, 13, &tenant, "operational", at + Duration::hours(1)))
        .await
        .unwrap();
    drop(world);
    let expected = serde_json::to_value(result).unwrap();
    let report = replay(&trace, &tenant, &expected).await.unwrap();
    assert!(report.matched);
    assert_eq!(report.consumed_reads, 2);
    assert!(replay(&trace, &TenantId("cell-b".into()), &expected)
        .await
        .is_err());
    let mut missing = trace.clone();
    missing.reads.pop();
    assert!(replay(&missing, &tenant, &expected).await.is_err());
    let mut extra = trace.clone();
    extra.reads.push(extra.reads[0].clone());
    assert!(replay(&extra, &tenant, &expected).await.is_err());
    let mut wrong = trace.clone();
    wrong.reads.swap(0, 1);
    assert!(replay(&wrong, &tenant, &expected).await.is_err());
    let mut wrong_tenant = trace.clone();
    wrong_tenant.reads[0].rows[0].tenant_id = TenantId("cell-b".into());
    assert!(replay(&wrong_tenant, &tenant, &expected).await.is_err());
    let mut wrong_output = expected.clone();
    wrong_output["truncated"] = json!(true);
    let report = replay(&trace, &tenant, &wrong_output).await.unwrap();
    assert!(!report.matched);
    assert!(report.differences.iter().any(|d| d.path == "/truncated"));
}

#[tokio::test]
async fn recording_is_read_only() {
    let w = MemoryWorldRepository::default();
    let tenant = TenantId("a".into());
    let rec = RecordingWorld::new(&w, tenant.clone());
    assert!(rec
        .upsert_entity_revision(row(1, 1, &tenant, "x", Utc::now()))
        .await
        .is_err());
    assert!(rec
        .snapshot_at(&TenantId("b".into()), Utc::now(), Utc::now())
        .await
        .is_err());
}

#[test]
fn diff_is_bounded_and_json_pointer_escaped() {
    let (d, cut) = semantic_diff(&json!({"a/b~c":1}), &json!({"a/b~c":2}));
    assert!(!cut);
    assert_eq!(d[0].path, "/a~1b~0c");
    let (d, cut) = semantic_diff(&json!(vec![0; 100]), &json!(vec![1; 100]));
    assert!(cut);
    assert_eq!(d.len(), 64);
}
