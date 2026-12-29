---
status: done
ticket: relais:follow-ups/super-window-repair-red-main-hung-origin-reads-wall-test-on-u
branch: prog/follow-ups/super-window-repair-red-main-hung-origin-reads-wall-test-on-u
repos: [relais]
plan-id: p-01MB1AN7WQGNBMVAVMZBR0YZXC
---
# Read the healthy origin first in the wall test

## Review panel

📍 relais · 1 phase · 658 words · next: Phase 1: prime a in the test. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
👉 **Decide:** none — approve if priming `a` before the wall removes the permit race the Ubuntu log shows.

**Changed by review:** `a` read before the wall is set, wall 4 s; a forced-order check; trapped load script.
**Verdicts:** 4 approve; 0 carried; words 486 → 658 (×1.35).

## Picture

```
Gate::new(1), wall 2 s; read_origins runs a, h1, h2, h3 on par_map threads
order the test assumed:  a (ms) -> h1 hangs 2 s -> h2, h3 refused  ok
order Ubuntu ran once:   h1 takes the permit, hangs 2 s (wall spent)
                         -> a refused -> not_read = [a, ...]   panic 2122
fix: read_origins(&gate, &root) while only `a` exists, then wall 4 s, make h1..h3
```

The picture shows that the failure is a permit race in the test, not a
defect in the wall.

## Goal

`test (ubuntu-latest)` passes on main, and
`hung_origin_reads_share_one_wall_across_resolutions` no longer depends on
which thread takes the one permit first.

## Cause

Push run 52553037981 (main at 550c36642a), job `test (ubuntu-latest)`:
`programme::load::tests::hung_origin_reads_share_one_wall_across_resolutions`
panicked at `crates/greenlift-programme/src/programme/load.rs:2122`, the
`assert!(hung.contains(path))` loop, with the path
`/tmp/c56485.202854/rl-origins-one-wall-202862-181/a`: the healthy checkout
was listed as unread. The same test failed again on 977e4ada4 (run
52558195542); it passed on other runs.

`read_origins` sorts the checkouts but reads them on `par_map` threads, and
the test's gate has one permit. `Gate::origin_read`
(`gitgate.rs:461`) is asked under the permit and refuses once the shared
wall is spent. When a thread for `h1` takes the permit before the thread for
`a`, its hung read uses the whole 2 s wall, `a` is refused, and
`origins_unread().not_read` holds `a`. On a lightly loaded machine the `a`
thread usually wins, which is why the test passes locally and on most runs.
The production behaviour is as designed: the wall is shared, and a checkout
started after it is spent is listed as not read.

The sibling lint failure in the same run (`set_origin_reads_wall` never
used on the Windows clippy target) is a different cause, `#[cfg(test)]`
callers that are all `#[cfg(unix)]`; it belongs to the ticket
`sunny-hazel` and is not touched here.

## Phases

- **Phase 1** (`crates/greenlift-programme/src/programme/load.rs`): read `a` before the hung checkouts exist

In the test only: before `gate.set_origin_reads_wall` (so `a` is read under
the 30 s default), call
`read_origins(&gate, &root).expect("origins")` while `root` holds only `a`,
with a comment naming the permit race; then set the wall to 4 s and create
`h1`..`h3`. `a`'s read time still counts against the wall, and a hung read
is recorded as timed out only if it starts with at least half the wall left,
so 4 s allows `a` 2 s. The gate
remembers `a`'s answer, so the three `checkout_named` resolutions never read
it again; the remaining reads are the hung ones only, so every unread path
is a hung one whatever the thread order. The existing assertions stay
(elapsed under 15 s, a timed-out read, every unread path hung, at most 4
spawns).

## Verification

- `cargo test -p greenlift-programme --lib hung_origin_reads_share_one_wall` (expected: `1 passed`).
- Forced order, temporary and not committed: in `read_origins`' `par_map` closure (`load/origins.rs`), sleep 500 ms when `index == 0`, before `read_origin`. Old test: fails at the `hung.contains(path)` assert with `a`'s path. New test: `1 passed`. Then remove the sleep.
- The same test 20 times under load on every core, as a bash script whose trap kills the `yes` loads on any exit; it stops on the first run whose output lacks `1 passed` (expected: exit 0):

  ```bash
  pids=(); trap 'kill "${pids[@]}" 2>/dev/null' EXIT; trap 'exit 130' INT; trap 'exit 143' TERM
  for _ in $(seq "$(getconf _NPROCESSORS_ONLN)"); do yes >/dev/null & pids+=("$!"); done
  for i in $(seq 20); do
    out=$(cargo test -p greenlift-programme --lib hung_origin_reads_share_one_wall 2>&1) && [[ $out == *'1 passed'* ]] || { printf 'run %s failed\n%s\n' "$i" "$out" >&2; exit 1; }
  done
  ```
- `cargo fmt --check`; the commit gate.
- After merge: the `conclusion` of `test (ubuntu-latest)` on the push-to-main run, read from the run.

## Non-goals

No change to production code, to `Gate` or to the wall. No retry of the
test. The Windows lint failure stays with `sunny-hazel`.

## Outcome

- Forced order (500 ms sleep before index 0's read, temporary): the old test panicked at `load.rs:2122` with `.../a`, as on CI; the new test `1 passed`. Sleep removed.
- 20 runs under `yes` on every core: script exit 0, no `yes` left.
- `cargo fmt --check -p greenlift-programme`: exit 0.

## Implementation review

- approve-with-changes (opus, 73k, 45 s): Resolution overclaimed the 2 s limit, fixed; plan closed here.
- Delta: approve-with-changes (77k, 8 s): wording resolved; `status: done` set in this closing commit.

## Code review
- relais: none — one test's setup in one file; implementation-review covers it

## Full reviews (reference)

Round 1: backend approve-with-changes (2 medium: prime before the wall and wall 4 s; forced-order check; applied; 43k, 31 s), lang:rust approve-with-changes (1 medium: forced-order check, duplicate of backend#2; 40k, 104 s), tui approve (1 low: wall 4 s, duplicate of backend#1; 35k, 18 s), unix approve-with-changes (1 medium: trapped load script, applied; 1 low: resolved by backend#1; 29k, 26 s). Round 2: 4 approve (backend 29k, rust 28k, tui 13k, unix 18k).
codex: not run (a one-test setup change).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=81866b6e480b -->
