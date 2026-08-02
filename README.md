# lifecycle-forge

Declarative lifecycle policies for cloud + Kubernetes resources — **open source under MIT**.

`lifecycle-forge` is Wave 2's first tool in the FinOps forge distribution.
It evaluates a bundle of declarative lifecycle policies (TTL, expiry,
storage-class transitions) against an inventory of resources and emits a
deterministic action plan. v0.1 is plan-only: it produces the plan, doesn't
invoke cloud APIs. The plan is auditable, diffable, and CI-friendly.

## Why

A FinOps program that has to run a "cleanup project" every six months has
an architectural failure, not a discipline failure. Lifecycle is a property
that should live at creation time — TTL annotations, retention policies,
expiry windows declared with the resource, enforced by automation. This tool
is the enforcement layer: it reads the declarative policies, reads the
resource inventory, says what should happen, and exits non-zero if anything
needs doing — so a CI run, a controller loop, or an operator session can
all consume the same answer.

## Rule types in v0.1

| Rule | Use case |
| --- | --- |
| `ttl` | Ephemeral namespaces / test pods / scratch resources — delete after N |
| `expiry` | Snapshots, backups — delete after N |
| `storage_lifecycle` | Tiered storage (Standard → IA → Glacier → Deep Archive → expire) |

## Public framework / private config boundary

| What | Where | License |
| --- | --- | --- |
| Binary, policy/resource/eval code, reference policy bundles | pleme-io — public | MIT |
| Real namespace names, real bucket names, real selectors that name specific orgs | Org's private repo | Proprietary |

The reference bundle in `configs/default.yaml` uses fictional placeholders.

## Install

```bash
cargo build --release
./target/release/lifecycle-forge --help

# via Nix (after publish)
nix run github:pleme-io/lifecycle-forge -- --help
```

## Usage

```bash
# Evaluate; exits 1 if any action is planned (so CI catches drift)
lifecycle-forge eval \
  --policies  policies.yaml \
  --resources resources.yaml

# Same, JSON
lifecycle-forge eval --policies policies.yaml --resources resources.yaml --format json

# What's NOT covered by any policy?
lifecycle-forge audit --policies policies.yaml --resources resources.yaml

# Inspect a single policy
lifecycle-forge policy print --policies policies.yaml audit_log_bucket_lifecycle
lifecycle-forge policy list  --policies policies.yaml
```

## Policy format

```yaml
policies:
  - id: ephemeral_namespace_ttl
    description: Delete ephemeral namespaces after 4h.
    target:
      kind: Namespace
      label_selector:
        lifecycle: ephemeral
    rule:
      type: ttl
      max_age: 4h
      action: delete       # default; alternative: notify

  - id: audit_log_bucket_lifecycle
    target:
      kind: s3_bucket
      tag_selector:
        cost_center: cc-observability
    rule:
      type: storage_lifecycle
      transitions:
        - { from: STANDARD,   to: GLACIER_IR,   after: 30d }
        - { from: GLACIER_IR, to: DEEP_ARCHIVE, after: 180d }
      expire: 7y

  - id: snapshot_expiry
    target:
      kind: rds_snapshot
      tag_selector:
        automated: "true"
    rule:
      type: expiry
      max_age: 30d
```

## Resource format

```yaml
resources:
  - id: k8s/ns/exp-0123
    kind: Namespace
    age: 5h                          # human duration, OR `created_at` timestamp
    labels: { lifecycle: ephemeral }
    tags: {}
  - id: aws/s3/log-bucket-old-std
    kind: s3_bucket
    age: 60d
    tags: { cost_center: cc-observability }
    storage_class: STANDARD
```

Duration units: `s`, `m`, `h`, `d`, `w`, `mo` (30d), `y` (365d).

## Roadmap (post-v0.1)

- Direct K8s integration (read namespaces / pods / PVCs via `kube-rs`,
  output as resource inventory).
- Direct cloud inventory (S3 buckets via the `attribution-forge`-shaped
  CSV ingest path, or via SDKs as feature flag).
- Apply mode (`apply` subcommand that actually calls the cloud/K8s API
  to enact a plan, with confirm + dry-run gates).
- Notify-action plumbing (Slack / ntfy / email).
- Anomaly hook — emit events to attribution-forge's sink so trends are
  queryable.

## License

MIT — see `LICENSE`.
