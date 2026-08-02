//! Policy evaluation. Pure function: given policies + resources + `now`,
//! produce a deterministic action plan.

use anyhow::Result;
use chrono::{DateTime, Utc};
use forge_core::duration::humanize;
use serde::Serialize;

use crate::policy::{ParsedRule, Policy, PoliciesConfig, TtlAction};
use crate::resource::{Resource, ResourcesConfig};

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub actions: Vec<PlannedAction>,
    pub resources_evaluated: usize,
    pub policies_evaluated: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedAction {
    pub policy_id: String,
    pub resource_id: String,
    pub kind: String,
    #[serde(flatten)]
    pub action: Action,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Delete,
    Notify,
    TransitionStorage { from: String, to: String },
    Expire,
}

impl Plan {
    pub fn render_human(&self) -> String {
        let mut lines = vec![format!(
            "plan: {} actions across {} policies × {} resources",
            self.actions.len(),
            self.policies_evaluated,
            self.resources_evaluated,
        )];
        if self.actions.is_empty() {
            lines.push("  (no actions — fleet within lifecycle bounds)".to_string());
        } else {
            for a in &self.actions {
                lines.push(format!(
                    "  {:18}  {:40}  ({})  — {}",
                    render_action_verb(&a.action),
                    a.resource_id,
                    a.policy_id,
                    a.reason,
                ));
            }
        }
        lines.join("\n")
    }
}

fn render_action_verb(a: &Action) -> String {
    match a {
        Action::Delete => "delete".to_string(),
        Action::Notify => "notify".to_string(),
        Action::TransitionStorage { from, to } => format!("transition {from}->{to}"),
        Action::Expire => "expire".to_string(),
    }
}

pub fn run(policies: &PoliciesConfig, resources: &ResourcesConfig, now: DateTime<Utc>) -> Result<Plan> {
    // Parse each policy's rule once.
    let mut parsed: Vec<(&Policy, ParsedRule)> = Vec::with_capacity(policies.policies.len());
    for p in &policies.policies {
        parsed.push((p, p.rule.parse()?));
    }

    let mut actions = Vec::new();
    for r in &resources.resources {
        for (policy, parsed_rule) in &parsed {
            if !policy.target.matches(&r.kind, &r.labels, &r.tags) {
                continue;
            }
            actions.extend(evaluate_one(policy.id.as_str(), parsed_rule, r, now));
        }
    }

    Ok(Plan {
        actions,
        resources_evaluated: resources.resources.len(),
        policies_evaluated: parsed.len(),
    })
}

fn evaluate_one(
    policy_id: &str,
    rule: &ParsedRule,
    r: &Resource,
    now: DateTime<Utc>,
) -> Vec<PlannedAction> {
    let age = match r.age_seconds(now) {
        Some(a) => a,
        None => return vec![],
    };
    match rule {
        ParsedRule::Ttl { max_age_s, action } => {
            if age > *max_age_s {
                let act = match action {
                    TtlAction::Delete => Action::Delete,
                    TtlAction::Notify => Action::Notify,
                };
                vec![PlannedAction {
                    policy_id: policy_id.to_string(),
                    resource_id: r.id.clone(),
                    kind: r.kind.clone(),
                    action: act,
                    reason: format!("age {} > ttl {}", humanize(age), humanize(*max_age_s)),
                }]
            } else {
                vec![]
            }
        }
        ParsedRule::Expiry { max_age_s } => {
            if age > *max_age_s {
                vec![PlannedAction {
                    policy_id: policy_id.to_string(),
                    resource_id: r.id.clone(),
                    kind: r.kind.clone(),
                    action: Action::Expire,
                    reason: format!("age {} > expiry {}", humanize(age), humanize(*max_age_s)),
                }]
            } else {
                vec![]
            }
        }
        ParsedRule::StorageLifecycle {
            transitions,
            expire_s,
        } => {
            let mut out = vec![];
            // Storage class transitions: find the latest transition the resource is eligible for
            // given its current class + age.
            for t in transitions {
                let current_class = r.storage_class.as_deref().unwrap_or("");
                if current_class == t.from && age > t.after_s {
                    out.push(PlannedAction {
                        policy_id: policy_id.to_string(),
                        resource_id: r.id.clone(),
                        kind: r.kind.clone(),
                        action: Action::TransitionStorage {
                            from: t.from.clone(),
                            to: t.to.clone(),
                        },
                        reason: format!(
                            "age {} > transition-after {}",
                            humanize(age),
                            humanize(t.after_s)
                        ),
                    });
                }
            }
            if let Some(exp) = expire_s
                && age > *exp
            {
                out.push(PlannedAction {
                    policy_id: policy_id.to_string(),
                    resource_id: r.id.clone(),
                    kind: r.kind.clone(),
                    action: Action::Expire,
                    reason: format!("age {} > expire {}", humanize(age), humanize(*exp)),
                });
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Policy, Rule, Target};
    use crate::resource::Resource;
    use chrono::Utc;
    use std::collections::HashMap;

    fn ns_resource(id: &str, age: &str, lifecycle: &str) -> Resource {
        let mut labels = HashMap::new();
        labels.insert("lifecycle".into(), lifecycle.into());
        Resource {
            id: id.into(),
            kind: "Namespace".into(),
            age: Some(age.into()),
            created_at: None,
            labels,
            tags: HashMap::new(),
            storage_class: None,
        }
    }

    fn ttl_policy() -> Policy {
        let mut label_selector = HashMap::new();
        label_selector.insert("lifecycle".into(), "ephemeral".into());
        Policy {
            id: "ephemeral_ttl".into(),
            description: None,
            target: Target {
                kind: "Namespace".into(),
                label_selector,
                tag_selector: HashMap::new(),
            },
            rule: Rule::Ttl {
                max_age: "4h".into(),
                action: None,
            },
        }
    }

    #[test]
    fn ttl_fires_when_over_age() {
        let policies = PoliciesConfig {
            policies: vec![ttl_policy()],
        };
        let resources = ResourcesConfig {
            resources: vec![
                ns_resource("over", "5h", "ephemeral"),
                ns_resource("under", "1h", "ephemeral"),
                ns_resource("wrong_label", "5h", "permanent"),
            ],
        };
        let plan = run(&policies, &resources, Utc::now()).unwrap();
        assert_eq!(plan.actions.len(), 1);
        assert_eq!(plan.actions[0].resource_id, "over");
        assert_eq!(plan.actions[0].action, Action::Delete);
    }

    #[test]
    fn storage_lifecycle_transitions_at_thresholds() {
        let policies = PoliciesConfig {
            policies: vec![Policy {
                id: "log_lifecycle".into(),
                description: None,
                target: Target {
                    kind: "s3_bucket".into(),
                    label_selector: HashMap::new(),
                    tag_selector: HashMap::new(),
                },
                rule: Rule::StorageLifecycle {
                    transitions: vec![
                        crate::policy::StorageTransition {
                            from: "STANDARD".into(),
                            to: "GLACIER_IR".into(),
                            after: "30d".into(),
                        },
                        crate::policy::StorageTransition {
                            from: "GLACIER_IR".into(),
                            to: "DEEP_ARCHIVE".into(),
                            after: "180d".into(),
                        },
                    ],
                    expire: Some("7y".into()),
                },
            }],
        };
        let resources = ResourcesConfig {
            resources: vec![
                Resource {
                    id: "fresh_bucket".into(),
                    kind: "s3_bucket".into(),
                    age: Some("10d".into()),
                    created_at: None,
                    labels: HashMap::new(),
                    tags: HashMap::new(),
                    storage_class: Some("STANDARD".into()),
                },
                Resource {
                    id: "old_standard".into(),
                    kind: "s3_bucket".into(),
                    age: Some("60d".into()),
                    created_at: None,
                    labels: HashMap::new(),
                    tags: HashMap::new(),
                    storage_class: Some("STANDARD".into()),
                },
                Resource {
                    id: "old_glacier".into(),
                    kind: "s3_bucket".into(),
                    age: Some("200d".into()),
                    created_at: None,
                    labels: HashMap::new(),
                    tags: HashMap::new(),
                    storage_class: Some("GLACIER_IR".into()),
                },
                Resource {
                    id: "ancient".into(),
                    kind: "s3_bucket".into(),
                    age: Some("8y".into()),
                    created_at: None,
                    labels: HashMap::new(),
                    tags: HashMap::new(),
                    storage_class: Some("DEEP_ARCHIVE".into()),
                },
            ],
        };
        let plan = run(&policies, &resources, Utc::now()).unwrap();
        // fresh_bucket: no action
        // old_standard: transition STANDARD -> GLACIER_IR
        // old_glacier: transition GLACIER_IR -> DEEP_ARCHIVE
        // ancient: expire
        assert_eq!(plan.actions.len(), 3);
        let mut by_id: Vec<_> = plan.actions.iter().map(|a| (a.resource_id.as_str(), &a.action)).collect();
        by_id.sort_by_key(|t| t.0);
        assert!(
            matches!(by_id[0], ("ancient", Action::Expire))
        );
        assert!(matches!(by_id[1].1, Action::TransitionStorage { from, to } if from == "GLACIER_IR" && to == "DEEP_ARCHIVE"));
        assert!(matches!(by_id[2].1, Action::TransitionStorage { from, to } if from == "STANDARD" && to == "GLACIER_IR"));
    }

    #[test]
    fn no_age_no_action() {
        let policies = PoliciesConfig {
            policies: vec![ttl_policy()],
        };
        let mut r = ns_resource("noage", "0s", "ephemeral");
        r.age = None;
        r.created_at = None;
        let resources = ResourcesConfig {
            resources: vec![r],
        };
        let plan = run(&policies, &resources, Utc::now()).unwrap();
        assert!(plan.actions.is_empty());
    }
}
