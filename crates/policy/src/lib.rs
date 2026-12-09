use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use swp_agent_runtime::RiskClass;
use thiserror::Error;

pub const DEFAULT_POLICY_JSON: &str =
    include_str!("../../../policies/default-assurance-policy.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyEffect {
    Permit,
    Deny,
    RequireHuman,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRule {
    pub id: String,
    pub priority: i32,
    pub risk_at_least: RiskClass,
    pub effect: PolicyEffect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicySet {
    pub version: String,
    pub default_effect: PolicyEffect,
    pub rules: Vec<PolicyRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyContext {
    pub action: String,
    pub risk: RiskClass,
    pub confirmed: bool,
    pub data_classification: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyReport {
    pub policy_version: String,
    pub decision: PolicyEffect,
    pub matched_rule_id: Option<String>,
    pub reasons: Vec<String>,
}

#[derive(Debug, Error)]
pub enum PolicyError {
    #[error("invalid policy document: {0}")]
    InvalidDocument(String),
    #[error("policy set must have a non-empty version and at least one rule")]
    InvalidPolicySet,
}

impl PolicySet {
    pub fn from_json(input: &str) -> Result<Self, PolicyError> {
        let mut set: Self =
            serde_json::from_str(input).map_err(|e| PolicyError::InvalidDocument(e.to_string()))?;
        if set.version.trim().is_empty() || set.rules.is_empty() {
            return Err(PolicyError::InvalidPolicySet);
        }
        let mut ids = HashSet::new();
        let mut priorities = HashSet::new();
        if set.rules.iter().any(|rule| {
            rule.id.trim().is_empty()
                || !ids.insert(rule.id.clone())
                || !priorities.insert(rule.priority)
        }) {
            return Err(PolicyError::InvalidPolicySet);
        }
        set.rules.sort_by_key(|a| std::cmp::Reverse(a.priority));
        Ok(set)
    }

    pub fn default_embedded() -> Self {
        Self::from_json(DEFAULT_POLICY_JSON).expect("embedded assurance policy must be valid")
    }

    pub fn evaluate(&self, ctx: &PolicyContext) -> PolicyReport {
        let matched = self
            .rules
            .iter()
            .find(|rule| ctx.risk >= rule.risk_at_least);
        let (mut decision, rule_id) = matched
            .map(|r| (r.effect, Some(r.id.clone())))
            .unwrap_or((self.default_effect, None));
        let mut reasons = Vec::new();
        if decision == PolicyEffect::RequireHuman {
            if ctx.confirmed {
                decision = PolicyEffect::Permit;
                reasons.push("required human confirmation supplied".into());
            } else {
                reasons.push("explicit human confirmation required by policy".into());
            }
        }
        if decision == PolicyEffect::Deny {
            reasons.push("action denied by policy".into());
        }
        PolicyReport {
            policy_version: self.version.clone(),
            decision,
            matched_rule_id: rule_id,
            reasons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(risk: RiskClass, confirmed: bool) -> PolicyContext {
        PolicyContext {
            action: "geo.execute".into(),
            risk,
            confirmed,
            data_classification: "tenant-policy".into(),
        }
    }

    #[test]
    fn read_is_permitted() {
        assert_eq!(
            PolicySet::default_embedded()
                .evaluate(&ctx(RiskClass::Read, false))
                .decision,
            PolicyEffect::Permit
        );
    }

    #[test]
    fn critical_requires_human_until_confirmed() {
        let set = PolicySet::default_embedded();
        assert_eq!(
            set.evaluate(&ctx(RiskClass::Critical, false)).decision,
            PolicyEffect::RequireHuman
        );
        assert_eq!(
            set.evaluate(&ctx(RiskClass::Critical, true)).decision,
            PolicyEffect::Permit
        );
    }

    #[test]
    fn malformed_policy_fails_closed() {
        assert!(PolicySet::from_json("{}").is_err());
    }
}
