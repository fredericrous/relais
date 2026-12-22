---
status: approved
branch: prog/homelab-offload/t62-actor-denial-source-parser
repos: [relais]
ticket: relais:homelab-offload/t62-actor-denial-source-parser
plan-id: p-01MA8AKSA0ACRC9MBYQY1BWCWA
---
# relais reads an actor's denials from the gateway log

## Review panel

none — approve if a pure, tested parser with no consumer yet is the right size.
📍 relais · 1 phase · next: implementation review and push. Panel: backend, lang:rust, architect, po, tui, unix (sonnet-5-5).
**Changed by review:** `log_origin` required; `DenialCoverage` rename; `Query` fields and untimed-line rule stated.
**Verdicts:** 6 approve-with-changes; rejected: typed reasons, raw-line retention (no consumer); remove 0, merge 0.

## Goal

Give the coverage model an actor source (t51's coverage rule; the model is not in relais yet, so the enum here is local to the module and named `DenialCoverage`, apart from `hook::gather::Coverage`): parse the
`atenet-egress` log for one actor's SAN and return verified denials, a
suspected NXDOMAIN count, and a coverage that is never Complete and Unknown
on the conditions t51 lists.



## Phase 1: the parser

Files: `crates/relais/src/actor_denials.rs`, `crates/relais/src/lib.rs` (`pub mod actor_denials;`), `docs/programmes/homelab-offload/t62-actor-denial-source-parser.md`.

1. New module `crates/relais/src/actor_denials.rs`, a pure function
   `read(&Query, Result<&str, &str>) -> ActorDenials`; no I/O, so the
   coordinator's later `kubectl logs` read feeds it text.
2. Verified: JSON `chain":"denied"`; JSON `status":403` with a null or absent
   `upstream` and `details` not `via_upstream`; and t46's `[egress]
   code=403 peer_san=<san>` form (exact SAN). A 403 with an upstream or
   `via_upstream` is not counted.
3. Suspected: count of `Could not resolve host`/`NXDOMAIN` lines in the
   actor's own output. Coverage is `Incomplete` at best.
4. `Query` holds `actor_san`, `run_start`, `run_end`, `log_origin` (the pod's
   creation time, required: a quiet gateway's first line is legitimately late),
   `actor_output` and `actor_saw_allowed_call`. JSON lines are parsed with
   serde_json and the SAN compared whole (a prefix SAN does not match);
   `[egress]` fields are whitespace-delimited. Malformed or truncated lines are
   skipped. A line with no timestamp counts as in the window (the t46 form
   may carry none), pinned by a test. Unknown wins over Incomplete.
   Unknown: read failed; pod/log origin later than the run's start; no line
   for the SAN while the actor's output shows an allowed call.
5. Tests: the three lines quoted in t51, `via_upstream` not counted, read
   failure, late log start, window (start and `run_end`), prefix-SAN, untimed and malformed lines, `[egress]` form.

## Non-goals

The module has no consumer yet: its value lands when the coordinator's log read (t51 follow-up 2) feeds it. No `kubectl` call, no RBAC Role (t51 follow-up 2), no report wiring: the module is pure and unused until the coordinator reads the log.

## Code review
- relais: none — backend and lang:rust ran by brief path on two trees (findings filed as follow-ups); the hook cannot read a brief given by path, and pasting 170 kB per reviewer is not worth a pure module

## Verification

`cargo test -p relais --lib actor_denials`; the repository's checks via
`amont run`.

## Full reviews (reference)

Round 1: backend, lang:rust, architect, po, tui, unix, all approve-with-changes.
High: the first-line fallback for the log origin (accepted: origin required) and
the missing consumer/acceptance (accepted as a stated non-goal).

<!-- panel: repos=relais adds=lang:rust -->
