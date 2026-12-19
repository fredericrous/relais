+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Give the main CI source a typed error

## Question

Filed from the main-red guard's implementation review (lang:rust, medium).
`CiSource` in `crates/greenlift-programme/src/programme/main_ci.rs` returns
`Result<_, String>`. Every failure (no `gh`, no auth, timeout, interrupt,
bad JSON, non-GitHub remote) reaches the guard as text, so the guard cannot
tell an interrupt from an outage: an interrupted read is cached as
`Unknown` for the 5 min TTL. Should `CiSource` return a `CiError` enum, and
does the guard then skip the cache write for an interrupt and give each
kind its own hint?

## Look at

- `crates/greenlift-programme/src/programme/main_ci.rs`: `CiSource`,
  `read_verdict`, `Verdict::Unknown`.
- `crates/relais/src/cli/programme/ci_gh.rs`: `GhCiSource`, `run_timed`,
  `add_auth_hint`.

## Answer looks like

A `CiError` enum (`Missing`, `Auth`, `Timeout`, `Interrupted`, `Parse`,
`NotGitHub` or similar) with a `Display` that keeps today's hint text, the
trait and both sources changed, and a test that an interrupted read writes
no cache file.
