//! Declarative lifecycle policies. Each policy targets resources by kind +
//! label/tag selector and applies one of three rule types: TTL, expiry,
//! storage_lifecycle.

use anyhow::{Context, Result};
use forge_core::duration::parse_seconds;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PoliciesConfig {
    #[serde(default)]
    pub policies: Vec<Policy>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Policy {
    pub id: String,
    #[serde(default)]
    pub description: Option<String>,
    pub target: Target,
    pub rule: Rule,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Target {
    pub kind: String,
    /// Match resources whose `labels` superset these key/value pairs.
    #[serde(default)]
    pub label_selector: HashMap<String, String>,
    /// Match resources whose `tags` superset these key/value pairs.
    #[serde(default)]
    pub tag_selector: HashMap<String, String>,
}

impl Target {
    /// Does this target match the given resource?
    pub fn matches(
        &self,
        kind: &str,
        labels: &HashMap<String, String>,
        tags: &HashMap<String, String>,
    ) -> bool {
        if self.kind != kind {
            return false;
        }
        for (k, v) in &self.label_selector {
            if labels.get(k).map(String::as_str) != Some(v) {
                return false;
            }
        }
        for (k, v) in &self.tag_selector {
            if tags.get(k).map(String::as_str) != Some(v) {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Rule {
    /// Resources older than `max_age` are subject to `action` (default: delete).
    /// Typical use: ephemeral namespaces, scratch resources.
    Ttl {
        max_age: String,
        #[serde(default)]
        action: Option<TtlAction>,
    },
    /// Resources older than `max_age` should be deleted. Synonymous with
    /// `ttl { action: delete }` but reads more naturally for snapshots.
    Expiry { max_age: String },
    /// Multi-stage storage transitions plus optional final expiry.
    /// Typical use: log buckets, backups (Standard → IA → Glacier → expire).
    StorageLifecycle {
        transitions: Vec<StorageTransition>,
        #[serde(default)]
        expire: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TtlAction {
    Delete,
    Notify,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StorageTransition {
    pub from: String,
    pub to: String,
    pub after: String,
}

/// Cached, parsed form of a Rule for evaluation. Built once per policy.
pub enum ParsedRule {
    Ttl { max_age_s: u64, action: TtlAction },
    Expiry { max_age_s: u64 },
    StorageLifecycle {
        transitions: Vec<ParsedTransition>,
        expire_s: Option<u64>,
    },
}

pub struct ParsedTransition {
    pub from: String,
    pub to: String,
    pub after_s: u64,
}

impl Rule {
    pub fn parse(&self) -> Result<ParsedRule> {
        match self {
            Rule::Ttl { max_age, action } => Ok(ParsedRule::Ttl {
                max_age_s: parse_seconds(max_age).context("policy ttl.max_age")?,
                action: action.clone().unwrap_or(TtlAction::Delete),
            }),
            Rule::Expiry { max_age } => Ok(ParsedRule::Expiry {
                max_age_s: parse_seconds(max_age).context("policy expiry.max_age")?,
            }),
            Rule::StorageLifecycle {
                transitions,
                expire,
            } => {
                let mut parsed_transitions = Vec::with_capacity(transitions.len());
                for t in transitions {
                    parsed_transitions.push(ParsedTransition {
                        from: t.from.clone(),
                        to: t.to.clone(),
                        after_s: parse_seconds(&t.after)
                            .with_context(|| format!("transition {}->{}.after", t.from, t.to))?,
                    });
                }
                let expire_s = expire
                    .as_deref()
                    .map(parse_seconds)
                    .transpose()
                    .context("policy storage_lifecycle.expire")?;
                Ok(ParsedRule::StorageLifecycle {
                    transitions: parsed_transitions,
                    expire_s,
                })
            }
        }
    }
}

pub fn load(path: &Path) -> Result<PoliciesConfig> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("reading policies from {}", path.display()))?;
    let cfg: PoliciesConfig = serde_yaml::from_str(&raw)
        .with_context(|| format!("parsing policies YAML at {}", path.display()))?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    fn write(s: &str) -> NamedTempFile {
        let mut f = NamedTempFile::new().unwrap();
        f.write_all(s.as_bytes()).unwrap();
        f
    }

    #[test]
    fn parses_ttl_policy() {
        let f = write(
            r#"
policies:
  - id: ephemeral_ttl
    description: GC ephemeral namespaces after 4h
    target:
      kind: Namespace
      label_selector:
        lifecycle: ephemeral
    rule:
      type: ttl
      max_age: 4h
"#,
        );
        let cfg = load(f.path()).unwrap();
        assert_eq!(cfg.policies.len(), 1);
        let parsed = cfg.policies[0].rule.parse().unwrap();
        matches!(parsed, ParsedRule::Ttl { max_age_s, action: TtlAction::Delete } if max_age_s == 4 * 3600);
    }

    #[test]
    fn parses_storage_lifecycle_policy() {
        let f = write(
            r#"
policies:
  - id: audit_log_lifecycle
    target:
      kind: s3_bucket
      tag_selector:
        cost_center: cc-observability
    rule:
      type: storage_lifecycle
      transitions:
        - { from: STANDARD, to: GLACIER_IR, after: 30d }
        - { from: GLACIER_IR, to: DEEP_ARCHIVE, after: 180d }
      expire: 7y
"#,
        );
        let cfg = load(f.path()).unwrap();
        let parsed = cfg.policies[0].rule.parse().unwrap();
        if let ParsedRule::StorageLifecycle { transitions, expire_s } = parsed {
            assert_eq!(transitions.len(), 2);
            assert_eq!(transitions[0].from, "STANDARD");
            assert_eq!(transitions[0].after_s, 30 * 24 * 3600);
            assert_eq!(expire_s, Some(7 * 365 * 24 * 3600));
        } else {
            panic!("expected StorageLifecycle");
        }
    }

    #[test]
    fn target_matches_by_kind_and_label() {
        let target = Target {
            kind: "Namespace".into(),
            label_selector: {
                let mut m = HashMap::new();
                m.insert("lifecycle".into(), "ephemeral".into());
                m
            },
            tag_selector: HashMap::new(),
        };
        let mut labels = HashMap::new();
        labels.insert("lifecycle".into(), "ephemeral".into());
        labels.insert("other".into(), "value".into());
        assert!(target.matches("Namespace", &labels, &HashMap::new()));
        assert!(!target.matches("Pod", &labels, &HashMap::new()));
        let mut wrong_label = HashMap::new();
        wrong_label.insert("lifecycle".into(), "permanent".into());
        assert!(!target.matches("Namespace", &wrong_label, &HashMap::new()));
    }
}
