+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A ticket parked in flight with nobody on it becomes an event

## Question

The frontier skips an open ticket that has a `prog/<slug>/<id>` branch, and
the drive makes events only from its own launch records. A ticket whose branch
outlived its session is therefore seen by nothing. It is not ready, it is not
watched, and it is not paged. Two shapes, found on 2026-12-14 by scanning
`relais programme show` over every map for in-flight tickets a day or older:

- **Merged, never closed.** The session's PR merged, but its ticket file still
  reads `status = "open"`, so the branch is "in flight" for good. Examples:
  relais follow-ups f117 (#975 merged 2026-12-13), and decisions follow-ups
  f72, f75, f79, f170, f228.
- **No launch record.** A branch with no live claim and no launch the drive
  knows about, often from a session started by hand or before t27:
  blue-factory t21 (16 days), t25 (14 days); homelab follow-ups t10
  (14 days); decisions f124, f173, session-boundaries t30; greenbelay t45;
  relais f90, whose branch holds only the commit that filed it.

31 such tickets were found in all. Eight of them never produced a
`ticket_held` or `session_given_up` line.

The question: on each pass, which in-flight tickets does the drive turn into
an event, and which event?

The agent's starting judgement: a ticket that is open, has a `prog/` branch,
has no live claim, and whose newest branch commit or launch end is more than
24 h old becomes an `ended` event, at most once per branch head, so the
larger model reads the branch and its PR and relaunches, closes or holds it.
A branch already merged into `origin/<base>` while the ticket is open is
briefed as "merged, close the ticket or say why not". An `ended` event a run
answers `HELD` follows [t45](t45-transient-held-comes-back.md)'s rule.

## Look at

- `crates/relais/src/programme/drive.rs`: `LaunchRow::event`, the pass's
  event sources.
- The frontier's in-flight rule, and `relais programme show`'s "In flight"
  section, which lists exactly these tickets with their age.
- `relais programme launches` and the claims store: what "no live claim" and
  "no launch record" read from.
- [f106](../follow-ups/f106-frontier-ignores-handoff-held.md): a hold kept in
  a Handoff. A held ticket with a recorded hold must not loop back as an event
  every pass.

## Answer looks like

A merged change with tests:

- a merged-but-open ticket makes one event;
- a stale branch with no launch record makes one event;
- a ticket with a live claim, or one whose run held it for the person, makes
  none;
- the same branch head never makes a second event.

The Resolution gives the rule and the count the scan above now reports.
