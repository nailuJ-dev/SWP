use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use swp_agent_runtime::{
    authorize_plan, confirmation_required, AgentManifest, AuthorizationError, ExecutionPlan,
};
use swp_core_types::TenantId;
use swp_geo_tools::{execute_query, GeoToolError, MapResult, ToolRegistry};
use swp_geodsl::{canonical, compile, resolve_selected_region, Bbox, GeoDslError, GeoQuery};
use swp_world_state::WorldRepository;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapPreview {
    pub original: String,
    pub canonical_dsl: String,
    pub query: GeoQuery,
    pub plan: ExecutionPlan,
}

#[derive(Debug, Error)]
pub enum MapAgentError {
    #[error("unsupported natural-language geo intent")]
    UnsupportedIntent,
    #[error("GeoDSL error: {0}")]
    GeoDsl(#[from] GeoDslError),
    #[error("authorization error: {0}")]
    Authorization(#[from] AuthorizationError),
    #[error("geo tool error: {0}")]
    Tool(#[from] GeoToolError),
    #[error("agent execution exceeded wall-clock budget")]
    Timeout,
}

#[derive(Debug, Clone)]
pub struct MapAgent {
    pub manifest: AgentManifest,
    pub tools: ToolRegistry,
}

impl Default for MapAgent {
    fn default() -> Self {
        Self {
            manifest: AgentManifest::map_agent_default(),
            tools: ToolRegistry::default(),
        }
    }
}

fn natural_language_to_dsl(
    text: &str,
    selected_bbox: Option<Bbox>,
    now: DateTime<Utc>,
) -> Result<String, MapAgentError> {
    let lower = text.to_lowercase();
    let looks_geo = lower.contains("show")
        || lower.contains("display")
        || lower.contains("find")
        || lower.contains("montre")
        || lower.contains("affiche")
        || lower.contains("trouve")
        || lower.contains("equipment")
        || lower.contains("asset")
        || lower.contains("équipement")
        || lower.contains("entit");
    if !looks_geo {
        return Err(MapAgentError::UnsupportedIntent);
    }

    let mut parts = vec!["FIND entity".to_string()];
    if lower.contains("degraded") || lower.contains("dégrad") {
        parts.push("WHERE status = degraded".into());
    } else if lower.contains("operational") || lower.contains("opérationnel") {
        parts.push("WHERE status = operational".into());
    }
    if lower.contains("this area")
        || lower.contains("selected area")
        || lower.contains("cette zone")
        || lower.contains("zone sélectionnée")
    {
        let bbox = selected_bbox.ok_or(GeoDslError::UnresolvedSelectedRegion)?;
        bbox.validate()?;
        parts.push(format!(
            "WITHIN bbox({},{},{},{})",
            bbox.west, bbox.south, bbox.east, bbox.north
        ));
    } else if let Some(bbox) = selected_bbox {
        bbox.validate()?;
        parts.push(format!(
            "WITHIN bbox({},{},{},{})",
            bbox.west, bbox.south, bbox.east, bbox.north
        ));
    }

    let re_fr = Regex::new(r"depuis\s+(\d+)\s+heures?").expect("static regex");
    let re_en = Regex::new(r"(?:last|past)\s+(\d+)\s+hours?").expect("static regex");
    let hours = re_fr
        .captures(&lower)
        .or_else(|| re_en.captures(&lower))
        .and_then(|c| c.get(1))
        .and_then(|v| v.as_str().parse::<i64>().ok());
    if let Some(hours) = hours.filter(|h| (1..=24 * 365).contains(h)) {
        let start = now
            .checked_sub_signed(Duration::hours(hours))
            .ok_or(GeoDslError::InvalidTimeWindow)?;
        parts.push(format!(
            "BETWEEN {} AND {}",
            start.to_rfc3339(),
            now.to_rfc3339()
        ));
    }
    let history = lower.contains("history")
        || lower.contains("historique")
        || lower.contains("trajectory")
        || lower.contains("trajectoire");
    if history {
        parts.push("INCLUDE history".into());
    }
    parts.push(if history {
        "DISPLAY markers,trajectory".into()
    } else {
        "DISPLAY markers".into()
    });
    parts.push("LIMIT 100".into());
    Ok(parts.join(" "))
}

impl MapAgent {
    pub fn compile_preview(
        &self,
        text: &str,
        selected_bbox: Option<Bbox>,
        now: DateTime<Utc>,
    ) -> Result<MapPreview, MapAgentError> {
        if text.len() > 4096 {
            return Err(MapAgentError::UnsupportedIntent);
        }
        let raw = if text.trim_start().to_ascii_uppercase().starts_with("FIND ") {
            text.trim().to_string()
        } else {
            natural_language_to_dsl(text, selected_bbox, now)?
        };
        let mut compiled = compile(&raw)?;
        resolve_selected_region(&mut compiled.ast, selected_bbox)?;
        compiled.canonical = canonical(&compiled.ast);
        let mut plan = self.tools.plan_for(&compiled.ast)?;
        plan.confirmation_required = confirmation_required(plan.risk);
        Ok(MapPreview {
            original: text.into(),
            canonical_dsl: compiled.canonical,
            query: compiled.ast,
            plan,
        })
    }

    pub async fn execute<W: WorldRepository + ?Sized>(
        &self,
        world: &W,
        tenant: &TenantId,
        preview: &MapPreview,
        valid_at: DateTime<Utc>,
        known_at: DateTime<Utc>,
        confirmed: bool,
    ) -> Result<MapResult, MapAgentError> {
        let expected = self.tools.plan_for(&preview.query)?;
        if expected != preview.plan {
            return Err(MapAgentError::UnsupportedIntent);
        }
        authorize_plan(&self.manifest, &preview.plan, confirmed)?;
        tokio::time::timeout(
            std::time::Duration::from_millis(self.manifest.max_wall_time_ms),
            execute_query(world, tenant, &preview.query, valid_at, known_at),
        )
        .await
        .map_err(|_| MapAgentError::Timeout)?
        .map_err(MapAgentError::Tool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn french_intent_compiles_to_geo_dsl() {
        let now = Utc.with_ymd_and_hms(2026, 9, 8, 12, 0, 0).unwrap();
        let p = MapAgent::default().compile_preview(
            "Montre les équipements dégradés dans cette zone depuis 6 heures avec leur historique",
            Some(Bbox { west: -2.0, south: 48.0, east: -1.0, north: 49.0 }),
            now,
        ).unwrap();
        assert!(p.canonical_dsl.contains("WHERE status = degraded"));
        assert!(p.canonical_dsl.contains("INCLUDE history"));
        assert_eq!(p.plan.steps.len(), 3);
    }
}

#[cfg(test)]
mod execution_tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;
    use swp_core_types::{BitemporalWindow, EntityId, EpistemicStatus, SourceId};
    use swp_world_state::{MemoryWorldRepository, Point, WorldEntityRevision, WorldRepository};
    use uuid::Uuid;

    #[tokio::test]
    async fn text_to_geodsl_to_map_result() {
        let repo = MemoryWorldRepository::default();
        let t = Utc.with_ymd_and_hms(2026, 9, 8, 12, 0, 0).unwrap();
        repo.upsert_entity_revision(WorldEntityRevision {
            revision_id: Uuid::from_u128(10),
            tenant_id: TenantId("demo".into()),
            entity_id: EntityId(Uuid::from_u128(11)),
            entity_type: "equipment".into(),
            point: Point {
                lon: -1.65,
                lat: 48.11,
            },
            attributes: json!({"status":"degraded"}),
            epistemic_status: EpistemicStatus::Observed,
            confidence: 0.98,
            source_id: SourceId("sensor".into()),
            temporal: BitemporalWindow {
                valid_from: t - Duration::hours(8),
                valid_to: None,
                system_from: t - Duration::hours(8),
                system_to: None,
            },
        })
        .await
        .unwrap();
        let agent = MapAgent::default();
        let preview = agent
            .compile_preview(
                "Montre les équipements dégradés dans cette zone depuis 6 heures",
                Some(Bbox {
                    west: -2.0,
                    south: 48.0,
                    east: -1.0,
                    north: 49.0,
                }),
                t,
            )
            .unwrap();
        let result = agent
            .execute(&repo, &TenantId("demo".into()), &preview, t, t, false)
            .await
            .unwrap();
        assert_eq!(result.features.len(), 1);
        assert_eq!(result.features[0].entity_type, "equipment");
    }
}
