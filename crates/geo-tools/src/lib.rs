use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use swp_agent_runtime::{Capability, ExecutionPlan, PlanStep, RiskClass};
use swp_core_types::TenantId;
use swp_geodsl::{DisplayKind, GeoQuery, GeoQueryTarget, IncludeKind, SpatialScope};
use swp_world_state::{WorldEntityRevision, WorldError, WorldRepository};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub id: String,
    pub required_capability: Capability,
    pub risk: RiskClass,
    pub read_only: bool,
}

#[derive(Debug, Clone)]
pub struct ToolRegistry {
    specs: HashMap<String, ToolSpec>,
}

impl Default for ToolRegistry {
    fn default() -> Self {
        let specs = [
            ToolSpec {
                id: "geo.find_entities".into(),
                required_capability: Capability::GeoRead,
                risk: RiskClass::Read,
                read_only: true,
            },
            ToolSpec {
                id: "geo.entity_history".into(),
                required_capability: Capability::GeoAnalyze,
                risk: RiskClass::Analyze,
                read_only: true,
            },
            ToolSpec {
                id: "geo.display".into(),
                required_capability: Capability::GeoRead,
                risk: RiskClass::Read,
                read_only: true,
            },
        ];
        Self {
            specs: specs.into_iter().map(|s| (s.id.clone(), s)).collect(),
        }
    }
}

impl ToolRegistry {
    pub fn get(&self, id: &str) -> Option<&ToolSpec> {
        self.specs.get(id)
    }
    pub fn specs(&self) -> impl Iterator<Item = &ToolSpec> {
        self.specs.values()
    }

    pub fn plan_for(&self, query: &GeoQuery) -> Result<ExecutionPlan, GeoToolError> {
        if query.target != GeoQueryTarget::Entity {
            return Err(GeoToolError::EventQueryUnsupported);
        }
        if query
            .include
            .iter()
            .any(|v| !matches!(v, IncludeKind::History))
        {
            return Err(GeoToolError::UnsupportedInclude);
        }
        let mut ids = vec!["geo.find_entities"];
        if query.include.contains(&IncludeKind::History) {
            ids.push("geo.entity_history");
        }
        ids.push("geo.display");
        let mut steps = Vec::with_capacity(ids.len());
        for id in ids {
            let spec = self
                .get(id)
                .ok_or_else(|| GeoToolError::MissingToolSpec(id.into()))?;
            steps.push(PlanStep {
                tool_id: spec.id.clone(),
                required_capability: spec.required_capability,
                risk: spec.risk,
            });
        }
        let risk = steps
            .iter()
            .map(|s| s.risk)
            .max()
            .unwrap_or(RiskClass::Read);
        Ok(ExecutionPlan {
            steps,
            risk,
            confirmation_required: false,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapFeature {
    pub entity_id: String,
    pub revision_id: String,
    pub source_id: String,
    pub entity_type: String,
    pub lon: f64,
    pub lat: f64,
    pub attributes: Value,
    pub confidence: f32,
    pub epistemic_status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapResult {
    pub features: Vec<MapFeature>,
    pub history: HashMap<String, Vec<WorldEntityRevision>>,
    pub display: Vec<DisplayKind>,
    pub truncated: bool,
}

#[derive(Debug, Error)]
pub enum GeoToolError {
    #[error("world repository error: {0}")]
    World(String),
    #[error("event queries are not executable in v0.4")]
    EventQueryUnsupported,
    #[error("selected_region must be resolved to a bbox before execution")]
    UnresolvedRegion,
    #[error("requested INCLUDE capability is not executable in v0.4 Map Agent")]
    UnsupportedInclude,
    #[error("required tool spec is missing from registry: {0}")]
    MissingToolSpec(String),
}

fn world_err(e: WorldError) -> GeoToolError {
    GeoToolError::World(e.to_string())
}

fn matches_filter(row: &WorldEntityRevision, query: &GeoQuery) -> bool {
    let Some(filter) = &query.filter else {
        return true;
    };
    if filter.field == "entity_type" {
        return row.entity_type.eq_ignore_ascii_case(&filter.value);
    }
    if filter.field == "confidence" {
        return filter
            .value
            .parse::<f32>()
            .map(|v| (row.confidence - v).abs() < f32::EPSILON)
            .unwrap_or(false);
    }
    row.attributes
        .get(&filter.field)
        .map(|v| {
            v.as_str()
                .map(|s| s.eq_ignore_ascii_case(&filter.value))
                .unwrap_or_else(|| {
                    v.to_string()
                        .trim_matches('"')
                        .eq_ignore_ascii_case(&filter.value)
                })
        })
        .unwrap_or(false)
}

fn matches_spatial(row: &WorldEntityRevision, query: &GeoQuery) -> Result<bool, GeoToolError> {
    match &query.spatial {
        None => Ok(true),
        Some(SpatialScope::SelectedRegion) => Err(GeoToolError::UnresolvedRegion),
        Some(SpatialScope::Bbox(b)) => Ok(row.point.lon >= b.west
            && row.point.lon <= b.east
            && row.point.lat >= b.south
            && row.point.lat <= b.north),
    }
}

pub async fn execute_query<W: WorldRepository + ?Sized>(
    world: &W,
    tenant: &TenantId,
    query: &GeoQuery,
    valid_at: DateTime<Utc>,
    known_at: DateTime<Utc>,
) -> Result<MapResult, GeoToolError> {
    if query.target != GeoQueryTarget::Entity {
        return Err(GeoToolError::EventQueryUnsupported);
    }
    let effective_valid_at = query.time.as_ref().map(|t| t.end).unwrap_or(valid_at);
    let mut rows = world
        .snapshot_at(tenant, effective_valid_at, known_at)
        .await
        .map_err(world_err)?;
    rows.retain(|r| matches_filter(r, query));
    let mut spatial = Vec::with_capacity(rows.len());
    for row in rows {
        if matches_spatial(&row, query)? {
            spatial.push(row);
        }
    }
    spatial.sort_by_key(|r| r.entity_id.0);
    let truncated = spatial.len() > query.limit;
    spatial.truncate(query.limit);

    let mut history = HashMap::new();
    if query.include.contains(&IncludeKind::History) {
        let (from, to) = query.time.as_ref().map(|t| (t.start, t.end)).unwrap_or((
            valid_at,
            valid_at
                .checked_add_signed(chrono::Duration::seconds(1))
                .unwrap_or(valid_at),
        ));
        for row in &spatial {
            let values = world
                .entity_history(tenant, &row.entity_id, from, to, known_at)
                .await
                .map_err(world_err)?;
            history.insert(row.entity_id.0.to_string(), values);
        }
    }
    let features = spatial
        .into_iter()
        .map(|r| MapFeature {
            entity_id: r.entity_id.0.to_string(),
            revision_id: r.revision_id.to_string(),
            source_id: r.source_id.0,
            entity_type: r.entity_type,
            lon: r.point.lon,
            lat: r.point.lat,
            attributes: r.attributes,
            confidence: r.confidence,
            epistemic_status: format!("{:?}", r.epistemic_status).to_lowercase(),
        })
        .collect();
    Ok(MapResult {
        features,
        history,
        display: query.display.clone(),
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_contains_only_declared_geo_tools() {
        let registry = ToolRegistry::default();
        assert!(registry.get("geo.find_entities").unwrap().read_only);
        assert!(registry.get("geo.entity_history").unwrap().read_only);
        assert!(registry.get("geo.display").unwrap().read_only);
        assert_eq!(registry.specs().count(), 3);
    }
}

#[cfg(test)]
mod semantic_tests {
    use super::*;
    use swp_geodsl::compile;

    #[test]
    fn event_target_is_rejected_before_execution() {
        let q = compile("FIND event LIMIT 10").unwrap();
        assert!(matches!(
            ToolRegistry::default().plan_for(&q.ast),
            Err(GeoToolError::EventQueryUnsupported)
        ));
    }

    #[test]
    fn unimplemented_document_include_is_rejected_not_ignored() {
        let q = compile("FIND entity INCLUDE documentation LIMIT 10").unwrap();
        assert!(matches!(
            ToolRegistry::default().plan_for(&q.ast),
            Err(GeoToolError::UnsupportedInclude)
        ));
    }
}
