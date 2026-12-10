---
status: done
branch: prog/follow-ups/f68-watcher-failed-resume-and-sigterm
repos: [relais]
adrs: []
ticket: relais:follow-ups/f68-watcher-failed-resume-and-sigterm
plan-id: p-01M9GBKRG5JXZP1F388QK6GM3F
---
# Log a failed resume in the watcher

## Review panel

👉 **Decide:** none — approve if reading the `.exit` files a later tick finds, once each, is the right place to see a failed resume.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** rename wins the race (logged once); `prune` covers `roots/resumes`; the line names the `.err` file, the signal and a cwd-aware command.
**Verdicts:** round 1 4 approve-with-changes; round 2 backend approve, 3 approve-with-changes; codex approve-with-changes (high rejected); 8 carried; words 632 → 842 (×1.33, fixes to wrong statements); remove 0, merge 0.
📄 Full reviews: [2026-12-10-watcher-failed-resume.reviews.md](2026-12-10-watcher-failed-resume.reviews.md)

## Picture

```
 tick N (--resume)          later               tick N+k (--resume)
 dead driver               claude exits 1      read resumes/*.exit
 spawn claude --resume ->  shell writes    ->  code != 0: log "failed S"
 log "resumed S"           S-<t>.exit = 1      rename to .exit.read
```

The picture shows the one new step: a later tick reads the status the
detaching shell wrote and logs a non-zero one once.

## Goal

`relais programme watch --resume` logs a resume whose `.exit` file holds a
non-zero status as `failed`, once, in `<state>/watch/actions.log`. Today the
spawn is logged `resumed` and the exit status the detaching shell writes
later is never read. The ticket's second question, whether a driver closed by
SIGTERM or SIGHUP is resumed, is answered in its Resolution: it stays
unresumed (Decision log).

## Non-goals

- Resuming SIGTERM'd or SIGHUP'd drivers (decided no, below).
- Changing how a resume is spawned, the stamp ladder or `MAX_RESUMES`.
- The `--resume` rollback threshold (f67) and grh listing the job.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- A resume writes `<stem>.json`, `.err` and `.exit` under
  `<state>/watch/resumes/` (drivers) or `<state>/watch/roots/resumes/`
  (root sessions), `<stem>` being `<session>-<unix secs>`; the detaching
  shell writes `.exit` only when the resumed `claude` ends.
- Each `--all --resume` tick (the scope the root pass runs in, so a
  `watch <slug> --resume` never takes another programme's files), after the
  dead sessions and roots are acted on and before `append_log`, reads every
  `*.exit` file in those two directories (new `rules::ended_resumes`):
  - the session is the stem up to its last `-` (`rsplit_once`; session ids
    contain `-`), the tail must be digits; the status is parsed with
    `record::read_exit`; (as built: `read_to_string`, and the session must be a UUID);
  - unreadable or empty (the shell is mid-write): left for the next tick;
  - a status: the file is renamed `<stem>.exit.read`, and an action is
    emitted only when that rename returns `Ok`; `NotFound` means a
    concurrent tick took it, so two ticks log it once between them. Content
    that is not a number is renamed with no line;
  - `prune` is extended to `roots/resumes`, which it skips today, so the
    `.exit.read` files and the root outputs go after 7 days there too;
  - a non-zero status gives `Action::ResumeExited { session, code, root, err, cwd }`
    (as built: `ResumeExited(Ended)` and `RootResumeExited(Ended)`, `Ended.cwd: Option<PathBuf>`),
    printed on stderr and logged:
    `failed <session>: its resume exited <code> (see <stem>.err); resume it with: <command>`
    (`failed root <session>: …` for a root; a status above 128 reads
    `was killed by signal <code-128>` instead of `exited <code>`; as built:
    `exited <code> (likely signal <n>)`, codex #2). The
    command is `roots::resume_command`, with `cd <cwd> &&` when the
    session's transcript gives a directory. Slug `-`, `tickets=-`: the stem
    does not carry the programme. A status 0 is renamed silently.
- `ResumeExited` is `logged()` but not `failed()`: the tick that reads it did
  not fail, and a resume killed by the next tick's own judgement must not make
  every later tick exit 1. The `failed ` prefix keeps the log greppable as
  the ticket asks; f66 counts only `freed` lines, so its reader is unchanged.

## Phases

- [x] Phase 1: `ended_resumes` and `ResumeExited` in
  `programme/watch/resume.rs`, `prune` extended to `roots/resumes`, called
  from `cli/programme/watch.rs` under `--all --resume`; unit tests; the
  ticket's Resolution (as built: also Rule 17 of `features/work-programme-tickets.md`).

## Decision log

- SIGTERM/SIGHUP drivers stay unresumed. Such a signal is a close (the person
  closing the terminal, or `kill`), not a crash: Claude Code runs SessionEnd,
  which frees the claims and removes the registry file, so the row is not a
  dead claim holder and the tick's drive relaunches the freed tickets as
  fresh sessions. Resuming would override the person's close, and since the
  drive moved to the tick (ADR-0092) no driver session is needed to finish a
  programme.
- Rename to `.exit.read` instead of a ledger of read stems: one file
  operation, no new state file, pruned by the existing sweep.
- First tick after the release: every `.exit` still within the 7-day prune
  is logged once; accepted (none exists on this machine today).
- Slug `-` on the failed line: the alternative, a sidecar with the slugs at
  spawn, adds a file per resume for a line the session id already locates.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| unit | resumes dir with `<uuid>-1.exit`=`1`, `<uuid2>-2.exit`=`0`, `<uuid2>-3.exit` empty, `<uuid2>-4.exit`=`x` (as built; also `notes.exit` and `a;b-5.exit`, both left) | one `ResumeExited` for uuid, code 1; 1, 2 and 4 renamed `.exit.read`; 3 kept | as expected: `an_ended_resume_is_read_once_and_only_a_non_zero_one_is_returned` passes |
| unit | the file renamed away between the read and the rename (another tick took it) | no action | as expected: `a_file_another_tick_took_first_is_returned_by_no_one` (`take` seam) passes |
| unit | `ResumeExited` lines: code 1, code 143, root with a cwd | `… - failed <uuid>: its resume exited 1 (see …err); resume it with: claude --resume <uuid> tickets=-`; `was killed by signal 15`; `failed root …: … cd '/w' && claude --resume …` | as expected, with the signal written `exited 143 (likely signal 15)` (codex #2): `a_failed_resume_line_names_its_err_file_and_its_resume` passes |
| unit | `prune` with an 8-day-old `roots/resumes/x-1.exit.read` | deleted: `pruning_sweeps_the_root_resumes_too` passes |
| piped | `RELAIS_STATE_DIR`, `HOME` and `CLAUDE_CONFIG_DIR` scratch, `RELAIS_LAUNCHER=/usr/bin/false`, planted `resumes/<uuid>-1.exit`=`2`, `resumes/<uuid2>-2.exit`=`0` and `roots/resumes/<uuid2>-1.exit`=`143`, `relais programme watch --all --resume` | stderr and `actions.log` hold both failed lines; a second run adds nothing | as expected: statuses 2 and 143 logged once each with full `.err` paths, a third planted `<uuid2>-2.exit`=`0` renamed silently, run 2 added no line, both exits 0 |
| e2e | `a_resume_that_exits_non_zero_is_logged_failed_once_by_a_later_tick`: a fake `claude` that sleeps 2 s and exits 3 under the real detaching shell, plus a planted root `.exit`=`143` | first tick no `failed` line; next tick both `failed` lines, exit 0; a third adds none | as expected: `cargo test -p relais --test programme_watch` 29 passed |

## Implementation review

- implementation-review (opus): approve-with-changes ×3 rounds; plan text fixed; deliberate: the 2 s test sleep is commented at its call; 41k+62k+39k, 39+35+44 s.
- backend (sonnet): approve after an end-to-end test, rename errors said, a test race closed; deliberate: the rename-error wording names the common cause; 73k+88k+26k.
- lang:rust (sonnet): approve; UUID-only sessions, two variants, `PathBuf` cwd fixed; deliberate: exact-prefix assertion optional; 58k+71k+23k.
- unix (sonnet): approve-with-changes; deliberate: a failed log append leaves the line in `launchd.err` (doc comment), the permissions hint for rare errors.
- tui (sonnet): approve; `.err` path, UUID check and the exit-status note fixed; deliberate: the session is in the printed path; one line kept.

## Outcome

Phase 1 shipped: `cargo test -p relais --lib programme::watch` 41 passed (the 4 new ones included), clippy `-D warnings` and fmt clean. The ticket's Resolution records the SIGTERM/SIGHUP answer: they stay unresumed. Carried findings applied: `read_to_string` instead of `read_exit`, the `take` seam, the full `.err` path, the qualified signal wording.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=dc905b708cc8 -->
