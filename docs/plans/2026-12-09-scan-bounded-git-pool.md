---
status: done
branch: prog/follow-ups/f74-scan-bounded-git-pool
repos: [relais]
adrs: []
ticket: relais:follow-ups/f74-scan-bounded-git-pool
plan-id: p-01M9DA1HR58CKZ3XK3428F0BJ9
---
# The programme scan runs its git calls through a bounded pool

## Review panel
👉 **Decide:** none — approve if one spawn-level gate sized from RLIMIT_NOFILE keeps a 256 shell's scan whole.
📍 relais · 1 phase · next: Phase 1, the gate and its wiring. Panel: backend, rust, tui, unix (sonnet); codex (gpt).
**Changed by review:** fetch permit released before lock_files; OutOfFiles passed up through discovery helpers; summary names paths, remedy, stderr.
**Verdicts:** round 1 four approve-with-changes; round 2 rust, unix approve, backend, tui approve-with-changes; codex approve-with-changes (2 high applied); 9 carried; words 1141 → 1566 (×1.37); remove 0, merge 0.
📄 Full reviews: [2026-12-09-scan-bounded-git-pool.reviews.md](2026-12-09-scan-bounded-git-pool.reviews.md)

## Picture
```
list / next / session-start survey
  par_map (8 repos) -> programmes_of -> thread per worktree, per slug
                    -> frontier::ready -> thread per programme
        every git spawn on those threads
                 |
                 v
     gitgate: N permits, N from RLIMIT_NOFILE (soft - reserve) / 8
        spawn ok      -> run, release
        EMFILE        -> release, wait for 0 running, run alone once
        EMFILE again  -> OutOfFiles: one summary line after the scan
```
Threads stay unbounded; the descriptors each git child holds are what the
gate counts.


## Goal
`relais programme next --from …` and `relais programme list`, run from a
root with many repositories and linked worktrees, spawn git processes
without bound: `par_map` reads 8 repositories at once, `programmes_of`
starts one thread per linked worktree and then one per programme slug,
and `frontier::ready` one per programme. In a shell whose soft
`RLIMIT_NOFILE` is low (launchd's 256 in the person's terminal), spawns
fail with `os error 24` and the repositories drop out of the answer with
one `…; skipped` line each. After this change every git spawn of the scan
takes a permit from one process-wide gate sized from `RLIMIT_NOFILE`, an
EMFILE spawn is retried once after the gate drains, and a repository that
still fails is reported in one summary line, not one line each.

Reproduced on 0.107.0 today from `~/Developer/Perso` (138 directories, 45
`-wt-` worktrees): `(ulimit -n 128; relais programme next --from
homelab:agents-many-nodes)` prints 10 `os error 24` lines, at 64 it prints
20; at 256 none today (the root held more worktrees on the day the ticket
was filed). The session-start hook (`relais hook`, SessionStart, cwd this
repository) takes 0.42–0.54 s over five runs at `ulimit -n 1048576`.

## Non-goals
- The thread scopes stay as they are (one thread per worktree, slug and
  programme). Threads cost no file descriptor; the git child is what does.
- `may_hold_programmes` still reads a failed `cat-file` as "holds none":
  its spawn goes through the gate and its retry, so it fails only when the
  retry alone fails, but its signature does not change (accepted gap).
- `linked_worktrees` and `local_slugs` read directories without git; their
  `read_dir` errors stay silent. The gate's reserve (below) leaves room for
  them.
- Spawns outside the scan (`claim`'s greenbelay board, `launch`, `watch`'s
  `pgrep`): unchanged.
- No Windows behaviour change beyond the parallelism term: there is no
  `RLIMIT_NOFILE` there.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- The ticket asks for "the programme loads through one bounded pool". The
  bound sits at the git spawn instead, the one place every load, nested
  scope and `par_map` passes through. A pool of load tasks would deadlock
  when a load in it waits on worktree reads queued behind it in the same
  pool; a permit held only for one git process and released when it ends
  never waits on another permit, so the nesting cannot deadlock. The permit
  is an RAII guard released on drop (panic-safe; a poisoned lock is recovered
  with `into_inner`).
- The gate is `programme::gitgate::Gate`, a counting semaphore
  (`Mutex` + `Condvar`). `Gate::new(limit)` is a value (the unit test
  builds its own); the process-wide one is a `OnceLock`, sized on first
  use:
  `limit = max(1, min(available_parallelism × 4, (soft − reserve) / 8))`,
  (`saturating_sub`; `RLIM_INFINITY` counts as absent), where `soft` is the soft `RLIMIT_NOFILE` (`getrlimit`, `cfg(unix)`;
  absent elsewhere, leaving the parallelism term), `reserve` is the
  descriptors open at that moment (entries of `/dev/fd` minus the one the listing opens; 64 fixed if unreadable; a snapshot taken at first use) plus 32 for file
  reads, and 8 is the peak a `run_with_timeout` spawn holds (three pipes
  and the exec-error pipe). At 256 that is about 26 git processes at once;
  at 1048576 the parallelism term rules. The multiplier is 4, not the
  ticket's 2: git calls here wait on process start, not on the CPU; the
  timing check below decides it (raised if the hook is slower).
- Gated spawns: `load::git_stdout`, `load::git_stdout_with_input` and
  `load::fetch_origin` (the last through `fetch_all`'s `par_map`). Each
  takes a permit for exactly one process and releases it when the call
  returns, so `origin_default`'s two calls take two permits in turn.
  `fetch_origin` holds its permit only across the spawn and the wait, and
  releases it before `lock_files` (itself a gated `git_stdout`) runs: a
  permit is never held across a call that takes another. A test runs a
  failing fetch on a one-permit gate and it returns.
- EMFILE (or ENFILE) is detected on the `RunError` (`Spawn`/`Wait`/`PromptWrite` io error, `raw_os_error` 24 or 23) before `git_stdout` stringifies it; a test lowers the limit (or uses a seam in `git_stdout`) and asserts `OutOfFiles`. On EMFILE at spawn, the call releases its permit, waits until
  no permit is held (new callers wait behind it, so the drain ends), runs
  once alone (an exclusive flag on the gate admits one drain-runner at a time; a test with two simultaneous EMFILE tasks), then releases. A second EMFILE returns
  `ProgrammeError::OutOfFiles { repo }`, a new variant, instead of
  `ProgrammeError::Git`.
- Helpers that read a git failure as an answer (`origin_default` as "no
  origin ref", `checkout_state`'s HEAD check as "unborn",
  `origin_view_noted` as "read the files instead") pass an `OutOfFiles`
  up instead, so it reaches the summary and never selects another
  source; their other failures keep today's meaning. Tests inject it at
  each and check that a missing ref and an unborn HEAD read as before.
- Reporting: `Listed` gains `out_of_files: Vec<PathBuf>`; `programmes_of`
  and `settle` put an `OutOfFiles` there instead of a `…; skipped` note
  (the directory still counts as unreadable). Any `OutOfFiles`, including a whole-repository or programme-load one, sets `OperationalFailure` in `list` (`next`: see the Decision log), and `--json` stdout stays valid with the warning on stderr only. `list` and `next` collect
  those, plus any `OutOfFiles` from a whole repository or a programme
  load, and print once, after the scan:
  `relais: N repositories skipped: too many open files (ulimit -n is <soft>): <first 3 paths>[, +M more]; raise it (ulimit -n 4096) and rerun`
  (`repository` when N is 1; superseded: see the Decision log), plain text, on stderr after the scan and
  before the rows, never among them; stdout carries only rows, and `--json`
  stdout stays valid. The exit status is today's for an unreadable
  directory (`list` exits 1; `next` sets its load-failed flag), for every
  `OutOfFiles`. Every other error prints as today.
- The three `holds-until:` notes about a bounded pool (`frontier.rs`
  `ready`, and the two in `load.rs` `programmes_of`) are retired: the gate
  meets their condition. The comments say the spawns are bounded by the
  gate.

## Phases
- [x] Phase 1 — `crates/relais/src/programme/gitgate.rs` (the gate, its
  sizing, the EMFILE test, unit tests), `programme/mod.rs` (the module),
  `programme/load.rs` (gated spawns, `OutOfFiles`, `Listed.out_of_files`,
  holds-until notes), `programme/frontier.rs` (holds-until note),
  `cli/programme.rs` (the summary line in `list` and `next`),
  `crates/relais/Cargo.toml` (`libc` as a `cfg(unix)` dependency, already
  in the lock through greenlift-core), a `changes/` fragment, and the
  ticket's Resolution in
  `docs/programmes/follow-ups/f74-scan-bounded-git-pool.md`; one commit.

## Decision log
- 2026-12-09 — bound at the git spawn, not at the load: see Behaviour; it
  bounds what consumes descriptors and cannot deadlock under nesting.
- 2026-12-09 — raising the soft limit to the hard limit (`setrlimit`)
  at start is not done: every git child, and every session `launch`
  starts, would inherit the raised limit, a change to the environment
  beyond this ticket; the gate alone keeps a 256 shell working.
- 2026-12-09 — multiplier 4 rather than 2, pending the hook timing; at a
  high limit the old code ran unbounded, so a tight cap risks a slower
  session start. Kept: the hook median moved 0.012 s.
- 2026-12-09 (implementation) — the summary is a headline, the paths on
  indented lines and the remedy on its own line (tui round 2: 80 columns),
  not one line; `may_hold_programmes` answers true on `OutOfFiles` (backend
  delta), so a repository git cannot read is scanned and reported, never
  dropped, with its signature unchanged; the OutOfFiles test uses a
  thread-local seam in `run_git`, never `setrlimit` (process-wide).
- 2026-12-09 (implementation) — `getrlimit` and the EMFILE test live in
  `greenlift-core`'s `procs.rs` (`soft_open_file_limit`, `is_out_of_files`,
  `out_of_files_error` for tests), not in relais with its own `libc`
  dependency: the module-cycles gate allows a platform API in `procs.rs`
  only. `crates/relais/Cargo.toml` is unchanged.
- 2026-12-09 (implementation) — the drive pass (`cli/programme/drive.rs`
  `eligible`) names each `out_of_files` directory as a problem: it built
  its problems from `notes`, where those no longer appear. `watch` and the
  session-start hook never printed `notes`; no change there.
- 2026-12-09 (implementation review, rework) — the gate is no longer a
  process-wide `OnceLock` (`dependencies.explicit`, ADR-0015): each command
  entry, the drive pass and the session-start survey build one
  `Gate::for_open_files()` and pass `&Gate` to every function that runs git
  (`load`, `frontier::ready`, `pause::held`, the CLI helpers); tests build
  their own `Gate::new(n)`. This supersedes Behaviour's "the process-wide
  one is a `OnceLock`". Also superseded: the Non-goal on
  `may_hold_programmes` (it answers true on `OutOfFiles`, see above), and
  the remedy, `soft × 4` at least 4096, on its own line.
- 2026-12-09 (implementation) — at ulimit 64 `next` takes 2.9× the
  unbounded time (the gate gives 2 permits); 256, the case reported, is
  faster than unbounded. Accepted: a slower answer replaces a wrong one.
- 2026-12-09 (implementation review, round 1 findings) — the drive prints
  the same one summary as `list` and `next` (one `failed` entry), not a
  line per directory; `fetch_all` folds fetches out of descriptors into one
  line; the summary omits the limit when it is unknown and its remedy reads
  `raise it and rerun, e.g. ulimit -n N (at most ulimit -Hn)`.
  `read_at_origin` keeps a string error (its one caller, the pause check,
  keeps the pause on any). `next` still exits 0 after a skip when the
  `--from` programme loaded, as before this ticket.
- Implementation review (2026-12-09): the summary counts directories
  (worktrees, programme directories, repositories), so it says `N
  directories skipped`; its remedy reads `raise the limit and rerun,
  e.g. ulimit -n N (max: ulimit -Hn)`, under 80 columns, and the fetch line
  names `raise ulimit -n`. `next` keeps exit 0 when its `--from` programme
  loaded: the answer it was asked for is whole, and the summary is on
  stderr. `procs::is_out_of_files` is dropped for the existing
  `out_of_descriptors`, which also knows Windows. The `#[cfg(test)]` seam in
  `run_git` stays for the discovery helpers; a direct `run_git` test now
  feeds a real EMFILE `RunError` and counts the two tries. A linked worktree
  out of descriptors is left out of `choose` like one with any other error,
  and named in the summary (accepted).

## Verification
- Unit (`cargo test -p relais gitgate`):
  - a `Gate::new(2)` runs 8 tasks; the first two wait on a barrier so both must be inside at once; the peak number running never exceeds 2, reaches 2, and all 8 return;
  - an EMFILE task on a gate with another task running is retried only
    after that task ends, runs alone, and its second EMFILE comes back as
    the error; one EMFILE then success returns the success;
  - sizing: `limit_for(cores 8, soft Some(256), open 10)` is 26,
    `soft Some(64), open 10` is 2, `soft Some(16)` is 1,
    `soft None` is 32, `soft Some(1048576)` is 32, `soft Some(u64::MAX)` (RLIM_INFINITY) is 32; `soft - reserve` is a `saturating_sub`, and an unreadable `/dev/fd` falls back to a fixed reserve (read from the system, not unit-tested).
  → observed: `cargo test -p relais --lib -- programme::gitgate
  programme::load` 19 passed, 0 failed: the seven gate tests (peak 2 with
  a barrier, retry alone after the drain, retry success, two drainers one
  at a time, a panicking task frees its permit, the sizing table, the
  summary wording for 1 and 5 paths) and the load tests below.
- (added at the Codex review) seam tests in `load.rs`: a `RunError::Spawn`
  of EMFILE is `OutOfFiles`, ENOENT is `Git`; with git out of files,
  `origin_default`, `origin_view_noted` and `checkout_state` return it and
  `may_hold_programmes` answers true; without it, a repository with no
  origin and an unborn HEAD read as before; a failing fetch with every
  permit of a `Gate::new(1)` held but one returns. → observed: all pass in
  the run above.
- Piloted, the built binary from `~/Developer/Perso`:
  - `(ulimit -n 256; relais programme next --from homelab:agents-many-nodes)`,
    and the same at 128 and 64: no `os error 24` line, stdout equal to an
    unbounded run's;
  - `(ulimit -n 64; relais programme list --json)`: the same rows as an
    unbounded run;
  - `(ulimit -n 20; relais programme next --from homelab:agents-many-nodes)`: git cannot run even alone, so stderr carries at most one `relais: N directories skipped: too many open files (ulimit -n is 20)` summary and no `os error 24` line; a unit test checks the wording for N=1 (`directory`), N=5, and N=2 with no known limit;
  - wall time of `next` at ulimit 64, 128 and 256 against unbounded,
    reported in the Outcome;
  - the session-start hook, ten runs interleaved with the 0.107.0 binary
    at 1048576: median no more than 0.05 s slower.
  → observed (`/tmp/f74/pilot.sh`, 2026-12-09): `next` exit 0, no `os error
  24`, stdout byte-equal to the unbounded run at 256 (3.8 s), 128 (5.1 s),
  64 (11.9 s) and 20 (34.4 s), unbounded 4.1 s; 0.107.0 at 128 printed 15
  `os error 24` lines, exit 1, other stdout. At 20 git still runs (one
  permit), so the summary was driven at 13: exit 1, one headline
  `relais: 13 repositories skipped: too many open files (ulimit -n is 13)`,
  three paths, `+10 more`, the remedy line, no `os error 24`. `list --json
  --no-fetch` at 64: 46 rows, equal to the unbounded run's, exit 0. Hook:
  median 1.026 s new against 1.014 s for 0.107.0 (ten interleaved rounds,
  same 3583-byte output).
  Rerun on the final tree (after the `procs.rs` move and the drive fix):
  256, 128, 64 and 20 again exit 0 with no `os error 24` and stdout equal
  to unbounded; at 13 one repository was skipped this time, one summary
  line, exit 0 (the `--from` programme loaded, so `next` answers).
  Rerun after the implementation-review fixes (the injected gate):
  unbounded 6.3 s; 256 6.4 s, 128 6.9 s, 64 13.5 s, 20 35.2 s, each exit 0,
  no `os error 24`, stdout byte-equal to unbounded; at 20 one repository
  was skipped: the headline `relais: 1 repository skipped: too many open
  files (ulimit -n is 20)`, its path, the remedy line. At 13 none was
  skipped on this run (the skip depends on timing). `list --json
  --no-fetch` at 64 equal to unbounded, exit 0. Hook, ten interleaved
  rounds against 0.107.0: median 0.871 s new, 0.929 s old.
  (The headlines quoted above predate the rename to `directories`.)
  Rerun on the tree after the second review (2026-12-09): 256, 20 and 13
  each exit 0 with no `os error 24`; stdout at 256 equal to unbounded; no
  directory was skipped on this run, so no summary printed.
- `cargo clippy -p relais --all-targets -- -D warnings` and
  `cargo test -p relais` pass (the pre-commit gate).
  → observed: `cargo clippy -p relais -p greenlift-core --all-targets --
  -D warnings` clean; `cargo test -p relais -p greenlift-core` 2353 passed,
  0 failed.
- `relais programme check docs/programmes/follow-ups` exits 0.
  → observed: exit 0 with the Resolution written.

## Implementation review
Round 1: implementation-review rework (a process-wide `OnceLock` gate, three rule nits); backend, rust, unix, tui approve-with-changes.
Round 2, on c2d30b26c (gate passed explicitly): implementation-review, backend, rust, unix approve-with-changes, tui approve; no blocker.
Round 3 after rebase (cf2f308d): all approve-with-changes; fixed: `directories` wording, remedy, docs, retry test, duplicate helper.
Delta on 5082e3f8: backend, unix, tui approve; implementation-review, rust approve-with-changes, lows. deliberate: `run_git` test seam kept, helpers take no `run`.
Carried: the `/dev/fd` fallback and a threaded EMFILE run are covered by the pilot only; `watch` and the hook still print no notes.

## Outcome
Done in one PR. The programme scan's git processes go through one gate
sized from the open-file limit; a 256 shell now gets the same answer as an
unbounded one, and git out of descriptors is reported once.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=c53ac0945a4b -->
