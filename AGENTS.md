# AGENTS.md

See `CLAUDE.md` for the full design rationale.

## Quick rules

- The `Plan` JSON shape (in `src/eval.rs`) is the API contract for
  downstream consumers (apply tool, CI gate, dashboards). Semver-relevant.
- `now` is injected into evaluation. Don't reach for `Utc::now()` inside
  the eval/audit modules; tests rely on the pin.
- TTL action defaults to `delete`; alternative is `notify`. Add new
  actions sparingly and update the `Action` enum + `render_action_verb`
  together.
- Tests live alongside their module via `#[cfg(test)]`. Add tests for
  every new rule type and every new action.
- Edition 2024, Rust 1.89+. Let-chains used where they tighten code.
- No real organization-specific values in this public repo, ever.
