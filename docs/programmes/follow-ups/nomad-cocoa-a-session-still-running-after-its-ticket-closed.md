+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A session still running after its ticket closed is not counted toward the host cap

## Question

On 2026-12-27 at 03:29 CET, `relais programme watch --all` listed 5 live
ticket sessions and `relais slots` read `ticket sessions: 5 of 5 running`,
but 6 `claude -p You are a ticket agent` processes were running.

The sixth was homelab agents-many-nodes topaz-dock
(`669506a8-a1d9-42fd-b011-4513cec95a1a`, pid 35425, launched 2026-12-26
20:30Z). Its PR #2577 had merged and its ticket file reads
`status = "closed"` on homelab main, but the session was still working: its
transcript was written at 03:21 CET, while it reconciled Flux and waited on
the rollout. It held no claim (`relais programme holders` had no row), and
`watch` listed no row for it at all. Its launch record still had an empty
`.exit` and `.json`, the shape of a running session.

So once a ticket closes, its session drops out of the count while it goes on
using a place, and the tick starts another session into that place: the host
ran 6 sessions against a cap of 5.

Should a session count toward the cap while its process lives, whatever its
ticket's status? And should `watch` list it, marked as running after its
ticket closed?

## Look at

- The host cap's count of live ticket sessions (umber-mirror's cap) and what
  it reads: claims, ticket status or launch records.
- `relais programme watch --all` and how it picks its rows.
- `~/.local/state/relais/launches/669506a8-a1d9-42fd-b011-4513cec95a1a.*` and
  the homelab `1842bd607c38-agents-many-nodes` pass log from 2026-12-26 20:30Z.

## Answer looks like

A decision, and a test: a launch record whose pid lives and whose `.exit` is
empty counts as one taken place even when its ticket is closed and unclaimed;
`watch` shows that session with a mark saying its ticket closed.

## Resolution

gist: A launched session takes a host place while its process lives, claim or not, and `watch` marks it `ticket closed` or `no claim`.
decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/nomad-cocoa-a-session-still-running-after-its-ticket-closed.md

Yes to both. The count read only live `work` claims. topaz-dock's claim was last
refreshed at 20:50Z, expired while the session waited, and was swept at 02:21Z;
a closed ticket only made that likely, since nothing refreshes its claim. Any
session that waits past its claim was lost the same way.

- The host count (`capacity`, so the drive; `relaunch`; a hand `launch`;
  `slots`) is the live claims plus each launched session whose recorded pid
  lives, whose `.exit` is empty and that no counted claim names. Cluster actors
  stay out. ADR-0026 replaces `programme.host-session-cap`.
- `programme watch` lists such a session with a last field `ticket closed` or `no
  claim` (`mark` in JSON) and only lists it. `host full` points to `watch --all`.
- Known limit: a session `watch` resumed runs under a pid its record does not
  hold, so only its claim counts it.

Plan: docs/plans/2026-12-30-count-live-unclaimed-sessions.md.

## Handoff

2026-12-30 held: relais run-663d568e1e907-1f00 ended `budget_exhausted` (its
work hour ran out in the full suite; fmt, clippy and the module checks passed).

- Done on this branch: the plan (panel run, two rounds), the change, its tests,
  the docs, ADR-0026, the release note, the plan's Verification and the
  Resolution above.
- Passed here: the five touched test binaries of `greenlift`, the
  `greenlift-programme` library tests, clippy on both crates, and the incident
  replayed on a copy of the real state. After the last refactor of `watch.rs`,
  `programme_watch`, `programme_capacity` and clippy ran again.
- Not done: the implementation review and its four profiles (backend,
  lang:rust, unix, tui), the full suite, the pull request, the merge.
- Next: rebase on origin/main, run worktree-task F4b, set this ticket's `status`
  to `closed`, delete this section, set the plan `status: done`, land, merge on
  green. No new worker run is needed.
