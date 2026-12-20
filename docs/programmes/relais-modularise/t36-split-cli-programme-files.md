+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t33-crate-programme"]
repos = ["relais"]
+++
# Split the production files of cli/programme over 700 lines

## Question

`crates/relais/src/cli/programme.rs` (2332 non-blank production lines) and its children `drive.rs` (2362), `launch.rs` (1063), `notify.rs` (884), `watch.rs` (886) and `watch/roots.rs` (862) are over 700 (t33's count, 2026-12-16). Split them so none exceeds 700, with no behaviour change.

## Look at

- `crates/relais/src/cli/programme.rs` and `crates/relais/src/cli/programme/`.
- `scripts/check-child-cycles.py crates/relais/src/cli` must stay green.

## Answer looks like

Every production file under `cli/programme` is at most 700 non-blank lines, the CLI help output is byte-identical, `cargo test --workspace` passes, and the Resolution lists the new files.

## Resolution

gist: every production file under `cli/programme` is now at most 700 non-blank lines, by move-only splits with no behaviour change.

The baseline was re-measured on origin/main (`programme.rs` 2364, `drive.rs` 3237, `drive/main_red.rs` 861, `launch.rs` 1118, `launches.rs` 844, `notify.rs` 884, `watch.rs` 897, `watch/roots.rs` 863). One commit per phase on one PR (phases 1 and 2 are one commit each, not one per child module). Parents after the split: `programme.rs` 194, `drive.rs` 494, `drive/main_red.rs` 326, `launch.rs` 700, `launches.rs` 392, `notify.rs` 405, `watch.rs` 549, `watch/roots.rs` 407.

New files, with their production non-blank lines (`programme/list.rs` already existed and took the list command):

- `programme/check.rs`: 286
- `programme/claim_cli.rs`: 354
- `programme/drive/eligible.rs`: 267
- `programme/drive/events.rs`: 362
- `programme/drive/main_red/guard.rs`: 553
- `programme/drive/pass.rs`: 418
- `programme/drive/read.rs`: 260
- `programme/drive/runs.rs`: 380
- `programme/drive/start.rs`: 331
- `programme/drive/steps.rs`: 536
- `programme/drive/tick.rs`: 479
- `programme/launch/transcript.rs`: 198
- `programme/launch/viewer.rs`: 237
- `programme/launches/wait.rs`: 466
- `programme/next.rs`: 259
- `programme/notify/notifier.rs`: 326
- `programme/notify/state.rs`: 178
- `programme/render.rs`: 463
- `programme/session.rs`: 407
- `programme/take.rs`: 337
- `programme/watch/actor.rs`: 360
- `programme/watch/roots/resume.rs`: 282
- `programme/watch/roots/runs.rs`: 193

Deviations from the plan: `notify/curl.rs` was not cut (`Curl` stays in `notify.rs`, now 405 lines, under the target); `drive` got two more children than planned (`pass.rs` for the pass entry and its helpers, `runs.rs` for the event-run starts), because `events.rs` alone would have been 703 lines; `launch/` and `watch/` follow the plan's cut. Visibility moved only as far as the new sibling calls need (`pub(super)`, and `pub(in crate::cli::programme::drive)` for the guard methods the pass reads).

Checks on the final tree, after rebasing onto origin/main: `cargo fmt --all -- --check` exit 0; `cargo clippy -p relais --all-targets -- -D warnings` exit 0; `cargo test -p relais --bin relais cli::programme` 194 passed, 0 failed; `scripts/check-child-cycles.py crates/relais/src/cli` exit 0; `scripts/check-module-cycles.py` exit 0. Not rerun on the rebased tree: `cargo test --workspace` and the `--list` comparison, which CI runs on the pushed head. The pre-rebase PR run failed one Windows test (`a_bounded_run_keeps_the_exit_code_the_output_and_the_pass_proof`, which runs `/bin/sh`); the rebase brings in main's `#[cfg(unix)]` gate for it (45eedd6cc). Before the rebase (on d414ea82b, not rerun since): `cargo test --workspace` and clippy with `-D warnings` passed; the `#[test]` function names are unchanged (371 before and after), and no clap definition lives under `cli/programme`, so the help output is untouched. Observed before the rebase: the `--help` of every `programme` subcommand, nested ones included (96 captured files: stdout, stderr and exit code for each of 28 subcommands and their help), and `programme list --json`, `programme check` on a bad ticket and `programme next` with nothing to do, captured with `COLUMNS=100 NO_COLOR=1 LC_ALL=C TZ=UTC`, an empty HOME and a fixture repository, from a debug build of origin/main and of this branch: `diff -r` is empty. Before the rebase, `scripts/check-move-only.py` read phases 3-8 as move-only (visibility lines only) and phases 1-2 as not, because their children add `use` lines and widen visibilities. Before the rebase, the sorted test list (`cargo test --workspace -- --list`, 4533 tests) of the merge base and of this branch differs in 5 module paths only (five tests now under `cli::programme::render::tests`); the set of test names is the same.

