//! Resource inventory input. Generic over cloud + K8s; what matters for v0.1
//! is `kind`, `age` (or `created_at`), `labels`, `tags`, and optional
//! `storage_class` for storage-lifecycle policies.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use forge_core::duration::parse_seconds;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ResourcesConfig {
    #[serde(default)]
    pub resources: Vec<Resource>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Resource {
    pub id: String,
    pub kind: String,
    /// Human-duration string for the resource's age. If both `age` and
    /// `created_at` are set, `age` wins.
    #[serde(default)]
    pub age: Option<String>,
    /// Creation timestamp. Used if `age` is absent.
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub labels: HashMap<String, String>,
    #[serde(default)]
    pub tags: HashMap<String, String>,
    /// For storage_lifecycle policies, the current storage class.
    #[serde(default)]
    pub storage_class: Option<String>,
}

impl Resource {
    /// Compute age in seconds. Returns `None` if neither `age` nor `created_at`
    /// is set; returns 0 for "negative" ages (clock skew).
    pub fn age_seconds(&self, now: DateTime<Utc>) -> Option<u64> {
        if let Some(age_str) = &self.age {
            return parse_seconds(age_str).ok();
        }
        if let Some(ts) = self.created_at {
            let delta = now.signed_duration_since(ts).num_seconds();
            return Some(delta.max(0) as u64);
        }
        None
    }
}

pub fn load(path: &Path) -> Result<ResourcesConfig> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("reading resources from {}", path.display()))?;
    let cfg: ResourcesConfig = serde_yaml::from_str(&raw)
        .with_context(|| format!("parsing resources YAML at {}", path.display()))?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn age_string_wins_over_created_at() {
        let r = Resource {
            id: "x".into(),
            kind: "Namespace".into(),
            age: Some("5h".into()),
            created_at: Some(Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap()),
            labels: HashMap::new(),
            tags: HashMap::new(),
            storage_class: None,
        };
        assert_eq!(r.age_seconds(Utc::now()), Some(5 * 3600));
    }

    #[test]
    fn created_at_used_when_age_absent() {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let r = Resource {
            id: "x".into(),
            kind: "Namespace".into(),
            age: None,
            created_at: Some(Utc.with_ymd_and_hms(2026, 1, 1, 11, 0, 0).unwrap()),
            labels: HashMap::new(),
            tags: HashMap::new(),
            storage_class: None,
        };
        assert_eq!(r.age_seconds(now), Some(3600));
    }

    #[test]
    fn negative_age_clamped_to_zero() {
        let now = Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap();
        let r = Resource {
            id: "x".into(),
            kind: "Namespace".into(),
            age: None,
            created_at: Some(Utc.with_ymd_and_hms(2030, 1, 1, 0, 0, 0).unwrap()),
            labels: HashMap::new(),
            tags: HashMap::new(),
            storage_class: None,
        };
        assert_eq!(r.age_seconds(now), Some(0));
    }
}
