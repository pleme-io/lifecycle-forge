//! `audit` subcommand: report resources that match no policy.
//!
//! This is the dual of `eval`: instead of "what policy fires on what resource",
//! it answers "what resources have NO lifecycle coverage at all". These are
//! the resources that accumulate cost over time without a defined retention
//! or cleanup story.

use anyhow::Result;
use serde::Serialize;

use crate::policy::PoliciesConfig;
use crate::resource::{Resource, ResourcesConfig};

#[derive(Debug, Clone, Serialize)]
pub struct AuditReport {
    pub resources_total: usize,
    pub resources_covered: usize,
    pub resources_uncovered: Vec<UncoveredResource>,
    pub coverage_pct: f64,
    pub uncovered_by_kind: Vec<KindCount>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UncoveredResource {
    pub id: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KindCount {
    pub kind: String,
    pub count: usize,
}

impl AuditReport {
    pub fn render_human(&self) -> String {
        let mut lines = vec![
            format!(
                "audit: {} total, {} covered, {} uncovered ({:.1}% coverage)",
                self.resources_total,
                self.resources_covered,
                self.resources_uncovered.len(),
                self.coverage_pct,
            ),
        ];
        if self.resources_uncovered.is_empty() {
            lines.push("  ✓ every resource is covered by at least one policy".to_string());
        } else {
            lines.push("uncovered by kind:".to_string());
            for kc in &self.uncovered_by_kind {
                lines.push(format!("  {:24}  {} resources", kc.kind, kc.count));
            }
            lines.push("uncovered resources:".to_string());
            for r in self.resources_uncovered.iter().take(50) {
                lines.push(format!("  - {} ({})", r.id, r.kind));
            }
            if self.resources_uncovered.len() > 50 {
                lines.push(format!(
                    "  ... {} more",
                    self.resources_uncovered.len() - 50
                ));
            }
        }
        lines.join("\n")
    }
}

pub fn run(policies: &PoliciesConfig, resources: &ResourcesConfig) -> Result<AuditReport> {
    let mut uncovered = vec![];
    let mut covered_count = 0;

    for r in &resources.resources {
        if is_covered(policies, r) {
            covered_count += 1;
        } else {
            uncovered.push(UncoveredResource {
                id: r.id.clone(),
                kind: r.kind.clone(),
            });
        }
    }

    let total = resources.resources.len();
    let coverage_pct = if total > 0 {
        (covered_count as f64) / (total as f64) * 100.0
    } else {
        0.0
    };

    let mut by_kind: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for u in &uncovered {
        *by_kind.entry(u.kind.clone()).or_insert(0) += 1;
    }
    let mut uncovered_by_kind: Vec<KindCount> = by_kind
        .into_iter()
        .map(|(kind, count)| KindCount { kind, count })
        .collect();
    uncovered_by_kind.sort_by(|a, b| b.count.cmp(&a.count));

    Ok(AuditReport {
        resources_total: total,
        resources_covered: covered_count,
        resources_uncovered: uncovered,
        coverage_pct,
        uncovered_by_kind,
    })
}

fn is_covered(policies: &PoliciesConfig, r: &Resource) -> bool {
    policies
        .policies
        .iter()
        .any(|p| p.target.matches(&r.kind, &r.labels, &r.tags))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Policy, Rule, Target};
    use std::collections::HashMap;

    fn ttl_policy_for(kind: &str, label_key: &str, label_val: &str) -> Policy {
        let mut sel = HashMap::new();
        sel.insert(label_key.into(), label_val.into());
        Policy {
            id: format!("policy_{kind}_{label_key}"),
            description: None,
            target: Target {
                kind: kind.into(),
                label_selector: sel,
                tag_selector: HashMap::new(),
            },
            rule: Rule::Ttl {
                max_age: "4h".into(),
                action: None,
            },
        }
    }

    #[test]
    fn covered_and_uncovered_partitioned() {
        let policies = PoliciesConfig {
            policies: vec![ttl_policy_for("Namespace", "lifecycle", "ephemeral")],
        };
        let mut covered_ns_labels = HashMap::new();
        covered_ns_labels.insert("lifecycle".into(), "ephemeral".into());
        let resources = ResourcesConfig {
            resources: vec![
                Resource {
                    id: "ns-covered".into(),
                    kind: "Namespace".into(),
                    age: Some("1h".into()),
                    created_at: None,
                    labels: covered_ns_labels,
                    tags: HashMap::new(),
                    storage_class: None,
                },
                Resource {
                    id: "ns-uncovered".into(),
                    kind: "Namespace".into(),
                    age: Some("1h".into()),
                    created_at: None,
                    labels: HashMap::new(),
                    tags: HashMap::new(),
                    storage_class: None,
                },
                Resource {
                    id: "pod-uncovered".into(),
                    kind: "Pod".into(),
                    age: Some("1h".into()),
                    created_at: None,
                    labels: HashMap::new(),
                    tags: HashMap::new(),
                    storage_class: None,
                },
            ],
        };
        let r = run(&policies, &resources).unwrap();
        assert_eq!(r.resources_total, 3);
        assert_eq!(r.resources_covered, 1);
        assert_eq!(r.resources_uncovered.len(), 2);
        assert!(r.coverage_pct > 33.0 && r.coverage_pct < 34.0);
        assert_eq!(r.uncovered_by_kind.len(), 2);
    }
}
