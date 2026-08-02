# lifecycle-forge — Claude / agent guidance

## What this repo is

`lifecycle-forge` is the **enforcement layer** of the FinOps forge distribution.
The architectural-foundation A8 ("lifecycle as architecture") becomes
operational here: declarative policies describe what should happen to
resources over time; the binary checks reality against that contract.

**Open source under MIT.** Generic framework; org-specific selectors live
in a private overlay repo. No real-org names in this repo.

## Architecture in one paragraph

A policy bundle (YAML) is a list of `Policy` records: each has an `id`, a
`target` (kind + label/tag selectors), and a `rule` (one of three types:
`ttl`, `expiry`, `storage_lifecycle`). A resources file (YAML) is a list
of resources: `id`, `kind`, `age` (or `created_at`), `labels`, `tags`,
optional `storage_class`. The `eval` subcommand parses both, iterates
resources × matching policies, and emits a deterministic action plan
(delete / expire / transition-storage / notify) keyed by `(policy_id,
resource_id)`. The `audit` subcommand answers the dual question: which
resources match no policy at all? That's the "drift" surface.

## Module map

- `src/main.rs` — clap CLI.
- `src/duration.rs` — tiny inline human-duration parser (`5h`, `30d`,
  `1mo`, `1y`). No external crate dependency. Round-tripping via
  `humanize` is tested.
- `src/policy.rs` — `PoliciesConfig`, `Policy`, `Target`, `Rule`. The
  `Target::matches` method is the core selector predicate. `Rule::parse`
  produces a cached `ParsedRule` so durations parse once, not per
  resource.
- `src/resource.rs` — `ResourcesConfig`, `Resource`, `age_seconds(now)`.
  Age handling: `age` string wins over `created_at` timestamp; negative
  ages clamp to zero.
- `src/eval.rs` — the planner. Pure function over
  `(policies, resources, now)` → `Plan`. Easy to test deterministically
  by injecting `now`.
- `src/audit.rs` — coverage analysis (which resources have NO policy
  match).

## Invariants

1. **`now` is injected** — no `Utc::now()` inside eval/audit. Tests pin
   `now`; the main binary passes `Utc::now()` once at the top.
2. **Per-resource errors aren't fatal** — a resource with no `age` and
   no `created_at` produces no actions for that resource. The plan
   still runs for everyone else.
3. **Selectors are AND** — a target's `label_selector` AND
   `tag_selector` are both required (each key/value must match).
   Disjunction is achieved by multiple policies.
4. **Default action is `delete`** for TTL rules. Setting
   `action: notify` is for "alert me, don't auto-delete" workflows.
5. **`eval` exits non-zero when any action is planned.** `audit`
   exits non-zero when coverage drops below 95%. These shapes are
   CI-friendly.

## When extending

- **New rule type** — add a variant to `Rule` (the YAML enum) and the
  matching variant to `ParsedRule`. Handle it in `eval::evaluate_one`.
  Add tests in `eval::tests`.
- **New action kind** — add to `Action` enum, handle in
  `render_action_verb`. Update tests.
- **Direct K8s / cloud inventory** — new module (`inventory.rs`) that
  produces a `ResourcesConfig`. Add a flag/subcommand to feed it.
- **Apply mode** — new subcommand `apply` that consumes a plan and
  invokes the target API. Strict dry-run + confirm gates required.

## Don't

- Don't commit any organization-specific selectors to this repo.
  Examples use fictional names only.
- Don't add cloud SDK dependencies to the base crate. v0.1 is
  inventory-in / plan-out; SDKs go behind feature flags later.
- Don't break the `Plan` JSON shape — it's the API contract between
  this tool and any downstream consumer (apply tool, CI gate,
  dashboard).
- Don't conflate "policy matches" with "action fires" — a policy can
  match a resource but produce zero actions (resource is within
  bounds). The audit command depends on the distinction.
