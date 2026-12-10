+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/greenlift-verify/src/verify/mod.rs` along its jobs

## Question

`crates/greenlift-verify/src/verify/mod.rs` holds 2518 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10), against the
Destination's ceiling of 700. t01 counted its jobs: acceptance gaps and verdicts 1175, command run, retry and JUnit 473, profile and setup 266, input classification 191, the amont hook inventory, attestation and waivers 522, the toolchain and baseline cache 393, receipt and review records 266, the verification worktree 83 (t01's counts, taken before the crate cut).
t01 found that the amont-hook and toolchain jobs (915) are separate from verdict settlement. t20 may also want this split; coordinate through its Resolution if it has landed.
Split it into child modules, one per job or per group of jobs, so that no
file the split leaves is over 700 non-blank production lines. Each split
must hide something its callers no longer need to know (ADR-0089: a split
that only moves lines to clear the mark is not an answer). Behaviour does not
change. The split may change a crate's internal paths but not its public
items, unless a caller outside the crate already reaches them through a
re-export kept at the old path.

## Look at

- t01's section "Large files, non-test lines per job" (`t01-coupling-map.md`).
- `crates/greenlift-verify/src/verify/mod.rs` and its inline `#[cfg(test)] mod tests`; the tests move with the
  code they test.
- The `holds-until:` waivers in it (`grep -n holds-until crates/greenlift-verify/src/verify/mod.rs`): remove
  the ones the split answers.
- `code.size-signals` (decisions ADR-0089), through `greentopo resolve`.

## Answer looks like

- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is says why, with a `holds-until:` waiver.
- `cargo check --all-targets`, `cargo fmt --check` and
  `python3 scripts/check-module-cycles.py` pass, and the crate's test count
  is unchanged before and after the split.
- The Resolution lists the new modules with their line counts, and the
  waivers removed.

## Resolution

gist: `verify/mod.rs` is cut into `settle`, `run`, `amont`, `baseline` and `receipt`, each hiding its own helpers; the largest file is `run.rs` at 630 non-blank production lines.

`crates/greenlift-verify/src/verify/mod.rs` went from 2518 non-blank production lines to 536. Plan: `docs/plans/2026-12-10-split-verify-mod.md`. Non-blank production lines (`production_lines` of `scripts/check-module-cycles.py`), measured on the committed cut:

| File | Job | Lines | Hides |
|---|---|---|---|
| `verify/mod.rs` | errors, `CheckOutcome`, `VerificationReport`, `Verified`, integration gaps, input classification, the verification worktree, re-exports | 536 | (keeps what has no private item) |
| `verify/settle.rs` | acceptance gaps, report verdicts, criterion settlement, independence | 573 | `NamedTest`, `find_named_test`, the verdict line parsing |
| `verify/run.rs` | one check's process, timeout rerun, retries, log follow, JUnit read, profile and setup runs | 630 | `run_attempt`, `run_with_retries`, `wait_following`, `log_tail`, the JUnit lookup, `check_command`, `PERMISSION_MODE_ENV` |
| `verify/amont.rs` | hook inventory, attestation, waivers | 376 | `covers_gate` |
| `verify/baseline.rs` | toolchain and the baseline cache | 282 | the on-disk `Entry`, `StoredOutcome`, `Skipped`, budgets, meaning version |
| `verify/receipt.rs` | receipt and review records | 163 | `change_kind`, the `is_not_recorded` serde helpers |

- **Each child names what it takes from `verify`** in one `use super::{…}` list, so the edges between jobs are written down (`settle` uses `run`'s `check_label`, `amont` its `repo_command`); none uses a glob. **Public paths kept** by one glob re-export per child (`pub use settle::*;` …): a glob cannot drop a public item, and `ambiguous_glob_reexports` under `-D warnings` refuses a clash. Only `repo_command` became `pub(super)` (amont spawns through it); `LIST_FORMATS` keeps its `pub(crate)` reach through the glob.
- **Setup, input classification and the worktree are not files of their own**: none has a private item, so a file would only move lines (ADR-0089). Setup sits in `run`, beside the machinery it calls.
- **Tests moved with their code**: the 86 inline tests (the file's `#[test]` text count of 90 includes 4 inside string fixtures) are now 11 in `mod.rs`, 21 `settle`, 28 `run`, 7 `amont`, 10 `baseline`, 9 `receipt`; shared fixtures are `pub(super)` in `mod.rs`'s `mod tests`. `terminal_tests` stays declared in `mod.rs`.
- **Code moved unchanged**: the sorted production lines before and after differ only in a multi-line `use` block.
- **Waivers removed: none.** The one `holds-until:` in the old file (the heartbeat's `worker_events: 0`, now `run.rs`) is about worker waits, not size, so it stays.
- **t20** (rebuild target lever) is open and does not touch this file: nothing to coordinate.
- **Function-length waivers added**: `run_attempt` (219 lines) and `acceptance_gaps` (117) moved whole and the commit gate's `greenspotter-size` flags them in their new files, so each carries a `holds-until: 2027-03-01 (greenspotter-size, …)` naming its length and the change that ends it, as t17's cut did.
- **Checks:** `cargo check --all-targets`, `cargo clippy --all-targets -D warnings` and `cargo fmt --check` clean on the crate; `check-module-cycles.py` no cycle; `cargo test -p greenlift-verify --lib` 234 passed, 2 ignored, the same 236 test names as `origin/main`; rustdoc of `verify/` loses no page of `origin/main`'s (it adds redirect stubs under the private child modules); no child's public name is shadowed in `mod.rs`.

