---
status: done
branch: prog/fleet-orchestrator/t48-tick-reclaims-disk-to-floor
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t48-tick-reclaims-disk-to-floor
plan-id: p-01MA0DD751KVH46JNYQAX1D03V
---
# The tick reclaims disk to the floor

## Review panel

👉 **Decide:** none — approve if reclaim before the page, over a three-source allowlist, closes t48.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** open-file probe on every candidate, recursive age, intent/done ledger, output and exit contract, flock.
**Verdicts:** 4 approve (delta); 8 medium carried into implementation (budget, signals, tick log line); words 465 → 870 (×1.87, fixes exempt); remove 0, merge 0.

## Goal

Under the free-space floor the tick frees regenerable space itself, until free space reaches floor + `CLEAR_MARGIN`, and pages `disk_low` only when it could not. Goal G-ticket: "free regenerable space without destroying the machine": it never touches work, a live session's files, or anything a tool cannot rebuild.

## Non-goals

- `~/Library/Caches` wholesale, Docker/OrbStack, Xcode simulators, any git object store, untracked non-build files in a worktree.
- Finished run worktrees under `~/.local/state/relais/worktrees/` (no run-liveness probe exists here; filed as a follow-up).

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- New module `greenlift_programme::programme::reclaim`: a pure engine over `Step`s (a `RemoveDir` of a directory or regular file, or a tool `Command`, each with a source name, a guard path and an estimate) and a `Host` (free-space reading, process table, execution). Sources run in allowlist order; the engine re-reads free space after every step and stops once it reaches the target (floor + `CLEAR_MARGIN`); a dry run adds each estimate to the reading instead.
- Allowlist (the engine runs (1), then (3), then (2): measured on this machine the cleaners yield more than tmp): (1) `target/` of linked worktrees whose `greenbelay board --json` owner state reads `gone`, with `Cargo.toml` beside it and no file in the tree modified for an hour; (2) aged top-level entries of `/private/tmp` and `$TMPDIR` (newest mtime anywhere inside older than 3 days, owned by the user, regular file or directory only, not a symlink, no `.git` within four levels, not `claude-*` or `com.apple.*`, not a registered worktree or its ancestor); (3) tool cleaners when the binary is on PATH: `cargo cache --autoclean` (needs `cargo-cache`), `npm cache clean --force` (npm's own cleaner; the cache is rebuilt on demand), `pnpm store prune`, `uv cache prune`, `go clean -cache`, `brew cleanup -s`. "Never force" applies to git and to removing paths, not to a tool's own cleaner.
- Gates: a process cwd inside the guard path, or an open file under it (`lsof +D`, every removal candidate, `target/` included; a missing `lsof` reads `unknown`), keeps it (`busy`); a probe, walk or age check that errors or times out keeps it (`unknown`); the path is re-checked with `symlink_metadata` just before removal and removed with `remove_dir_all`/`remove_file` (never following links); each tool cleaner runs with stdin closed and a wall timeout, bytes freed read as the free-space delta; `--dry-run` lists and executes nothing; an intent line, then a done line (source, path or argv, bytes), go to `reclaimed.jsonl` in the orchestrator directory; the run holds an advisory `flock` on `reclaim.lock` (the OS drops it on death) (held: skip, the tick goes on); a step error is reported and the next step runs.
- Output: results on stdout through `out_line!` (a closed pipe is quiet), diagnostics on stderr, no colour. Text: a header (mode, free, target), one line per step `<source> <path|argv> <GiB> <removed|would free|kept:busy|kept:unknown|failed>`, a last line with the freed total and free now; target already met prints `free X >= target Y, nothing to do`. `--json`: `{steps, removed, freed_bytes, free_bytes, target_bytes, reached_target, notes}`, each step with `source`, `target`, `outcome`, `reason`, `estimate_bytes`, `freed_bytes`. Exit 0 when the target is reached with no failed step and no unanswered probe, or is not needed; 1 when it is not reached, a step failed, a probe could not answer (a running tool, a failed `find`) or another run holds the lock; 2 on usage (a bad `RELAIS_DISK_FLOOR_GIB`; the tick tolerates it as it does today). The command never prompts.
- Entry points: `relais programme reclaim [--dry-run] [--json]`, and the tick: when the disk reads under the floor and it is not a dry run, reclaim runs before `disk_floor::tick`, so the page opens only if free space is still under the floor afterwards. A reclaim failure never fails the tick.

## Picture

```
tick -> free < floor? -no-> (nothing)
         |yes
         v
   reclaim: target/ of gone worktrees -> tool caches -> aged tmp
         |  (stop at floor + margin; keep busy/unknown; ledger each step)
         v
   disk_floor::tick re-reads free -> still low? -yes-> page disk_low
```

The picture shows the tick's order: reclaim runs first and the page opens only when space is still short.

## Phases

### Phase 1: engine, sources, command, tick

- [x] `crates/greenlift-programme/src/programme/reclaim.rs` with unit tests on a stub host; `mod.rs` and `reap.rs` there expose `busy_pids` and `inside`.
- [x] `crates/relais/src/cli/programme/reclaim.rs`, the `Reclaim` subcommand in `crates/relais/src/cli/mod.rs` and `crates/relais/src/cli/programme.rs`, tick wiring in `crates/relais/src/cli/programme/drive.rs`.
- [x] First real run recorded in the ticket `docs/programmes/fleet-orchestrator/t48-tick-reclaims-disk-to-floor.md` Resolution.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Stops at target | stub host, three sources, free rises per step | steps after the target is reached are not executed | unit test `the_run_stops_once_free_space_reaches_the_target`: two of four steps ran, intent and done ledger lines |
| Keeps held | stub with a holder on one path, a probe error on another | both kept, reasons `busy` / `unknown`, the rest proceeds | unit test: `kept:busy`, `kept:unknown`, third removed |
| Dry run | `--dry-run` | executes nothing, writes no ledger | unit test: nothing executed, no ledger file |
| Real, dry | `RELAIS_DISK_FLOOR_GIB=60 relais programme reclaim --dry-run` | lists targets with sizes | pnpm 7.1, go 5.0, uv 2.5, npm 1.2, brew 0.1 GiB; no target/ or tmp candidate |
| Real, write | `RELAIS_DISK_FLOOR_GIB=38 relais programme reclaim` at 37.5 GiB free | stops once free space reaches 39 GiB | pnpm 1.8 and go 5.3 GiB removed; free 37.5 to 44.1 GiB; two ledger pairs |
| Removal | real host: a plain tree and a symlink | the tree removed, the symlink refused and its target kept | unit test `the_real_host_removes_a_plain_entry_and_refuses_a_swapped_symlink` |
| Tmp source | temp dir with an aged entry, a fresh nested file, a symlink, a `.git` entry, a `claude-*` entry | only the aged plain entry is listed | unit test `the_tmp_source_lists_only_aged_plain_entries_without_git` |
| Target gates | board with gone, live and unowned worktrees; a document of another shape | only the gone one; the other shape is an error | unit test `only_a_gone_owner_makes_a_worktree_a_candidate` |
| Output | `--json`, target already met, not reached, a bad floor | JSON parses, exit 0; exit 2 on a bad floor; the not-reached line names the next step | integration tests in `programme_reclaim.rs`; unit test for not reached |
| Lock, tick wiring | reclaim.lock held; the tick under the floor | skipped; reclaim before the page | not driven by a test: `pass` returns `None` when the lock is held; the tick call sits before `disk_floor::tick` in `drive.rs` (carried) |

## Decision log

- The cleaners run before tmp: measured yield on this machine was higher (0 GiB for tmp, 16 GiB for the caches). `RELAIS_DISK_FLOOR_GIB=38` real run freed 7.0 GiB.
- Carried into implementation, not done: a per-step progress line, the tick's `running` line, exit codes 130/143, and a test for a held `reclaim.lock`.
- Review fixes applied: a `Source` enum, probe errors kept as `kept:unknown`, `freed` unknown rather than the whole free space when a reading fails, a stop closure checked inside the listings, board shape errors, `pgrep` guard on tool cleaners, exit via `Report::ok`, `notes` and `reason` in JSON. Carried: a per-step progress line, exit 130/143, a confirmation prompt (never prompts, by design), a held-lock test, re-reading process cwds before each removal.

## Implementation review

- implementation-review: approve-with-changes, delta and confirming delta resolved (`&mut` output parameter, names, deep-age test, `.git` probe); about 95k + 67k + 45k tokens.
- backend, lang:rust, unix, tui: approve-with-changes in round 1, approve at the confirming delta; carried: progress lines, exit 130/143, held-lock and tick-wiring tests, 80-column wrap.
- Drift: model-right (no feature delta for the tick's reclaim) and unmapped (`cli/mod.rs`): advisory, no `features/` map in this change.
