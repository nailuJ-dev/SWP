//! Capture the exact read boundary of deterministic, read-only geo execution.
//! No database handle, network client, subprocess, or model is available on replay.
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, VecDeque},
    sync::Mutex,
};
use swp_core_types::{EntityId, TenantId};
use swp_map_agent::{MapAgent, MapPreview};
use swp_world_state::{
    WorldEntityRevision, WorldError, WorldEvent, WorldRelation, WorldRepository,
};
use thiserror::Error;

pub const TRACE_SCHEMA: u32 = 1;
pub const MAX_TRACE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_READS: usize = 501;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum ReadRequest {
    Snapshot {
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
    },
    History {
        entity: EntityId,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        known_at: DateTime<Utc>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedRead {
    pub request: ReadRequest,
    pub rows: Vec<WorldEntityRevision>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplayTrace {
    pub schema_version: u32,
    pub tenant: TenantId,
    pub preview: MapPreview,
    pub valid_at: DateTime<Utc>,
    pub known_at: DateTime<Utc>,
    pub confirmed: bool,
    pub reads: Vec<RecordedRead>,
}
#[derive(Debug, Error)]
pub enum ReplayError {
    #[error("invalid or unsupported replay trace")]
    InvalidTrace,
    #[error("replay trace exceeds limits")]
    Limit,
    #[error("recorded execution diverged or could not be completed")]
    Diverged,
}
fn rejected() -> WorldError {
    WorldError::Repository("replay read boundary rejected".into())
}
fn check_rows(tenant: &TenantId, request: &ReadRequest, rows: &[WorldEntityRevision]) -> bool {
    let mut ids = BTreeSet::new();
    rows.iter().all(|r| {
        if &r.tenant_id != tenant || r.validate().is_err() || !ids.insert(r.revision_id) {
            return false;
        }
        match request {
            ReadRequest::Snapshot { valid_at, known_at } => {
                r.temporal.visible_at(*valid_at, *known_at)
            }
            ReadRequest::History {
                entity,
                from,
                to,
                known_at,
            } => {
                &r.entity_id == entity
                    && r.temporal.valid_from < *to
                    && r.temporal.valid_to.is_none_or(|v| *from < v)
                    && r.temporal.system_from <= *known_at
                    && r.temporal.system_to.is_none_or(|v| *known_at < v)
            }
        }
    })
}
#[derive(Default)]
struct Capture {
    reads: Vec<RecordedRead>,
    bytes: usize,
}
pub struct RecordingWorld<'a> {
    inner: &'a dyn WorldRepository,
    tenant: TenantId,
    capture: Mutex<Capture>,
}
impl<'a> RecordingWorld<'a> {
    pub fn new(inner: &'a dyn WorldRepository, tenant: TenantId) -> Self {
        Self {
            inner,
            tenant,
            capture: Mutex::new(Capture::default()),
        }
    }
    fn scope(&self, tenant: &TenantId) -> Result<(), WorldError> {
        if tenant == &self.tenant {
            Ok(())
        } else {
            Err(rejected())
        }
    }
    fn record(
        &self,
        request: ReadRequest,
        rows: Vec<WorldEntityRevision>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        if !check_rows(&self.tenant, &request, &rows) {
            return Err(rejected());
        }
        let read = RecordedRead { request, rows };
        let len = serde_json::to_vec(&read).map_err(|_| rejected())?.len();
        let mut c = self.capture.lock().map_err(|_| rejected())?;
        if c.reads.len() >= MAX_READS || len > MAX_TRACE_BYTES.saturating_sub(c.bytes) {
            return Err(rejected());
        }
        c.bytes += len;
        let returned = read.rows.clone();
        c.reads.push(read);
        Ok(returned)
    }
    pub fn finish(
        self,
        preview: MapPreview,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
        confirmed: bool,
    ) -> Result<ReplayTrace, ReplayError> {
        let trace = ReplayTrace {
            schema_version: TRACE_SCHEMA,
            tenant: self.tenant,
            preview,
            valid_at,
            known_at,
            confirmed,
            reads: self
                .capture
                .into_inner()
                .map_err(|_| ReplayError::InvalidTrace)?
                .reads,
        };
        trace.validate()?;
        Ok(trace)
    }
}
impl ReplayTrace {
    pub fn validate(&self) -> Result<(), ReplayError> {
        if self.schema_version != TRACE_SCHEMA
            || self.reads.is_empty()
            || self.reads.len() > MAX_READS
            || !matches!(&self.reads[0].request, ReadRequest::Snapshot { .. })
            || self
                .reads
                .iter()
                .skip(1)
                .any(|r| !matches!(&r.request, ReadRequest::History { .. }))
            || self
                .reads
                .iter()
                .any(|r| !check_rows(&self.tenant, &r.request, &r.rows))
        {
            return Err(ReplayError::InvalidTrace);
        }
        if serde_json::to_vec(self)
            .map_err(|_| ReplayError::InvalidTrace)?
            .len()
            > MAX_TRACE_BYTES
        {
            return Err(ReplayError::Limit);
        }
        Ok(())
    }
}
#[async_trait]
impl WorldRepository for RecordingWorld<'_> {
    async fn snapshot_at(
        &self,
        t: &TenantId,
        v: DateTime<Utc>,
        k: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        self.scope(t)?;
        let rows = self.inner.snapshot_at(t, v, k).await?;
        self.record(
            ReadRequest::Snapshot {
                valid_at: v,
                known_at: k,
            },
            rows,
        )
    }
    async fn entity_history(
        &self,
        t: &TenantId,
        e: &EntityId,
        f: DateTime<Utc>,
        to: DateTime<Utc>,
        k: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        self.scope(t)?;
        let rows = self.inner.entity_history(t, e, f, to, k).await?;
        self.record(
            ReadRequest::History {
                entity: e.clone(),
                from: f,
                to,
                known_at: k,
            },
            rows,
        )
    }
    async fn entity_at(
        &self,
        _: &TenantId,
        _: &EntityId,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
    ) -> Result<Option<WorldEntityRevision>, WorldError> {
        Err(rejected())
    }
    async fn upsert_entity_revisions(&self, _: Vec<WorldEntityRevision>) -> Result<(), WorldError> {
        Err(rejected())
    }
    async fn append_event(&self, _: WorldEvent) -> Result<(), WorldError> {
        Err(rejected())
    }
    async fn append_relation(&self, _: WorldRelation) -> Result<(), WorldError> {
        Err(rejected())
    }
}
struct FrozenWorld {
    tenant: TenantId,
    pending: Mutex<VecDeque<RecordedRead>>,
}
impl FrozenWorld {
    fn read(
        &self,
        t: &TenantId,
        request: ReadRequest,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        if t != &self.tenant {
            return Err(rejected());
        }
        let mut pending = self.pending.lock().map_err(|_| rejected())?;
        if pending.front().is_none_or(|r| r.request != request) {
            return Err(rejected());
        }
        pending.pop_front().map(|r| r.rows).ok_or_else(rejected)
    }
}
#[async_trait]
impl WorldRepository for FrozenWorld {
    async fn snapshot_at(
        &self,
        t: &TenantId,
        v: DateTime<Utc>,
        k: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        self.read(
            t,
            ReadRequest::Snapshot {
                valid_at: v,
                known_at: k,
            },
        )
    }
    async fn entity_history(
        &self,
        t: &TenantId,
        e: &EntityId,
        f: DateTime<Utc>,
        to: DateTime<Utc>,
        k: DateTime<Utc>,
    ) -> Result<Vec<WorldEntityRevision>, WorldError> {
        self.read(
            t,
            ReadRequest::History {
                entity: e.clone(),
                from: f,
                to,
                known_at: k,
            },
        )
    }
    async fn entity_at(
        &self,
        _: &TenantId,
        _: &EntityId,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
    ) -> Result<Option<WorldEntityRevision>, WorldError> {
        Err(rejected())
    }
    async fn upsert_entity_revisions(&self, _: Vec<WorldEntityRevision>) -> Result<(), WorldError> {
        Err(rejected())
    }
    async fn append_event(&self, _: WorldEvent) -> Result<(), WorldError> {
        Err(rejected())
    }
    async fn append_relation(&self, _: WorldRelation) -> Result<(), WorldError> {
        Err(rejected())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub path: String,
    pub kind: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayReport {
    pub matched: bool,
    pub consumed_reads: usize,
    pub expected_digest: String,
    pub actual_digest: String,
    pub differences: Vec<Difference>,
    pub differences_truncated: bool,
    pub scope: String,
}
fn digest(value: &Value) -> Result<String, ReplayError> {
    // Sort object keys even if a transitive crate enables serde_json preserve_order.
    fn ordered(value: &Value) -> Value {
        match value {
            Value::Object(m) => Value::Object(
                m.iter()
                    .collect::<std::collections::BTreeMap<_, _>>()
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), ordered(v)))
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(ordered).collect()),
            _ => value.clone(),
        }
    }
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&ordered(value)).map_err(|_| ReplayError::InvalidTrace)?)
    ))
}

pub async fn replay(
    trace: &ReplayTrace,
    tenant: &TenantId,
    expected: &Value,
) -> Result<ReplayReport, ReplayError> {
    trace.validate()?;
    if &trace.tenant != tenant {
        return Err(ReplayError::InvalidTrace);
    }
    let agent = MapAgent::default();
    let compiled = agent
        .compile_preview(&trace.preview.canonical_dsl, None, trace.valid_at)
        .map_err(|_| ReplayError::Diverged)?;
    if compiled.query != trace.preview.query
        || compiled.plan != trace.preview.plan
        || compiled.canonical_dsl != trace.preview.canonical_dsl
    {
        return Err(ReplayError::Diverged);
    }
    let frozen = FrozenWorld {
        tenant: tenant.clone(),
        pending: Mutex::new(trace.reads.clone().into()),
    };
    let actual = agent
        .execute(
            &frozen,
            tenant,
            &compiled,
            trace.valid_at,
            trace.known_at,
            trace.confirmed,
        )
        .await
        .map_err(|_| ReplayError::Diverged)?;
    if !frozen
        .pending
        .lock()
        .map_err(|_| ReplayError::Diverged)?
        .is_empty()
    {
        return Err(ReplayError::Diverged);
    }
    let actual = serde_json::to_value(actual).map_err(|_| ReplayError::InvalidTrace)?;
    let (differences, differences_truncated) = semantic_diff(expected, &actual);
    Ok(ReplayReport {
        matched: expected == &actual,
        consumed_reads: trace.reads.len(),
        expected_digest: digest(expected)?,
        actual_digest: digest(&actual)?,
        differences,
        differences_truncated,
        scope: "geo_read_boundary_current_engine".into(),
    })
}

/// Object key order is immaterial; array order is meaningful. Values are not disclosed.
pub fn semantic_diff(expected: &Value, actual: &Value) -> (Vec<Difference>, bool) {
    fn walk(
        a: Option<&Value>,
        b: Option<&Value>,
        path: &str,
        out: &mut Vec<Difference>,
        cut: &mut bool,
        depth: usize,
    ) {
        if a == b {
            return;
        }
        if out.len() >= 64 || depth >= 64 {
            *cut = true;
            return;
        }
        match (a, b) {
            (Some(Value::Object(a)), Some(Value::Object(b))) => {
                let keys: BTreeSet<_> = a.keys().chain(b.keys()).collect();
                for k in keys {
                    let next = format!("{}/{}", path, k.replace('~', "~0").replace('/', "~1"));
                    walk(a.get(k), b.get(k), &next, out, cut, depth + 1);
                    if *cut {
                        break;
                    }
                }
            }
            (Some(Value::Array(a)), Some(Value::Array(b))) => {
                for i in 0..a.len().max(b.len()) {
                    walk(
                        a.get(i),
                        b.get(i),
                        &format!("{path}/{i}"),
                        out,
                        cut,
                        depth + 1,
                    );
                    if *cut {
                        break;
                    }
                }
            }
            _ => out.push(Difference {
                path: path.into(),
                kind: if a.is_none() {
                    "added"
                } else if b.is_none() {
                    "removed"
                } else {
                    "changed"
                }
                .into(),
            }),
        }
    }
    let mut out = Vec::new();
    let mut cut = false;
    walk(Some(expected), Some(actual), "", &mut out, &mut cut, 0);
    (out, cut)
}
