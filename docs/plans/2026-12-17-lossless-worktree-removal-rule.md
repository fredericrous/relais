---
status: open
branch: prog/follow-ups/f206-lossless-worktree-removal-rule
repos: [relais]
ticket: relais:follow-ups/f206-lossless-worktree-removal-rule
plan-id: p-01MA1PZNEJCM1H1PAQ8ME2RF05
---
# A worktree goes once removing it loses nothing

## Review panel

- none — approve if a gated, copy-first removal of idle pushed ticket worktrees is the bet.
- 📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, rust, unix, architect, po, tui (sonnet).
- **Changed by review:** second probe and `.partial` copy before a plain remove; per-gate tests; shared `common_gates`.
- **Verdicts:** round 1 six approve-with-changes, round 2 backend approve-with-changes; 5 carried (Picture says `origin/<own branch>`, numbers for caps, dry-run per cached refs); words 448 → 779 (×1.74, review fixes); remove 0, merge 0.
- 📄 Full reviews: round-1 and round-2 findings are in the session transcript.

## Goal

`reap` removes only a closed ticket's worktree whose work is on `origin/<base>`.
A clean worktree on a pushed branch of an open or held ticket, an open PR or a
fold run is never removed, so 55 of 109 idle worktrees on 2026-12-16 stayed.
The drive's pass removes a worktree when removing it loses nothing.

## Picture

```
 drive pass (one map)
   reap_closed    : closed ticket, work on origin/<base>  (t42)
   remove_lossless: other tickets' trees
        gates, in order (a failure keeps; an unreadable probe is UNKNOWN):
          not locked / .no-sweep / own top level
          tree clean (untracked AGENTS.md, CLAUDE.md ignored)
          no process cwd inside, no live claim, no running launch
          no Claude transcript for the path within 30 min
          HEAD log unmoved for 30 min
          HEAD reachable from a remote-tracking ref (after fetch --prune)
        then: copy ignored non-dep files to <state>/removed-files/,
              removed.jsonl + removing.jsonl, git worktree remove
        local branch stays; relaunch rebuilds from origin/prog/..
```

The picture shows the new pass beside t42's reap and its gates in order.

## Phases

### Phase 1: the rule and its pass

One PR: `crates/greenlift-programme/src/programme/reap/lossless.rs` (new), `crates/greenlift-programme/src/programme/reap.rs` (shared `remove`), `crates/relais/src/cli/programme/drive.rs` (the pass), and the Resolution in `docs/programmes/follow-ups/f206-lossless-worktree-removal-rule.md`.

## Design

1. `reap/lossless.rs` (greenlift-programme), declared `pub mod lossless;`
   beside `give_back`, holds the rule's own gates and the pass; it takes a
   `Runner` and a clock, so tests need no sleep. The gates both passes need
   (lock, `.no-sweep`, own top level, clean, no process cwd inside) live once
   in `reap.rs` as `common_gates`; `git`, `owns_toplevel` and `remove` become
   `pub(crate)`. `remove` takes the repo, sweep dir, slug and the record's
   by/ticket/programme fields instead of a `Request`; the t42 reap tests pass
   unchanged. It writes the same `removed.jsonl` / `removing.jsonl` as
   `sweep.py` and copies none of its logic.
2. Candidates come from the drive: open tickets of the map that no launch
   runs and no live claim holds (`claim::Store::held_ids`). Held tickets are
   in: f200's give-back only shrinks them, this pass may remove them. An
   unreadable claim store keeps everything. In every gate UNKNOWN keeps the
   worktree. Removal is plain `git worktree remove`, never `--force`, after a
   second probe of clean, claim, launch, cwd and HEAD log.
3. Pushed means HEAD is reachable from `origin/<its own branch>` after one
   `git fetch --prune` per repo under a wall timeout; a failed fetch makes
   the gate UNKNOWN. The 30 minutes are `sweep.py`'s MIN_IDLE_MINUTES, a
   constant here too.
4. The ignored-file copy lists `git ls-files -z --others --ignored
   --exclude-standard`, skips `node_modules`, `target`, `.venv`, `dist`,
   `build`, `.next`, `__pycache__`, keeps symlinks as links, skips sockets
   and FIFOs, and keeps the worktree above a size cap. It goes to
   `<state>/removed-files/<branch>-<head8>.partial`, renamed on success, so
   a signal leaves no half copy under the final name. Order: `removing.jsonl`
   intent, copy, recheck, remove, `removed.jsonl`; a `removing` with no
   `removed` is retried next pass. A failed copy keeps the worktree.
5. Output: one summary line per pass (`reaped N, kept M`); per-worktree
   `removed|kept <reason> <path>` lines in plain text with the path last; a
   removed line names its copy path; an UNKNOWN names its gate and error. A
   keep is not an error (exit 0); a failed copy or remove makes the pass
   fail. A dry run prints `would remove` lines and does no fetch, copy or
   remove.
6. Scope: ticket branches `prog/<slug>/<id>` of the pass's map. The gates do
   not read the branch name, so other branches change only the candidate
   list; filed as a follow-up with pruning of `removed-files/`.
7. `sweep.py` lives in greenharness/skills: the same rule is filed there as
   an inbox follow-up named in the Resolution, which also states the gate
   list as the one spec both follow. It is not edited here.

## Tests

On real temporary repositories, one test per gate that fails without it:
a clean worktree on a pushed `prog/` branch of an open ticket with an idle
HEAD is removed and its local branch remains; kept: a process cwd inside, a
moved HEAD (29 min keeps, 31 removes), a dirty tree, an unpushed HEAD, a
live claim, a running launch, an unreadable claim store, a failed fetch, a
`busy_pids` error, locked, `.no-sweep`, not its own top level, a failed copy,
a file written between probe and removal. Ignored `.env` is copied,
`node_modules` is not. A dry run removes nothing.

## Acceptance

A dry run on the real state lists removable worktrees among the 55 kept ones;
after the first live pass `removed.jsonl` lists them and each has its ignored
files under `removed-files/`. Roll back if a removed tree held unpushed work.

## Code review

relais: backend, unix, lang:rust (tui, architect left out: no new screen, no new contract)

<!-- panel: repos=relais reviewers=backend,language,unix,architect,po,tui body-sha=7bd2d3ac5d79 -->
