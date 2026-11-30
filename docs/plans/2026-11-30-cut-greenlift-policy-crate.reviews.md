# Full reviews: Cut the greenlift-policy crate

All seats on sonnet-5-5. Round 1 on body b27d51d33925, round 2 on a2365c7188b0.

## Round 1 (all approve-with-changes)
- **architect** (29k, 22 s): 1 medium, split test is a conversion under ADR-0040, so move it whole: accepted. 2 medium, give a reason for each widened `pub`: accepted. 3 low, cross-crate fixture path: rejected, because relais is a binary built only from this workspace. 4 low, exempt dev-dependencies from the feature check: accepted.
- **backend** (31k, 25 s): 1 medium, give the reasons for leaving out po and python: accepted. 2 medium, split assertions: superseded, the test is no longer split. 3 low, grouped-import grep: accepted. 4 low, `toml_edit` stays in relais: accepted. 5 low, a pass bar for the rebuild and the Compiling-lines check: accepted.
- **unix** (26k, 13 s): 1 low, read exit status without a pipe and capture stderr: accepted. 2 low, an unparsable manifest gives exit 1: accepted. 3 low, grep exit semantics: accepted.
- **po** (26k, 18 s): 1 high, name the rebuild baseline, target and rollback: accepted in part, with no revert line because the cut is structural. 2 medium, split assertions: superseded. 3 medium, an Outcome table: accepted. 4 low, main CI after merge: folded in, since the merge waits for the Windows leg.
- **lang:rust** (35k, 28 s): 1 high, dev-dependency on core with `testing` and a standalone `cargo test -p`: accepted. 2 medium, that is the only dev-dependency: accepted. 3 medium, dependency removal: superseded by backend 4. 4 low, test name and count: superseded. 5 low, a `testing` feature for `cfg(test)` items: accepted.
- **tui** (31k, 33 s): 1 medium, mutation stderr names the path and has a count line: accepted. 2 medium, exact summed counts: accepted, with no +1 now. 3 low, the docstring: accepted. 4 low, a background commit with a log: accepted.
- **lang:python** (39k, 41 s): 1 medium, parse manifests with tomllib in every form and name the member's manifest: accepted. 2 low, more mutations and the module count: accepted. 3 low, docstring and SRCS comment: accepted.

## Round 2
- **architect** approve (35k, 8 s): all resolved; 3 rejection accepted.
- **backend** approve-with-changes (43k, 17 s): all resolved. 6 medium, re-read the baseline on the base commit: carried. 7 low, grep wording: carried.
- **lang:python** approve (46k, 13 s): all resolved. 4 low, a mutation for an unparsable manifest with no Traceback: carried.
- **po** approve (32k, 9 s): all resolved.
- **lang:rust** approve-with-changes (42k, 16 s): all resolved. 6 low, the loop may widen more than four items: carried. 7 low, exit 1 when `tomllib` is missing: carried. 8 low, re-read the baseline: carried.
- **tui** approve-with-changes (37k, 10 s): 1 low, layout-level mutations return early with no count line: carried.
- **unix** approve-with-changes (32k, 11 s): 3 low, grep exit 2 must fail (require exactly 1, plus a positive control): carried.

## Carried into implementation
1. Re-read the baseline. `origin/main`'s code tree (`*.rs`, `*.toml`, `Cargo.lock`) is identical to t08's tested branch tip, so its 3355 passed and 5 ignored stand as the base count.
2. Layout-level mutations end with no count line.
3. A mutation for an unparsable manifest, with no Traceback, and an `ImportError` guard for `tomllib`.
4. Grep checks require exit 1 exactly, plus a positive control.
5. The `pub` list is whatever `cargo check` forces.
