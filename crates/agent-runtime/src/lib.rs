use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskClass {
    Read,
    Analyze,
    Export,
    Mutate,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    GeoRead,
    GeoAnalyze,
    GeoExport,
    GeoMutate,
    CriticalAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub tool_id: String,
    pub required_capability: Capability,
    pub risk: RiskClass,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionPlan {
    pub steps: Vec<PlanStep>,
    pub risk: RiskClass,
    pub confirmation_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentManifest {
    pub agent_id: String,
    pub allowed_tools: HashSet<String>,
    pub capabilities: HashSet<Capability>,
    pub max_steps: usize,
    pub max_wall_time_ms: u64,
    pub data_classification: String,
}

impl AgentManifest {
    pub fn map_agent_default() -> Self {
        Self {
            agent_id: "map-agent".into(),
            allowed_tools: ["geo.find_entities", "geo.entity_history", "geo.display"]
                .into_iter()
                .map(String::from)
                .collect(),
            capabilities: [Capability::GeoRead, Capability::GeoAnalyze]
                .into_iter()
                .collect(),
            max_steps: 8,
            max_wall_time_ms: 5_000,
            data_classification: "tenant-policy".into(),
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuthorizationError {
    #[error("execution plan exceeds agent step budget")]
    StepBudgetExceeded,
    #[error("tool not allowed: {0}")]
    ToolNotAllowed(String),
    #[error("capability denied: {0:?}")]
    CapabilityDenied(Capability),
    #[error("explicit confirmation is required")]
    ConfirmationRequired,
}

pub fn authorize_plan(
    manifest: &AgentManifest,
    plan: &ExecutionPlan,
    confirmed: bool,
) -> Result<(), AuthorizationError> {
    if plan.steps.is_empty() || plan.steps.len() > manifest.max_steps {
        return Err(AuthorizationError::StepBudgetExceeded);
    }
    for step in &plan.steps {
        if !manifest.allowed_tools.contains(&step.tool_id) {
            return Err(AuthorizationError::ToolNotAllowed(step.tool_id.clone()));
        }
        if !manifest.capabilities.contains(&step.required_capability) {
            return Err(AuthorizationError::CapabilityDenied(
                step.required_capability,
            ));
        }
    }
    if (plan.confirmation_required
        || confirmation_required(plan.risk)
        || plan.steps.iter().any(|s| confirmation_required(s.risk)))
        && !confirmed
    {
        return Err(AuthorizationError::ConfirmationRequired);
    }
    Ok(())
}

pub fn confirmation_required(risk: RiskClass) -> bool {
    risk >= RiskClass::Export
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_tool_is_denied() {
        let manifest = AgentManifest::map_agent_default();
        let plan = ExecutionPlan {
            steps: vec![PlanStep {
                tool_id: "unknown".into(),
                required_capability: Capability::GeoRead,
                risk: RiskClass::Read,
            }],
            risk: RiskClass::Read,
            confirmation_required: false,
        };
        assert_eq!(
            authorize_plan(&manifest, &plan, false),
            Err(AuthorizationError::ToolNotAllowed("unknown".into()))
        );
    }

    #[test]
    fn export_requires_confirmation() {
        assert!(confirmation_required(RiskClass::Export));
        assert!(!confirmation_required(RiskClass::Analyze));
    }
}
