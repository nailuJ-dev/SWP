use chrono::{Duration, TimeZone, Utc};
use serde_json::json;
use sqlx::PgPool;
use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId, TenantId};
use swp_ingestion::{SourceRecord, SourceRegistry};
use swp_persistence_postgres::PostgresWorldRepository;
use swp_world_state::{Point, WorldEntityRevision, WorldRepository};
use uuid::Uuid;

#[tokio::test]
async fn revision_insert_preserves_both_clocks_and_tenant_scope() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("PostGIS fixture not configured; integration test not executed");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let repo = PostgresWorldRepository::new(pool);
    let tenant = TenantId(format!("world-test-{}", Uuid::new_v4()));
    let entity = EntityId(Uuid::new_v4());
    repo.put_source(SourceRecord {
        id: SourceId("fixture".into()),
        tenant_id: tenant.clone(),
        name: "PostGIS fixture".into(),
        kind: "sensor".into(),
        classification: "internal".into(),
    })
    .await
    .unwrap();
    let t = Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap();
    let observed = t + Duration::days(1);
    let known = t + Duration::days(2);
    let first = WorldEntityRevision {
        revision_id: Uuid::new_v4(),
        tenant_id: tenant.clone(),
        entity_id: entity.clone(),
        entity_type: "pump".into(),
        point: Point { lon: 1.0, lat: 2.0 },
        attributes: json!({"status": "operational"}),
        epistemic_status: EpistemicStatus::Observed,
        confidence: 1.0,
        source_id: SourceId("fixture".into()),
        temporal: BitemporalWindow {
            valid_from: t,
            valid_to: None,
            system_from: observed,
            system_to: None,
        },
    };
    repo.upsert_entity_revision(first.clone()).await.unwrap();
    assert_eq!(
        repo.entity_at(&tenant, &entity, t, observed).await.unwrap(),
        Some(first.clone())
    );
    let mut second = first.clone();
    second.revision_id = Uuid::new_v4();
    second.attributes = json!({"status": "degraded"});
    second.temporal.valid_from = observed;
    second.temporal.system_from = known;
    repo.upsert_entity_revision(second.clone()).await.unwrap();
    assert_eq!(
        repo.entity_at(&tenant, &entity, observed, known)
            .await
            .unwrap(),
        Some(second)
    );
    let previous = repo
        .entity_at(&tenant, &entity, t, known)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(previous.attributes, first.attributes);
    assert_eq!(previous.temporal.valid_to, Some(observed));
    assert_eq!(previous.temporal.system_from, known);
    let historic = repo
        .entity_at(&tenant, &entity, observed, observed)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(historic.revision_id, first.revision_id);
    assert_eq!(historic.temporal.system_to, Some(known));
    assert!(repo
        .entity_at(&TenantId("other-cell".into()), &entity, t, known)
        .await
        .unwrap()
        .is_none());
}
