use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceInterval {
    pub lower: f32,
    pub upper: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceInput {
    pub raw_probability: f32,
    pub evidence_count: usize,
    pub source_agreement: f32,
    pub ood_score: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceReport {
    pub raw_probability: f32,
    pub calibrated_confidence: f32,
    pub interval: ConfidenceInterval,
    pub evidence_quality: String,
    pub ood_risk: String,
    pub abstain: bool,
    pub reasons: Vec<String>,
    pub calibration_method: String,
}

#[derive(Debug, Error, PartialEq)]
pub enum ConfidenceError {
    #[error("confidence inputs must be finite values between zero and one")]
    InvalidProbability,
}

pub trait Calibrator: Send + Sync {
    fn calibrate(&self, input: &ConfidenceInput) -> Result<ConfidenceReport, ConfidenceError>;
}

#[derive(Debug, Clone, Copy)]
pub struct EvidenceAwareCalibrator {
    pub abstention_threshold: f32,
    pub ood_abstention_threshold: f32,
}

impl Default for EvidenceAwareCalibrator {
    fn default() -> Self {
        Self {
            abstention_threshold: 0.55,
            ood_abstention_threshold: 0.70,
        }
    }
}

fn valid_unit(x: f32) -> bool {
    x.is_finite() && (0.0..=1.0).contains(&x)
}
fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

impl Calibrator for EvidenceAwareCalibrator {
    fn calibrate(&self, input: &ConfidenceInput) -> Result<ConfidenceReport, ConfidenceError> {
        if !valid_unit(input.raw_probability)
            || !valid_unit(input.source_agreement)
            || !valid_unit(input.ood_score)
        {
            return Err(ConfidenceError::InvalidProbability);
        }
        let evidence_factor = if input.evidence_count == 0 {
            0.45
        } else {
            (0.65 + (input.evidence_count.min(8) as f32) * 0.04).min(0.97)
        };
        let agreement_factor = 0.65 + 0.35 * input.source_agreement;
        let ood_factor = 1.0 - 0.60 * input.ood_score;
        let calibrated =
            clamp01(input.raw_probability * evidence_factor * agreement_factor * ood_factor);
        let half_width =
            (0.06 + 0.20 * input.ood_score + 0.18 / (input.evidence_count as f32 + 1.0)).min(0.45);
        let interval = ConfidenceInterval {
            lower: clamp01(calibrated - half_width),
            upper: clamp01(calibrated + half_width),
        };
        let mut reasons = Vec::new();
        if input.evidence_count == 0 {
            reasons.push("no supporting evidence".into());
        }
        if input.ood_score >= self.ood_abstention_threshold {
            reasons.push("out-of-distribution risk above threshold".into());
        }
        if calibrated < self.abstention_threshold {
            reasons.push("calibrated confidence below threshold".into());
        }
        let abstain = input.evidence_count == 0
            || input.ood_score >= self.ood_abstention_threshold
            || calibrated < self.abstention_threshold;
        Ok(ConfidenceReport {
            raw_probability: input.raw_probability,
            calibrated_confidence: calibrated,
            interval,
            evidence_quality: match input.evidence_count {
                0 => "none",
                1 => "low",
                2..=3 => "medium",
                _ => "high",
            }
            .into(),
            ood_risk: if input.ood_score < 0.25 {
                "low"
            } else if input.ood_score < 0.60 {
                "medium"
            } else {
                "high"
            }
            .into(),
            abstain,
            reasons,
            calibration_method: "evidence-aware-baseline-v1".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_evidence_abstains() {
        let report = EvidenceAwareCalibrator::default()
            .calibrate(&ConfidenceInput {
                raw_probability: 0.95,
                evidence_count: 0,
                source_agreement: 1.0,
                ood_score: 0.1,
            })
            .unwrap();
        assert!(report.abstain);
    }

    #[test]
    fn ood_abstains() {
        let report = EvidenceAwareCalibrator::default()
            .calibrate(&ConfidenceInput {
                raw_probability: 0.99,
                evidence_count: 5,
                source_agreement: 1.0,
                ood_score: 0.8,
            })
            .unwrap();
        assert!(report.abstain);
    }
}
