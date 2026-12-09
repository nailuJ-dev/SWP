use serde::{Deserialize, Serialize};
use serde_json::json;
use swp_agent_runtime::ExecutionPlan;
use swp_confidence::ConfidenceReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Pass,
    Fail,
    RequiresHuman,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub verifier_id: String,
    pub status: VerificationStatus,
    pub summary: String,
    pub details: serde_json::Value,
    pub children: Vec<VerificationReport>,
}

pub struct VerificationContext<'a> {
    pub plan: &'a ExecutionPlan,
    pub confirmed: bool,
    pub evidence_count: usize,
    pub confidence: Option<&'a ConfidenceReport>,
}

pub trait DeterministicVerifier: Send + Sync {
    fn id(&self) -> &'static str;
    fn verify(&self, context: &VerificationContext<'_>) -> VerificationReport;
}

#[derive(Default)]
pub struct ConfirmationVerifier;
impl DeterministicVerifier for ConfirmationVerifier {
    fn id(&self) -> &'static str {
        "confirmation"
    }
    fn verify(&self, ctx: &VerificationContext<'_>) -> VerificationReport {
        let status = if (ctx.plan.confirmation_required
            || swp_agent_runtime::confirmation_required(ctx.plan.risk))
            && !ctx.confirmed
        {
            VerificationStatus::RequiresHuman
        } else {
            VerificationStatus::Pass
        };
        VerificationReport {
            verifier_id: self.id().into(),
            status,
            summary: if status == VerificationStatus::Pass {
                "confirmation invariant satisfied"
            } else {
                "human confirmation required"
            }
            .into(),
            details: json!({"confirmed":ctx.confirmed,"required":ctx.plan.confirmation_required}),
            children: vec![],
        }
    }
}

pub struct EvidenceVerifier {
    pub minimum: usize,
}
impl DeterministicVerifier for EvidenceVerifier {
    fn id(&self) -> &'static str {
        "evidence-minimum"
    }
    fn verify(&self, ctx: &VerificationContext<'_>) -> VerificationReport {
        let status = if ctx.evidence_count >= self.minimum {
            VerificationStatus::Pass
        } else {
            VerificationStatus::RequiresHuman
        };
        VerificationReport {
            verifier_id: self.id().into(),
            status,
            summary: format!(
                "evidence count {} / minimum {}",
                ctx.evidence_count, self.minimum
            ),
            details: json!({"evidence_count":ctx.evidence_count,"minimum":self.minimum}),
            children: vec![],
        }
    }
}

pub struct ConfidenceVerifier {
    pub minimum: f32,
}
impl DeterministicVerifier for ConfidenceVerifier {
    fn id(&self) -> &'static str {
        "confidence"
    }
    fn verify(&self, ctx: &VerificationContext<'_>) -> VerificationReport {
        let (status, value, abstain) = match ctx.confidence {
            Some(report) if !report.abstain && report.calibrated_confidence >= self.minimum => (
                VerificationStatus::Pass,
                report.calibrated_confidence,
                false,
            ),
            Some(report) => (
                VerificationStatus::RequiresHuman,
                report.calibrated_confidence,
                report.abstain,
            ),
            None => (VerificationStatus::RequiresHuman, 0.0, true),
        };
        VerificationReport {
            verifier_id: self.id().into(),
            status,
            summary: format!(
                "calibrated confidence {:.3}, minimum {:.3}",
                value, self.minimum
            ),
            details: json!({"calibrated_confidence":value,"minimum":self.minimum,"abstain":abstain}),
            children: vec![],
        }
    }
}

pub struct PlanInvariantVerifier;
impl DeterministicVerifier for PlanInvariantVerifier {
    fn id(&self) -> &'static str {
        "plan-invariants"
    }
    fn verify(&self, ctx: &VerificationContext<'_>) -> VerificationReport {
        let max_step_risk = ctx.plan.steps.iter().map(|s| s.risk).max();
        let ok = !ctx.plan.steps.is_empty()
            && max_step_risk.map(|r| r <= ctx.plan.risk).unwrap_or(false);
        VerificationReport {
            verifier_id: self.id().into(),
            status: if ok {
                VerificationStatus::Pass
            } else {
                VerificationStatus::Fail
            },
            summary: if ok {
                "execution plan invariants satisfied"
            } else {
                "execution plan invariants violated"
            }
            .into(),
            details: json!({"steps":ctx.plan.steps.len(),"declared_risk":ctx.plan.risk,"max_step_risk":max_step_risk}),
            children: vec![],
        }
    }
}

pub struct CompositeVerifier {
    pub verifiers: Vec<Box<dyn DeterministicVerifier>>,
}
impl CompositeVerifier {
    pub fn verify_all(&self, ctx: &VerificationContext<'_>) -> VerificationReport {
        let children = self
            .verifiers
            .iter()
            .map(|v| v.verify(ctx))
            .collect::<Vec<_>>();
        let status = if children.is_empty()
            || children
                .iter()
                .any(|r| r.status == VerificationStatus::Fail)
        {
            VerificationStatus::Fail
        } else if children
            .iter()
            .any(|r| r.status == VerificationStatus::RequiresHuman)
        {
            VerificationStatus::RequiresHuman
        } else {
            VerificationStatus::Pass
        };
        VerificationReport {
            verifier_id: "composite-all".into(),
            status,
            summary: format!("{} deterministic verifier(s) evaluated", children.len()),
            details: json!({}),
            children,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swp_agent_runtime::{Capability, PlanStep, RiskClass};

    fn plan() -> ExecutionPlan {
        ExecutionPlan {
            steps: vec![PlanStep {
                tool_id: "geo.find_entities".into(),
                required_capability: Capability::GeoRead,
                risk: RiskClass::Read,
            }],
            risk: RiskClass::Read,
            confirmation_required: false,
        }
    }

    #[test]
    fn failure_dominates_composite() {
        let mut p = plan();
        p.risk = RiskClass::Read;
        p.steps[0].risk = RiskClass::Critical;
        let composite = CompositeVerifier {
            verifiers: vec![Box::new(PlanInvariantVerifier)],
        };
        let report = composite.verify_all(&VerificationContext {
            plan: &p,
            confirmed: false,
            evidence_count: 0,
            confidence: None,
        });
        assert_eq!(report.status, VerificationStatus::Fail);
    }
}
