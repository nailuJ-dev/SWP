use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_CONFIDENCE_THRESHOLD: f32 = 0.80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub text: String,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceIntent {
    pub transcript: String,
    pub confidence: f32,
    pub confirmation_required: bool,
}

#[derive(Debug, Error)]
pub enum VoiceError {
    #[error("empty voice transcript")]
    EmptyTranscript,
    #[error("invalid confidence")]
    InvalidConfidence,
    #[error("ASR provider error: {0}")]
    Provider(String),
}

#[async_trait]
pub trait SpeechToText: Send + Sync {
    async fn transcribe(&self, audio: &[u8]) -> Result<Transcript, VoiceError>;
}

pub fn intent_from_transcript(
    transcript: Transcript,
    threshold: f32,
) -> Result<VoiceIntent, VoiceError> {
    if transcript.text.trim().is_empty() {
        return Err(VoiceError::EmptyTranscript);
    }
    if !(0.0..=1.0).contains(&transcript.confidence) || !(0.0..=1.0).contains(&threshold) {
        return Err(VoiceError::InvalidConfidence);
    }
    Ok(VoiceIntent {
        transcript: transcript.text,
        confidence: transcript.confidence,
        confirmation_required: transcript.confidence < threshold,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_confidence_voice_requires_confirmation() {
        let intent = intent_from_transcript(
            Transcript {
                text: "show degraded assets".into(),
                confidence: 0.62,
            },
            DEFAULT_CONFIDENCE_THRESHOLD,
        )
        .unwrap();
        assert!(intent.confirmation_required);
    }
}
