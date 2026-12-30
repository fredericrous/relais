+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = ["loyal-gem-the-tick-starts-ticket-sessions-while-the-api-is"]
repos = ["relais"]
+++
# A ticket whose session ended without merging is salvage at the next pass

## Question

loyal-gem (#1519) makes a ticket whose newest launch ended on a connection
error ready again, first in the `salvage` tier. Every other way a session can
end without merging still leaves its ticket `in-flight` on its `prog/` branch,
with no claim and a dead session, and the tick passes over it.

Seen on 2026-12-27: wooden-sled (`95979882`) ended `HELD` at about 04:50 CET
with its branch pushed at `f09d337f0`. At 05:19 `relais programme frontier`
still showed it `in-flight prog/follow-ups/wooden-sled-…`, and the passes
gave each free place to other tickets until it was claimed and launched by
hand at 05:45 (`fb47208f`, DONE #1521). On 2026-12-26 icy-deer, sheer-hare and
homey-quill waited the same way.

Should every ticket whose newest launch has ended (an `.exit` written) with
no DONE, a `prog/` branch and no live claim be salvage at the next pass,
whatever the end: HELD, a crash, a spent run budget? What, if anything,
should stay out (a HELD that names the person, a `held:` line on the ticket)?

## Look at

- loyal-gem's Resolution and `docs/plans/2026-12-27-tick-waits-for-api.md`.
- The salvage tier in `start_order.rs` and how a launch record is judged
  (`record::judge`, `record::liveness`).
- `~/.local/state/relais/launches/95979882-5cb5-4835-8f42-5a9218ebdb98.*` and
  the `dcf488b4b56c-follow-ups` pass log, 2026-12-27 03:50Z to 04:45Z.

## Answer looks like

A decision on which endings make a ticket salvage, and a test: a ticket whose
launch ended HELD with a pushed branch and no claim is started first at the
next pass with free places, ahead of factory tickets; a HELD that names the
person is not.

## Resolution

gist: a ticket whose session ended without `DONE` and left an unmerged `prog/` branch starts again first at the next pass, once, with no model run; its second counted hold is judged.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/svelte-dingo-a-ticket-whose-session-ended-without-merging-is.md

Plan: `docs/plans/2026-12-30-ended-session-is-salvage.md`. Record: ADR-0026.

1. **Salvage, whatever the end.** A `HELD`, a crash, a session with no report and
   a spent run budget all make the ticket ready in the `salvage` tier, ahead of
   the factory lane. The pass says `salvage <id>: …` and appends
   `ticket_salvaged`. Each pass decides again, so a full host only delays it.
2. **What stays out.** A `HELD` that names the person, sudo, a secret, a physical
   step, a wait, a rework or a preview, a bare `HELD`, a size handoff, an
   actor's end, a merged or missing branch, and a ticket with a blocker, a wait
   or a hold. A model run judges those, as before. So is a second counted hold;
   the third still bounces the ticket.
3. **Leftovers.** The judgement run used to sort the held report's leftovers. The
   next session's brief now names the earlier answer.
4. **What delayed wooden-sled.** Its judgement run was refused a place (03:58Z),
   and it was released to the walk by the 04:04Z pass. At 04:11Z two other
   tickets started while relais's worktree budget allowed 0 more; the other
   passes had no free place. This change removes the judgement run. The budget
   still charges a resumed ticket a whole new footprint, though its worktree is
   already on disk.
