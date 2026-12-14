mod auth;
mod model_evidence;
mod models;
mod research_catalog;
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    middleware,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use std::{env, sync::Arc};
use swp_assurance::{
    digest_json, reasoning_record, AssuranceGate, ClaimRecord, DecisionEnvelope,
    DecisionRepository, EvidenceRef, EvidenceSupport, HumanAction, MemoryDecisionRepository,
    ReproducibilityLevel, SoftwareRef, ToolRecord,
};
use swp_confidence::{Calibrator, ConfidenceInput, EvidenceAwareCalibrator};
use swp_context_agent::{
    capture_entity_context, render_context, ContextCapture, ContextRequest, ContextSnapshot,
    ContextSnapshotRepository, MemoryContextSnapshotRepository,
};
use swp_core_types::{EntityId, SourceId, TenantId};
use swp_geodsl::Bbox;
use swp_ingestion::{ingest_geojson, MemorySourceRegistry, SourceRecord, SourceRegistry};
use swp_knowledge::{
    prepare_text_document, ChunkingPolicy, EvidenceLink, KnowledgeRepository,
    MemoryKnowledgeRepository, TextDocumentInput,
};
use swp_map_agent::{MapAgent, MapAgentError};
use swp_persistence_postgres::{
    PostgresContextSnapshotRepository, PostgresDecisionRepository, PostgresKnowledgeRepository,
    PostgresWorldRepository,
};
use swp_policy::{PolicyEffect, PolicySet};
use swp_replay::{replay, RecordingWorld};
use swp_retrieval::{rank, route_query, uuid_like::Key};
use swp_voice::{intent_from_transcript, Transcript, DEFAULT_CONFIDENCE_THRESHOLD};
use swp_world_state::{MemoryWorldRepository, WorldRepository};
use uuid::Uuid;

type StorageRepositories = (
    Arc<dyn WorldRepository>,
    Arc<dyn SourceRegistry>,
    Arc<dyn KnowledgeRepository>,
    Arc<dyn DecisionRepository>,
    Arc<dyn ContextSnapshotRepository>,
    Option<sqlx::PgPool>,
);

#[derive(Clone)]
struct AppState {
    models: Option<models::ModelGateway>,
    model_evidence: Option<model_evidence::EvidenceStore>,
    research_catalogue: Option<research_catalog::ResearchCatalogue>,
    world: Arc<dyn WorldRepository>,
    registry: Arc<dyn SourceRegistry>,
    knowledge: Arc<dyn KnowledgeRepository>,
    map_agent: Arc<MapAgent>,
    assurance_gate: Arc<AssuranceGate>,
    calibrator: EvidenceAwareCalibrator,
    decisions: Arc<dyn DecisionRepository>,
    replay_budget: Arc<tokio::sync::Semaphore>,
    context_snapshots: Arc<dyn ContextSnapshotRepository>,
}

#[derive(Deserialize)]
struct TimeQuery {
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct SourceRequest {
    id: String,
    name: String,
    kind: String,
    classification: String,
}

#[derive(Deserialize)]
struct IngestRequest {
    source_id: String,
    observed_at: DateTime<Utc>,
    data: Value,
}

#[derive(Deserialize)]
struct DocumentRequest {
    source_id: String,
    title: String,
    media_type: String,
    classification: String,
    text: String,
    #[serde(default)]
    metadata: Value,
    #[serde(default)]
    entity_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    top_k: Option<usize>,
}

#[derive(Deserialize)]
struct ContextQuery {
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
    q: Option<String>,
    top_k: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GeoCommandRequest {
    text: String,
    selected_bbox: Option<Bbox>,
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
    #[serde(default)]
    confirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context_snapshot: Option<ContextAttachment>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ContextAttachment {
    snapshot_id: Uuid,
    digest: String,
}

#[derive(Deserialize)]
struct VoiceIntentRequest {
    transcript: String,
    confidence: f32,
    selected_bbox: Option<Bbox>,
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
}

fn tenant(headers: &HeaderMap) -> Result<TenantId, (StatusCode, String)> {
    headers
        .get("x-swp-tenant")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.trim().is_empty())
        .map(|v| TenantId(v.into()))
        .ok_or((StatusCode::BAD_REQUEST, "missing x-swp-tenant".into()))
}

fn internal<E: std::fmt::Display>(_e: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
}

fn confirmed_actor(
    headers: &HeaderMap,
    confirmed: bool,
) -> Result<Option<String>, (StatusCode, String)> {
    if !confirmed {
        return Ok(None);
    }
    headers
        .get("x-swp-actor")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.trim().is_empty())
        .map(|v| Some(v.to_string()))
        .ok_or((
            StatusCode::BAD_REQUEST,
            "x-swp-actor is required when confirmed=true".into(),
        ))
}

fn preflight_http(report: &swp_assurance::PreflightReport) -> Result<(), (StatusCode, String)> {
    if report.allowed {
        return Ok(());
    }
    if report.policy.decision == PolicyEffect::Deny {
        return Err((
            StatusCode::FORBIDDEN,
            "action denied by assurance policy".into(),
        ));
    }
    if report.policy.decision == PolicyEffect::RequireHuman {
        return Err((
            StatusCode::PRECONDITION_REQUIRED,
            "human confirmation required by assurance policy".into(),
        ));
    }
    Err((
        StatusCode::UNPROCESSABLE_ENTITY,
        "deterministic verification gate did not pass".into(),
    ))
}

fn map_agent_error(e: MapAgentError) -> (StatusCode, String) {
    use swp_agent_runtime::AuthorizationError;
    match &e {
        MapAgentError::Authorization(AuthorizationError::CapabilityDenied(_))
        | MapAgentError::Authorization(AuthorizationError::ToolNotAllowed(_)) => {
            (StatusCode::FORBIDDEN, e.to_string())
        }
        MapAgentError::Authorization(AuthorizationError::ConfirmationRequired) => {
            (StatusCode::PRECONDITION_REQUIRED, e.to_string())
        }
        MapAgentError::Authorization(AuthorizationError::StepBudgetExceeded) => {
            (StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
        }
        MapAgentError::Timeout => (StatusCode::REQUEST_TIMEOUT, e.to_string()),
        MapAgentError::Tool(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "geo execution failed".into(),
        ),
        _ => (
            StatusCode::BAD_REQUEST,
            "invalid or unsupported geo request".into(),
        ),
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let auth = Arc::new(
        auth::AuthConfig::from_env().expect("valid authentication configuration required"),
    );
    let backend = env::var("SWP_STORAGE_BACKEND")
        .expect("explicit storage backend required (memory or postgres)");
    assert!(
        matches!(backend.as_str(), "postgres" | "memory"),
        "invalid storage backend"
    );
    let (world, registry, knowledge, decisions, context_snapshots, catalogue_pool): StorageRepositories =
        if backend == "postgres" {
            let url = env::var("DATABASE_URL").expect("DATABASE_URL required");
            let pool = PgPoolOptions::new()
                .max_connections(10)
                .connect(&url)
                .await
                .expect("postgres connect");
            match env::var("SWP_REQUIRE_SCOPED_WORLD_DB").as_deref() {
                Ok("true") => {
                    let allowed: bool = sqlx::query_scalar("SELECT public.swp_world_runtime_identity($1)")
                        .bind(auth.scope())
                        .fetch_one(&pool)
                        .await
                        .expect("world runtime identity denied");
                    assert!(allowed, "world runtime identity denied");
                }
                Ok("false") | Err(env::VarError::NotPresent) => {}
                _ => panic!("invalid scoped world database flag"),
            }
            let pg_world = PostgresWorldRepository::new(pool.clone());
            let pg_knowledge = PostgresKnowledgeRepository::new(pool.clone());
            // Fail at startup rather than silently accepting a pre-v0.6 schema.
            sqlx::query("SELECT sealed_bytes FROM decision_envelopes LIMIT 0")
                .execute(&pool)
                .await
                .expect("apply migration 0005_replay_context.sql");
            sqlx::query("SELECT sealed_bytes FROM context_snapshots LIMIT 0")
                .execute(&pool)
                .await
                .expect("apply migration 0005_replay_context.sql");
            let pg_decisions = PostgresDecisionRepository::new(pool.clone());
            let pg_snapshots = PostgresContextSnapshotRepository::new(pool.clone());
            (
                Arc::new(pg_world.clone()),
                Arc::new(pg_world),
                Arc::new(pg_knowledge),
                Arc::new(pg_decisions),
                Arc::new(pg_snapshots),
                Some(pool),
            )
        } else {
            (
                Arc::new(MemoryWorldRepository::default()),
                Arc::new(MemorySourceRegistry::default()),
                Arc::new(MemoryKnowledgeRepository::default()),
                Arc::new(MemoryDecisionRepository::default()),
                Arc::new(MemoryContextSnapshotRepository::default()),
                None,
            )
        };

    let assurance_gate = if let Ok(path) = env::var("SWP_POLICY_FILE") {
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read SWP_POLICY_FILE {path}: {e}"));
        let policy = PolicySet::from_json(&raw)
            .unwrap_or_else(|e| panic!("invalid assurance policy {path}: {e}"));
        AssuranceGate::from_policy(policy)
    } else {
        AssuranceGate::default()
    };

    let models =
        models::ModelGateway::from_env().expect("valid optional model worker configuration");
    let model_evidence = model_evidence::EvidenceStore::from_env(
        auth.scope(),
        catalogue_pool.is_some(),
        models.is_some(),
    )
    .await
    .expect("valid optional model evidence configuration");
    let research_catalogue =
        research_catalog::ResearchCatalogue::from_configuration(auth.scope(), catalogue_pool)
            .await
            .expect("valid optional research catalogue configuration");
    let app = Router::new()
        .route(
            "/healthz",
            get(|| async { Json(json!({"status":"ok","version":env!("CARGO_PKG_VERSION")})) }),
        )
        .route("/api/v1/models/registry", get(models::registry))
        .route(
            "/api/v1/research/catalog",
            get(research_catalog::get_catalogue),
        )
        .route(
            "/api/v1/research/registry",
            get(research_catalog::get_registry),
        )
        .route("/api/v1/models/infer", post(models::infer))
        .route(
            "/api/v1/models/captures/{id}/evidence",
            post(model_evidence::link),
        )
        .route(
            "/api/v1/world/entities/{id}/model-evidence",
            get(model_evidence::list),
        )
        .route("/api/v1/models/captures/{id}/replay", post(models::replay))
        .route(
            "/api/v1/models/captures/{id}/evaluate",
            post(models::evaluate),
        )
        .route("/api/v1/sources", post(register_source))
        .route("/api/v1/ingest/geojson", post(ingest))
        .route("/api/v1/world/snapshot", get(snapshot))
        .route("/api/v1/world/entities/{id}", get(entity_at))
        .route("/api/v1/knowledge/documents", post(put_document))
        .route("/api/v1/knowledge/search", get(search))
        .route("/api/v1/context/entities/{id}", get(context))
        .route(
            "/api/v1/time-machine/entities/{id}/capture",
            post(capture_context),
        )
        .route(
            "/api/v1/time-machine/snapshots/{id}",
            get(context_snapshot_get),
        )
        .route(
            "/api/v1/time-machine/snapshots/{id}/replay",
            post(context_snapshot_replay),
        )
        .route("/api/v1/geo/compile", post(geo_compile))
        .route("/api/v1/geo/preview", post(geo_preview))
        .route("/api/v1/geo/execute", post(geo_execute))
        .route("/api/v1/assurance/evaluate", post(assurance_evaluate))
        .route("/api/v1/decisions/{id}", get(decision_get))
        .route("/api/v1/decisions/{id}/reasoning", get(decision_reasoning))
        .route("/api/v1/decisions/{id}/replay", post(decision_replay))
        .route("/api/v1/decisions/{id}/compare", post(decision_compare))
        .route("/api/v1/voice/intent", post(voice_intent))
        .with_state(AppState {
            models,
            model_evidence,
            research_catalogue,
            world,
            registry,
            knowledge,
            map_agent: Arc::new(MapAgent::default()),
            assurance_gate: Arc::new(assurance_gate),
            calibrator: EvidenceAwareCalibrator::default(),
            decisions,
            replay_budget: Arc::new(tokio::sync::Semaphore::new(4)),
            context_snapshots,
        })
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(auth, auth::enforce));

    let listener = tokio::net::TcpListener::bind(
        env::var("SWP_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into()),
    )
    .await
    .expect("bind API socket");
    axum::serve(listener, app).await.expect("serve API");
}

async fn register_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SourceRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if !auth::valid_id(&req.id)
        || req.name.trim().is_empty()
        || req.name.len() > 200
        || req.kind.len() > 80
        || !matches!(
            req.classification.as_str(),
            "public" | "internal" | "restricted"
        )
    {
        return Err((StatusCode::BAD_REQUEST, "invalid source metadata".into()));
    }
    let source = SourceRecord {
        id: SourceId(req.id),
        tenant_id: tenant(&headers)?,
        name: req.name,
        kind: req.kind,
        classification: req.classification,
    };
    state
        .registry
        .put_source(source.clone())
        .await
        .map_err(|_| {
            (
                StatusCode::CONFLICT,
                "source registration failed or metadata conflicts".into(),
            )
        })?;
    Ok(Json(json!({"source":source,"status":"stored"})))
}

async fn ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<IngestRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    let source_id = SourceId(req.source_id);
    if !auth::valid_id(&source_id.0) || req.observed_at > Utc::now() {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid source or future observation time".into(),
        ));
    }
    let exists = state
        .registry
        .get_source(&tenant_id, &source_id)
        .await
        .map_err(internal)?
        .is_some();
    if !exists {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "source must be registered before ingestion".into(),
        ));
    }
    let raw = serde_json::to_string(&req.data).map_err(internal)?;
    let observed_at = DateTime::<Utc>::from_timestamp_micros(req.observed_at.timestamp_micros())
        .ok_or((StatusCode::BAD_REQUEST, "invalid observation time".into()))?;
    let system_at = DateTime::<Utc>::from_timestamp_micros(Utc::now().timestamp_micros())
        .expect("current timestamp");
    let ids = ingest_geojson(
        &*state.world,
        tenant_id.clone(),
        source_id,
        observed_at,
        system_at,
        &raw,
    )
    .await
    .map_err(|e| match &e {
        swp_ingestion::IngestionError::World(swp_world_state::WorldError::Repository(_)) => {
            internal(&e)
        }
        _ => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid observation or unsupported history update".into(),
        ),
    })?;
    Ok(Json(json!({"entity_ids":ids})))
}

async fn snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<TimeQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let rows = state
        .world
        .snapshot_at(&tenant(&headers)?, q.valid_at, q.known_at)
        .await
        .map_err(internal)?;
    Ok(Json(
        json!({"valid_at":q.valid_at,"known_at":q.known_at,"entities":rows}),
    ))
}

async fn entity_at(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<TimeQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let row = state
        .world
        .entity_at(&tenant(&headers)?, &EntityId(id), q.valid_at, q.known_at)
        .await
        .map_err(internal)?;
    Ok(Json(json!({"entity":row})))
}

async fn put_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<DocumentRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    let source_id = SourceId(req.source_id);
    let source = state
        .registry
        .get_source(&tenant_id, &source_id)
        .await
        .map_err(internal)?
        .ok_or((
            StatusCode::UNPROCESSABLE_ENTITY,
            "source must be registered before document ingestion".into(),
        ))?;
    if req.classification != source.classification
        || req.entity_ids.len() > 100
        || req.title.len() > 200
        || req.text.len() > 512_000
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid document metadata or classification mismatch".into(),
        ));
    }
    for id in &req.entity_ids {
        if state
            .world
            .entity_at(&tenant_id, &EntityId(*id), Utc::now(), Utc::now())
            .await
            .map_err(internal)?
            .is_none()
        {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "unknown entity in this cell".into(),
            ));
        }
    }
    let prepared = prepare_text_document(
        TextDocumentInput {
            tenant: tenant_id.clone(),
            source: source_id,
            title: req.title,
            media_type: req.media_type,
            classification: req.classification,
            text: &req.text,
            metadata: req.metadata,
            now: Utc::now(),
        },
        &ChunkingPolicy::default(),
    )
    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;

    let document_id = prepared.document.document_id;
    let sha256 = prepared.document.sha256.clone();
    let chunk_count = prepared.chunks.len();
    let edge_count = prepared.edges.len();
    let first_chunk_id = prepared.chunks.first().map(|c| c.chunk_id);
    state
        .knowledge
        .put_document(prepared.document, prepared.chunks, prepared.edges)
        .await
        .map_err(internal)?;
    let linked_entities = req.entity_ids.len();
    if let Some(chunk_id) = first_chunk_id {
        for entity_id in req.entity_ids {
            state
                .knowledge
                .link_evidence(EvidenceLink {
                    evidence_id: Uuid::new_v4(),
                    tenant_id: tenant_id.clone(),
                    entity_id: EntityId(entity_id),
                    document_id,
                    chunk_id,
                    relation: "documents".into(),
                    confidence: 0.5,
                    linked_at: Utc::now(),
                })
                .await
                .map_err(internal)?;
        }
    }
    Ok(Json(
        json!({"document_id":document_id,"sha256":sha256,"chunks":chunk_count,"edges":edge_count,"linked_entities":linked_entities}),
    ))
}

async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    if q.q.trim().is_empty() || q.q.len() > 512 {
        return Err((StatusCode::BAD_REQUEST, "invalid search query".into()));
    }
    let chunks = state
        .knowledge
        .all_chunks(&tenant_id)
        .await
        .map_err(internal)?;
    let terms =
        q.q.split_whitespace()
            .map(|x| x.to_lowercase())
            .collect::<Vec<_>>();
    let edges = state
        .knowledge
        .edges_for_terms(&tenant_id, &terms)
        .await
        .map_err(internal)?;
    let semantic = std::collections::HashMap::<Key, f32>::new();
    let rows = rank(
        &q.q,
        chunks,
        &edges,
        &semantic,
        q.top_k.unwrap_or(8).min(50),
    );
    Ok(Json(json!({"route":route_query(&q.q),"results":rows})))
}

async fn capture_with_model_evidence(
    state: &AppState,
    request: ContextRequest<'_>,
) -> Result<Option<ContextCapture>, String> {
    let Some(mut capture) =
        capture_entity_context(&*state.world, &*state.knowledge, request).await?
    else {
        return Ok(None);
    };
    if let Some(store) = &state.model_evidence {
        capture.model_evidence = store.capture_context(&capture).await?;
    }
    // Validate all associations before returning or sealing a snapshot.
    render_context(&capture)?;
    Ok(Some(capture))
}

async fn context(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ContextQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    if q.known_at > Utc::now() {
        return Err((StatusCode::BAD_REQUEST, "future knowledge cutoff".into()));
    }
    context_read_gate(&state)?;
    let bundle = capture_with_model_evidence(
        &state,
        ContextRequest {
            tenant: &tenant_id,
            entity: &EntityId(id),
            valid_at: q.valid_at,
            known_at: q.known_at,
            question: q.q.as_deref().unwrap_or(""),
            top_k: q.top_k.unwrap_or(6).min(25),
        },
    )
    .await
    .map_err(internal)?
    .as_ref()
    .map(render_context)
    .transpose()
    .map_err(internal)?;
    Ok(Json(json!({
        "context":bundle,
        "compliance_note":"Generated context contains retrieved evidence and structured facts, not private chain-of-thought."
    })))
}

// A context capture is an explicit audit action. Ordinary GET context remains a live historical projection.
fn context_read_gate(state: &AppState) -> Result<(), (StatusCode, String)> {
    let preview = state
        .map_agent
        .compile_preview("FIND entity LIMIT 1", None, Utc::now())
        .map_err(map_agent_error)?;
    preflight_http(
        &state
            .assurance_gate
            .preflight(&preview.plan, false, "cell-read"),
    )
}
async fn capture_context(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(q): Json<ContextQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    if q.known_at > Utc::now()
        || q.q.as_ref().is_some_and(|s| s.len() > 512)
        || q.top_k.is_some_and(|n| n > 25)
    {
        return Err((StatusCode::BAD_REQUEST, "invalid context parameters".into()));
    }
    let _permit = state.replay_budget.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "capture capacity reached".into(),
        )
    })?;
    context_read_gate(&state)?;
    let capture = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        capture_with_model_evidence(
            &state,
            ContextRequest {
                tenant: &tenant_id,
                entity: &EntityId(id),
                valid_at: q.valid_at,
                known_at: q.known_at,
                question: q.q.as_deref().unwrap_or(""),
                top_k: q.top_k.unwrap_or(6),
            },
        ),
    )
    .await
    .map_err(|_| {
        (
            StatusCode::REQUEST_TIMEOUT,
            "context capture timed out".into(),
        )
    })?
    .map_err(internal)?
    .ok_or((
        StatusCode::NOT_FOUND,
        "entity not found at selected times".into(),
    ))?;
    let snapshot = ContextSnapshot::new(capture).map_err(internal)?;
    let response = context_snapshot_projection(&snapshot);
    state
        .context_snapshots
        .put(snapshot)
        .await
        .map_err(internal)?;
    Ok(Json(response))
}
fn context_snapshot_projection(s: &ContextSnapshot) -> Value {
    json!({"snapshot_id":s.snapshot_id,"digest":s.digest,"created_at":s.created_at,"engine_version":s.engine_version,"valid_at":s.capture.valid_at,"known_at":s.capture.known_at,"document_count":s.capture.documents.len(),"chunk_count":s.capture.chunks.len(),"model_evidence_count":s.capture.model_evidence.len(),"context":s.outcome,"scope":"selected_entity_documentary_context","note":"Historical context and source references, not verified technical guidance. Digest refers to complete stored capture."})
}
async fn context_snapshot_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let t = tenant(&headers)?;
    context_read_gate(&state)?;
    let _permit = state.replay_budget.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "snapshot capacity reached".into(),
        )
    })?;
    let snapshot = state
        .context_snapshots
        .get(&t, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "snapshot not found".into()))?;
    Ok(Json(context_snapshot_projection(&snapshot)))
}
async fn context_snapshot_replay(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let t = tenant(&headers)?;
    context_read_gate(&state)?;
    let _permit = state.replay_budget.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "replay capacity reached".into(),
        )
    })?;
    let s = state
        .context_snapshots
        .get(&t, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "snapshot not found".into()))?;
    let actual = render_context(&s.capture).map_err(internal)?;
    let expected = serde_json::to_value(&s.outcome).map_err(internal)?;
    let actual = serde_json::to_value(actual).map_err(internal)?;
    let (differences, differences_truncated) = swp_replay::semantic_diff(&expected, &actual);
    Ok(Json(
        json!({"snapshot_id":id,"matched":expected==actual,"differences":differences,"differences_truncated":differences_truncated,"scope":"captured_documentary_context_current_engine","engine_version":env!("CARGO_PKG_VERSION"),"digest":s.digest}),
    ))
}

async fn geo_compile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GeoCommandRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let _tenant = tenant(&headers)?;
    let preview = state
        .map_agent
        .compile_preview(&req.text, req.selected_bbox, req.valid_at)
        .map_err(map_agent_error)?;
    Ok(Json(json!({
        "canonical_dsl": preview.canonical_dsl,
        "ast": preview.query,
        "risk": preview.plan.risk,
        "confirmation_required": preview.plan.confirmation_required,
        "known_at": req.known_at
    })))
}

async fn geo_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GeoCommandRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let _tenant = tenant(&headers)?;
    let preview = state
        .map_agent
        .compile_preview(&req.text, req.selected_bbox, req.valid_at)
        .map_err(map_agent_error)?;
    Ok(Json(json!({"preview":preview,"will_execute":false})))
}

async fn assurance_evaluate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GeoCommandRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let _tenant_id = tenant(&headers)?;
    let preview = state
        .map_agent
        .compile_preview(&req.text, req.selected_bbox, req.valid_at)
        .map_err(map_agent_error)?;
    let preflight = state
        .assurance_gate
        .preflight(&preview.plan, false, "cell-read");
    Ok(Json(
        json!({"canonical_dsl":preview.canonical_dsl,"plan":preview.plan,"preflight":preflight,"will_execute":false}),
    ))
}

async fn decision_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    let envelope = state
        .decisions
        .get(&tenant_id, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "decision not found".into()))?;
    // The full read capture may include rows excluded from the result. Do not
    // return those rows in the normal audit projection.
    let mut projection = serde_json::to_value(&envelope).map_err(internal)?;
    if let Some(fields) = projection.as_object_mut() {
        fields.remove("replay_trace");
    }
    Ok(Json(
        json!({"decision":projection,"replay_available":envelope.replay_trace.is_some(),"projection_note":"digest refers to the full immutable stored envelope, not this projection"}),
    ))
}

async fn decision_reasoning(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    let envelope = state
        .decisions
        .get(&tenant_id, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "decision not found".into()))?;
    Ok(Json(json!({"reasoning":reasoning_record(&envelope)})))
}

/// Resolve an explicitly pinned, immutable context snapshot. It must concern a
/// revision returned by the query at the identical two clocks. It never grants
/// permission, supports a claim, or contributes to the confidence calculation.
async fn attached_context(
    state: &AppState,
    tenant: &TenantId,
    attachment: &ContextAttachment,
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
    outcome: &Value,
) -> Result<ContextSnapshot, (StatusCode, String)> {
    let bad = || {
        (
            StatusCode::CONFLICT,
            "context attachment mismatch".to_owned(),
        )
    };
    let snapshot = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        state.context_snapshots.get(tenant, attachment.snapshot_id),
    )
    .await
    .map_err(|_| {
        (
            StatusCode::REQUEST_TIMEOUT,
            "context attachment timed out".into(),
        )
    })?
    .map_err(internal)?
    .ok_or((StatusCode::NOT_FOUND, "context snapshot not found".into()))?;
    let entity = snapshot.capture.entity.entity_id.0.to_string();
    let revision = snapshot.capture.entity.revision_id.to_string();
    if snapshot.digest != attachment.digest
        || snapshot.snapshot_id != attachment.snapshot_id
        || snapshot.tenant() != tenant
        || snapshot.capture.valid_at != valid_at
        || snapshot.capture.known_at != known_at
        || !snapshot.verify().map_err(internal)?
        || render_context(&snapshot.capture).map_err(internal)? != snapshot.outcome
        || !outcome["features"].as_array().is_some_and(|features| {
            features
                .iter()
                .any(|f| f["entity_id"] == entity && f["revision_id"] == revision)
        })
    {
        return Err(bad());
    }
    Ok(snapshot)
}

async fn decision_replay(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    let _permit = state.replay_budget.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "replay capacity reached".into(),
        )
    })?;
    let envelope = state
        .decisions
        .get(&tenant_id, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "decision not found".into()))?;
    if !envelope.verify_digest().map_err(internal)? {
        return Err((StatusCode::CONFLICT, "decision integrity failure".into()));
    }
    let trace = envelope.replay_trace.as_ref().ok_or((
        StatusCode::CONFLICT,
        "legacy decision has no captured reads (R1 or historical level)".into(),
    ))?;
    // Never use historical confirmation as a grant of present permissions.
    if envelope.plan.risk >= swp_agent_runtime::RiskClass::Export {
        return Err((StatusCode::FORBIDDEN, "sensitive replay disabled".into()));
    }
    preflight_http(
        &state
            .assurance_gate
            .preflight(&envelope.plan, false, "cell-read"),
    )?;
    let context_verified = if let Some(value) = envelope.request.get("context_snapshot") {
        let attachment: ContextAttachment =
            serde_json::from_value(value.clone()).map_err(internal)?;
        let snapshot = attached_context(
            &state,
            &tenant_id,
            &attachment,
            envelope.valid_at,
            envelope.known_at,
            &envelope.outcome,
        )
        .await?;
        if snapshot.created_at > envelope.created_at {
            return Err((
                StatusCode::CONFLICT,
                "context attachment created after decision".into(),
            ));
        }
        true
    } else {
        false
    };
    let report = replay(trace, &tenant_id, &envelope.outcome)
        .await
        .map_err(|_| {
            (
                StatusCode::CONFLICT,
                "replay failed: invalid trace or engine divergence".into(),
            )
        })?;
    Ok(Json(
        json!({"decision_id":id,"report":report,"capture_level":"r2","replay_engine":env!("CARGO_PKG_VERSION"),"original_envelope_digest":envelope.envelope_digest,"context_attachment_verified":context_verified,"original_result":if report.matched {Some(envelope.outcome)} else {None},"note":"Current deterministic geo engine; no live WorldRepository reads. No model or binary-environment replay. Original decision remains immutable."}),
    ))
}

#[derive(Deserialize)]
struct DecisionCompareRequest {
    other_decision_id: Uuid,
}
async fn decision_compare(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<DecisionCompareRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let t = tenant(&headers)?;
    let _permit = state.replay_budget.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "comparison capacity reached".into(),
        )
    })?;
    let a = state
        .decisions
        .get(&t, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "decision not found".into()))?;
    let b = state
        .decisions
        .get(&t, req.other_decision_id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "decision not found".into()))?;
    for envelope in [&a, &b] {
        if !envelope.verify_digest().map_err(internal)?
            || envelope.request_kind != "geo.execute"
            || envelope.plan.risk >= swp_agent_runtime::RiskClass::Export
        {
            return Err((
                StatusCode::CONFLICT,
                "unsupported or invalid decision".into(),
            ));
        }
        preflight_http(
            &state
                .assurance_gate
                .preflight(&envelope.plan, false, "cell-read"),
        )?;
    }
    let (differences, differences_truncated) = swp_replay::semantic_diff(&a.outcome, &b.outcome);
    Ok(Json(
        json!({"equal":a.outcome==b.outcome,"differences":differences,"differences_truncated":differences_truncated,"left":{"decision_id":a.decision_id,"valid_at":a.valid_at,"known_at":a.known_at,"envelope_digest":a.envelope_digest,"request_digest":a.request_digest},"right":{"decision_id":b.decision_id,"valid_at":b.valid_at,"known_at":b.known_at,"envelope_digest":b.envelope_digest,"request_digest":b.request_digest},"scope":"stored_geo_results_not_causal_simulation"}),
    ))
}

async fn geo_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GeoCommandRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tenant_id = tenant(&headers)?;
    if req.known_at > Utc::now() {
        return Err((
            StatusCode::BAD_REQUEST,
            "known_at must not be in the future".into(),
        ));
    }
    let _permit = state.replay_budget.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "capture capacity reached".into(),
        )
    })?;
    let actor = confirmed_actor(&headers, req.confirmed)?;
    let preview = state
        .map_agent
        .compile_preview(&req.text, req.selected_bbox, req.valid_at)
        .map_err(map_agent_error)?;

    if preview.plan.risk >= swp_agent_runtime::RiskClass::Export {
        return Err((
            StatusCode::FORBIDDEN,
            "sensitive actions disabled until server-bound approvals are implemented".into(),
        ));
    }
    let preflight = state
        .assurance_gate
        .preflight(&preview.plan, req.confirmed, "cell-read");
    preflight_http(&preflight)?;

    let request_value = serde_json::to_value(&req).map_err(internal)?;
    let request_digest = digest_json(&request_value).map_err(internal)?;
    let recorder = RecordingWorld::new(&*state.world, tenant_id.clone());
    let result = state
        .map_agent
        .execute(
            &recorder,
            &tenant_id,
            &preview,
            req.valid_at,
            req.known_at,
            req.confirmed,
        )
        .await
        .map_err(map_agent_error)?;
    let trace = recorder
        .finish(preview.clone(), req.valid_at, req.known_at, req.confirmed)
        .map_err(|_| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "capture incomplete or exceeds replay budget".into(),
            )
        })?;
    let outcome = serde_json::to_value(&result).map_err(internal)?;
    let result_digest = digest_json(&outcome).map_err(internal)?;

    let evidence_count = result.features.len();
    let raw_probability = if evidence_count == 0 {
        0.0
    } else {
        result.features.iter().map(|f| f.confidence).sum::<f32>() / evidence_count as f32
    };
    let mut confidence = state
        .calibrator
        .calibrate(&ConfidenceInput {
            raw_probability,
            evidence_count,
            source_agreement: 0.0,
            ood_score: 1.0,
        })
        .map_err(internal)?;
    confidence.ood_risk = "unknown".into();
    confidence.calibrated_confidence = 0.0;
    confidence.interval = swp_confidence::ConfidenceInterval {
        lower: 0.0,
        upper: 1.0,
    };
    confidence.evidence_quality = "unvalidated".into();
    confidence.abstain = true;
    confidence.calibration_method = "unvalidated-heuristic-not-calibrated".into();
    confidence
        .reasons
        .push("No empirical calibration or OOD detector available; raw observations only".into());
    let postflight =
        state
            .assurance_gate
            .postflight(&preview.plan, req.confirmed, evidence_count, &confidence);

    let mut evidence = vec![EvidenceRef {
        evidence_id: format!("tool-output:{}", result_digest),
        kind: "tool_output".into(),
        reference: result_digest.clone(),
        support: EvidenceSupport::Supports,
        confidence: 1.0,
    }];
    evidence.extend(result.features.iter().map(|feature| EvidenceRef {
        evidence_id: format!("world-revision:{}", feature.revision_id),
        kind: "world_revision".into(),
        reference: feature.revision_id.to_string(),
        support: EvidenceSupport::Supports,
        confidence: feature.confidence,
    }));
    let evidence_ids = evidence
        .iter()
        .map(|e| e.evidence_id.clone())
        .collect::<Vec<_>>();
    if let Some(attachment) = &req.context_snapshot {
        let snapshot = attached_context(
            &state,
            &tenant_id,
            attachment,
            req.valid_at,
            req.known_at,
            &outcome,
        )
        .await?;
        evidence.push(EvidenceRef {
            evidence_id: format!("context-snapshot:{}", snapshot.snapshot_id),
            kind: "sealed_context_snapshot".into(),
            reference: format!("{}:{}", snapshot.snapshot_id, snapshot.digest),
            support: EvidenceSupport::Context,
            confidence: 0.0,
        });
    }
    let tools = vec![ToolRecord {
        tool_id: "geo.execute.aggregate".into(),
        input_digest: request_digest.clone(),
        output_digest: result_digest.clone(),
        status: "completed".into(),
    }];
    let human_actions = actor
        .into_iter()
        .map(|actor| HumanAction {
            actor,
            action: "operator acknowledged read-only request (not a high-risk approval)".into(),
            at: Utc::now(),
        })
        .collect();
    let decision_id = Uuid::new_v4();
    let envelope = DecisionEnvelope {
        decision_id,
        tenant_id: tenant_id.clone(),
        created_at: Utc::now(),
        request_kind: "geo.execute".into(),
        request_digest,
        request: request_value,
        valid_at: req.valid_at,
        known_at: req.known_at,
        plan: preview.plan.clone(),
        risk: preview.plan.risk,
        evidence,
        claims: vec![ClaimRecord {
            claim_id: "geo-result".into(),
            text: format!("Geo query returned {} matching entities", evidence_count),
            evidence_ids,
        }],
        tools,
        policy: preflight.policy.clone(),
        verifications: vec![preflight.verification.clone(), postflight.clone()],
        confidence: confidence.clone(),
        outcome: outcome.clone(),
        human_actions,
        software: vec![SoftwareRef {
            component: "swp-api".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            digest: None,
        }],
        reproducibility: ReproducibilityLevel::R2,
        replay_trace: Some(trace),
        envelope_digest: String::new(),
    }
    .seal()
    .map_err(internal)?;
    state
        .decisions
        .put(envelope.clone())
        .await
        .map_err(internal)?;

    if postflight.status == swp_verification::VerificationStatus::Fail {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "postflight rejected; audit record retained".into(),
        ));
    }
    Ok(Json(json!({
        "result_status":"raw_unverified_observations", "decision_id":decision_id, "canonical_dsl":preview.canonical_dsl, "plan":preview.plan, "result":result,
        "assurance":{"policy":preflight.policy,"preflight":preflight.verification,"postflight":postflight,"confidence":confidence,"reproducibility":"r2","result_status":"raw_unverified_observations"},
        "envelope_digest":envelope.envelope_digest
    })))
}

async fn voice_intent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<VoiceIntentRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let _tenant = tenant(&headers)?;
    // The transcript and its confidence are supplied by the caller, not an attested ASR.
    let intent = intent_from_transcript(
        Transcript {
            text: req.transcript,
            confidence: req.confidence,
        },
        DEFAULT_CONFIDENCE_THRESHOLD,
    )
    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let preview = state
        .map_agent
        .compile_preview(&intent.transcript, req.selected_bbox, req.valid_at)
        .map_err(map_agent_error)?;
    let execution_allowed_without_confirmation = false;
    Ok(Json(json!({
        "voice_intent":intent,
        "canonical_dsl":preview.canonical_dsl,
        "plan":preview.plan,
        "known_at":req.known_at,
        "execution_allowed_without_confirmation": execution_allowed_without_confirmation
    })))
}
