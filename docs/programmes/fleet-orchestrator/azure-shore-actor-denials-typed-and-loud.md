+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais's actor denial source says what it skipped, in typed variants

Moved from homelab-offload t65 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t62 landed `relais::actor_denials::read` (PR #1238). Its backend and Rust
code reviews raised findings that were left unfixed:

- Malformed lines and lines with an unreadable time are skipped without a
  trace. Count them and name the count in the `Incomplete` text.
- When coverage is Unknown because the log starts after the run or the SAN
  has no line, the `verified` denials already read are emptied. Keep them.
- The coverage reasons are free text and the read error is a
  `Result<&str, &str>`. Replace both with typed variants.
- A line's time is modelled as two options. Model it as absent, unreadable,
  or at a time T.
- Missing tests: a 403 with a non-null `upstream` but empty `details`, and an
  `[egress]` line with an unreadable time.
- From t64's probe (2026-12-22, Substrate v1.1.0): a refused TCP attempt that
  is not HTTP leaves two JSON forms the parser does not count. A ClientHello
  that gets no reply is `leg":"clienthello"`, `chain":null`, `flags":"NR"`
  (count it as a denial). A non-HTTP byte stream on a port is status 400,
  `details":"http1.codec_error"`, `authority":null`; its port is on the
  `[egress]` line beside it. Count both, taking the target from that line.
- `bad address` is a failed lookup. Count it with the NXDOMAIN lookups, not as
  an unknown line.
- From flat-oyster's probe (2026-12-23): a refused `tlsPassthrough`
  connection to a blocked address (`leg":"passthrough"`, `flags":"UH"`, no
  status) counts as nothing. Count it as a denial.

## Look at

- `crates/relais/src/actor_denials.rs` (or wherever `actor_denials` lives on
  main) and its tests.
- t62's Resolution, and t51's "Coverage rule".

## Answer looks like

The module skips no line silently, keeps verified denials under Unknown,
uses typed reasons and a three-state time, and has the two new tests;
`cargo test -p relais --lib actor_denials` passes.

## Handoff

2026-12-23, held only because run `run-6634fd14dfb0d-b455` ended
`blocked (env_missing)`: its gate failed on
`a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun`
(`crates/relais/tests/programme_drive.rs:1311`), which the worker saw fail 5 of 9
runs with `actor_denials.rs` at `HEAD`.

The work is complete on this branch: its candidate was applied, the third form
from flat-oyster added, 31 module tests pass, and the live-log check of the plan
passed. Plan: `docs/plans/2026-12-23-actor-denials-typed-and-loud.md`.

Next: merge. Open the pull request, merge on green, then write the Resolution
(`gist:`) and set `status = "closed"`.

leftovers:
- file: `a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun` in `crates/relais/tests/programme_drive.rs` fails intermittently on main (5 of 9 runs under load).
