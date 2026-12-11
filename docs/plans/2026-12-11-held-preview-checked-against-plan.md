---
status: done
branch: prog/follow-ups/f80-held-preview-checked-against-plan
repos: [relais]
adrs: []
ticket: relais:follow-ups/f80-held-preview-checked-against-plan
plan-id: p-01M9JHRH9KENC2G77H161516PJ
---
# Held preview checked against plan

## Review panel

👉 **Decide:** none — approve if one git read before the held event's model run, and one in the launcher, is enough to turn a plan-less preview hold into a relaunch.

📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.

**Changed by review:** the override happens once per ticket, a retry of the same event keeping it; `git grep` exit 1 is read as "no line" through a sibling of `run_git`; warnings name their consequence.

**Verdicts:** round 1 4 approve-with-changes; round 2 3 approve, 1 approve-with-changes; codex approve-with-changes (2 high applied); 11 carried; words 978 → 1355 (×1.39, the growth past ×1.25 is the two high Codex edits and the two high round-1 ones); remove 0, merge 0.

📄 Full reviews: [2026-12-11-held-preview-checked-against-plan.reviews.md](2026-12-11-held-preview-checked-against-plan.reviews.md)

## Picture

```
 HELD "push-preview guard needs a person's approval"
   |
   v
 drive pass: does the reason name a preview?
   | no ----------------------------> held brief, as today
   | yes
   v
 does prog/<slug>/<id> carry a plan with `ticket: <key>`?
   | yes, no branch, or unreadable -> held brief, as today
   | no
   v
 event brief: "not a hold reason; relaunch"
   |
   v
 relais programme launch: sees the same missing plan,
 tells the new session "add the plan, land, do not hold"
```

The pass and the launcher each read the branch, so the instruction reaches
the relaunched session without the model run carrying it.

## Goal

When a ticket session reports `HELD` with a reason that names a preview, and
its branch has no plan naming the ticket, the drive's event run is told to
relaunch the ticket, not to hold it, and the relaunched session is told to add
the plan and land. On 2026-12-11 such a report was recorded as a hold
(ADR-0098: a preview is never a hold reason in a drive).

## Non-goals

No change to the push guards, to the `Ended` or `Done` events, to a held
event whose branch does carry the plan, or to the launch command's flags.

## Code review

- relais: backend, lang:rust (unix and tui left out: no command, flag, exit code or printed line changes; two prompt strings and one git read)

## Behaviour

**The read.** `load::branch_plan(gate, repo, slug, id, key)` answers `Named`, `Missing` or `NoBranch`:

- it lists the refs `refs/heads/prog/<slug>/<id>` and `refs/remotes/origin/prog/<slug>/<id>` with one `git for-each-ref --format=%(refname)`; none means `NoBranch`. It greps only the full names that listing printed;
- for each ref it runs `git grep -h -e '^ticket:' <ref> -- docs/plans`, where exit 1 with no output is "no line" (a tree with no `docs/plans` included) and any other end, exit 128 included, is an error. `run_git` turns every non-zero exit into an error, so the grep runs through a sibling that keeps the `ProcessEnd`, with the same permit and out-of-files retry;
- `Named` when a line of any ref, once `ticket:` is removed, a trailing ` #` comment cut and the rest trimmed of `\r`, spaces and quotes, equals `key` exactly (so `…/f8` never matches `…/f80`, and a CRLF plan matches); `Missing` when no ref has one.

The read sees committed plans only, on any line of a file under `docs/plans`: an uncommitted plan is `Missing`, and the relaunched session is told to commit it.

`key` is `plan_holder::ticket_key(repo name, slug, id)`, as in `claim`.

**The drive pass.** In `start_run`, for an `EventKind::Held` event whose detail names a preview (`drive::names_preview`: the lowercased reason contains `preview`, which covers `push-preview` and "preview approval"), the pass calls `branch_plan`. Only `Missing` changes the brief, and once per ticket: the event's `Entry` in `events.json` records `preview_relaunch`, and a later preview `HELD` of a ticket that has such an entry keeps today's text, so a session that ignores the instruction cannot loop. On the override the pass says `event held <id>: preview with no plan naming <key>, relaunch asked`. `Named` and `NoBranch` keep today's text. An error keeps today's text and adds one warning through the pass's `warn` (counted as a failure, like its other unreadable inputs): `could not read the plans of prog/<slug>/<id>: <first line of the error>; the hold is judged as reported`.

The choice is one pure function, `drive::preview_without_plan(event, read, already) -> Option<key>`, which `start_run` calls. `already` is a marked entry of the same ticket under another event key: a retry or a recovery of the same event keeps its own mark and its relaunch brief. The mark is written with the entry, before the spawn, and a failed spawn restores the previous entry as today. `preview_relaunch` is `#[serde(default)]`, so a store written before it loads with the mark false.

`drive::brief` gains one argument, `preview_without_plan: Option<&str>`, the ticket key in the `Missing` case. With it, the held task reads:

> The session of ticket {id} reported HELD: {detail}. A preview is never a hold reason in a drive (ADR-0098): the push-preview guard passes a ticket's push once the branch's plan names the ticket, and branch prog/{slug}/{id} carries no plan under docs/plans/ with `ticket: {key}` in its front matter. Do not hold it and record no hold. Relaunch it: `relais programme claim {slug} {id} --session {session}` then `relais programme launch {slug} {id} --driver {session} --detach` (its branch holds the work; the launch brief tells the new session to add the plan `docs/plans/<date>-<slug>.md` with that front matter, land, and not hold for a preview). Hold it only when its report or its branch shows another reason that needs a secret, sudo or a physical step.

**The launcher.** `launch_command` calls `branch_plan` for the ticket it starts. On `Missing`, `BriefFacts.plan_missing` is true and `launch::brief` adds, after the sentence that names the plan commit:

> The branch prog/{slug}/{id} already exists and carries no such plan: when the ticket changes code or config, add it as the next commit, before any push, then land. A push-preview refusal is never a hold reason in a drive (ADR-0098).

`Named`, `NoBranch` and an error add nothing; an error prints `relais: warning: could not read the plans of prog/<slug>/<id>: <first line of the error>; the session is not told to add a plan` on stderr and the launch goes on, its exit status and stdout unchanged. Its condition keeps it true for a research ticket, whose branch needs no plan.

The programme skill's Drive section gains one sentence saying the same.

## Phases

- [x] Phase 1 — the read, both briefs, their tests: `crates/relais/src/programme/load.rs`, `crates/relais/src/programme/drive.rs`, `crates/relais/src/programme/launch.rs`, `crates/relais/src/cli/programme/drive.rs`, `crates/relais/src/cli/programme/launch.rs`, `claude-plugin/skills/programme/SKILL.md`, `changes/f80-held-preview-checked-against-plan.md`, `docs/programmes/follow-ups/f80-held-preview-checked-against-plan.md`

## Decision log

- 2026-12-11 — a pre-check in code, not a sentence asking the model to check: a model run that skips it records the same wrong hold again.
- 2026-12-11 — the launcher reads the branch itself, with no `--note` flag, so the instruction reaches every relaunch on a plan-less branch, a hand relaunch included.
- 2026-12-11 — `names_preview` is a substring match and the grep reads any line, not only front matter: a wrong `Missing` costs one relaunch at most (the once-per-ticket rule), a wrong `Named` keeps today's hold.
- 2026-12-11 — `NoBranch` and a read error keep the held brief, because without a branch nothing shows the missing plan is the cause.

## Verification

- `cargo test -p relais --lib preview_relaunch`: an entry without the field loads as false; a marked entry round-trips; a marked entry under the event's own key is not `already`, one under another key of the same ticket is.
- `cargo test -p relais --lib preview_without_plan`: `Missing` with a preview detail and no earlier relaunch → `Some(key)`; `Named`, `NoBranch`, a read error, a non-preview detail, an `Ended` event and an earlier relaunch → `None`.
- The `branch_plan` fixture also holds: a ref whose tree has no `docs/plans` → `Missing`; a local ref without the plan beside an origin ref with it → `Named`; a branch `prog/p/t20` with a plan, asked for `t2` with no branch → `NoBranch`; a CRLF `ticket:` line → `Named`.
- `cargo test -p relais --lib branch_plan`: a git fixture whose branch `prog/p/t2` adds no plan → `Missing`; after a commit adding `docs/plans/x.md` with `ticket: alpha:p/t2` → `Named`; a plan with `ticket: alpha:p/t20` only → `Missing`; no such branch → `NoBranch`.
- `cargo test -p relais --lib a_held_preview`: `drive::brief` for a `Held` event with detail `HELD push-preview guard needs a person's approval of a browser preview` and `Some("alpha:p/t3")` holds `ADR-0098`, `ticket: alpha:p/t3`, `Do not hold it` and the two relaunch commands, and no `record \`held:`; the same event with `None` (the plan exists) holds today's `hold it: leave the ticket open` text and no `ADR-0098`. `names_preview` is true for that detail and for `HELD needs a preview approval`, false for `HELD needs sudo`.
- `cargo test -p relais --lib the_brief_names`: `launch::brief` with `plan_missing: true` holds the new sentence; with `false` it does not.
- A focused test is the check: a real pass would start a model run and a session. Each is red with its sentence or code branch removed.

## Verification record

Observed 2026-12-11, in the task worktree:

- `cargo test -p relais --lib branch_plan` → 3 passed: the fixture's answers (no branch, a tree with no `docs/plans`, `t20` beside `t2`, the exact key, a CRLF line with quotes and a comment, a local ref without the plan beside an origin ref with it), the same answers under `grep.lineNumber`, `grep.column` and `grep.patternType=fixed`, and an unreadable repository as an error. With `--no-line-number --no-column` removed, the config test fails.
- `cargo test -p relais --lib preview_without_plan` → passed; with `Missing` widened to any answer, failed.
- `cargo test -p relais --lib preview_relaunch` → passed; with `#[serde(default)]` removed, failed.
- `cargo test -p relais --lib a_held_preview` → passed; with the relaunch arm of `brief` disabled, failed.
- `cargo test -p relais --lib the_brief_names` → passed; with the sentence removed from the brief, failed.
- `cargo test -p relais --lib programme` → passed; `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` → clean.
- `cargo test -p relais a_plan_less_preview` (added after the implementation review): `start_run` with a fake launcher on a fixture repository → the first preview hold of `t1` is marked and briefed with `ADR-0098` and `ticket: alpha:p/t1`, and says `relaunch asked; no hold recorded` once; a second one under another key gets today's text and no mark; an unreadable repository gives today's text, one warning and one failure. With the mark not written, failed.
- `cargo test -p relais plan_missing`: the launcher's read → false for an unreadable directory and for no branch, true for a branch with no plan, false once the plan names the ticket.
- The grep on real refs: on this branch, which carries this plan, it prints one line naming `relais:follow-ups/f80-held-preview-checked-against-plan`; on `origin/main` at 79aaae48d it prints none.

## Outcome

Shipped as planned: `load::branch_plan`, `drive::names_preview`, `drive::preview_without_plan`, `Entry.preview_relaunch`, the relaunch text in `drive::brief`, `BriefFacts.plan_missing` and its sentence, the wiring in the pass and the launcher, one sentence in the programme skill, a changelog fragment and the ticket's Resolution. `cli/programme/watch/roots.rs` gained the new field in its `Entry` literal, a file the phase did not name.

Carried findings, done: the grep flags and their config test; exit 1 with output is an error; the pass line ends `; no hold recorded` and marks a retry; the event's own marked entry gives `Some(key)` in the test; the serde tests. `deliberate:` an empty git error cannot print a bare `: ;`, since the error text always starts with how the process ended; the launch's stderr warning itself is not captured by a test (the launcher's read is, and the pass's warning is, through `start_run` with a fake launcher); the two `branch_plan` Verification bullets stay as reviewed; the crash between the mark and the spawn, seen from another event key, costs one event its relaunch brief and is judged as before.

The implementation ran through relais (run-6625b0e0c86aa-12750); its worker was killed before a terminal result, and its preserved edits were verified and finished by hand.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, delta approve-with-changes; 83k + 40k tokens, 74 + 40 s. Fixed: the wildcard arm on `Ended` (blocking), the `holds-until:` end condition, the pass line said after the spawn, the stale Outcome clause. `deliberate:` the `## Code review` reason says no printed line changes while one pass log line is added, and a Verification bullet names the wrong test filter: the reviewed body is frozen.
- backend (sonnet): round 1 approve-with-changes, delta approve; 42k + 24k tokens, 31 + 10 s. Fixed: `start_run` and the launcher's read are tested through a fake launcher; the mark's 7-day retention is in its doc.
- lang:rust (sonnet): round 1 approve-with-changes, delta approve; 37k + 24k tokens, 23 + 9 s. Fixed: `brief` binds the key in its match; the read error is a `Result`. `deliberate:` `BriefFacts.plan_missing` stays a bool, the brief only says the sentence or not.
- Drift, filed as a follow-up: no Rule in the features says the drive relaunches a plan-less preview hold once.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=8757f393b02e -->
