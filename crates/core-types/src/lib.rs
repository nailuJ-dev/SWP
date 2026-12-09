use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntityId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpistemicStatus {
    Observed,
    Estimated,
    Predicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BitemporalWindow {
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
    pub system_from: DateTime<Utc>,
    pub system_to: Option<DateTime<Utc>>,
}

impl BitemporalWindow {
    pub fn visible_at(&self, valid_at: DateTime<Utc>, known_at: DateTime<Utc>) -> bool {
        self.valid_from <= valid_at
            && self.valid_to.map(|v| valid_at < v).unwrap_or(true)
            && self.system_from <= known_at
            && self.system_to.map(|v| known_at < v).unwrap_or(true)
    }
}
