# lifecycle-forge examples

Run from the **repo root**:

```bash
cargo build --release
BIN=./target/release/lifecycle-forge

# 1. List policies
$BIN policy list --policies examples/policies.yaml

# 2. Evaluate policies against the sample inventory (exits 1 with actions planned)
$BIN eval \
  --policies  examples/policies.yaml \
  --resources examples/resources.yaml

# 3. Same, JSON output, no failure exit
$BIN eval \
  --policies  examples/policies.yaml \
  --resources examples/resources.yaml \
  --format json --no-fail

# 4. Audit: which resources have no policy coverage?
$BIN audit \
  --policies  examples/policies.yaml \
  --resources examples/resources.yaml
```

The sample inventory is laid out to exercise each rule type — TTL fire +
no-fire, expiry, multi-stage storage transitions, and final expire — and
includes deliberately uncovered resources so the audit command has
something useful to report.

All names are fictional. Real overlays live in a separate private repo.
