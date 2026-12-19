+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `rnd` ticket sessions merge through a red main on their own

## Question

Filed from the main-red guard plan (Project mode). ADR-0111
(`ci.red-rnd-main-is-fixed-forward`) says that in `rnd` a red main blocks no
merge: the agent appends `red main since <sha>: <ids>` to the inbox and
merges. On 2026-12-17/18, six follow-ups sessions instead ended HELD with a
green PR that was red only on main's `test (windows-latest)`. The guard now
holds launches, and it tells held-event runs in `rnd` to merge through the
red jobs. But a ticket session that was already running still holds by
itself. Should the launch brief carry the ADR-0111 instruction, so the
session merges a PR that is red only on main's red jobs?

## Look at

- `crates/greenlift-programme/src/programme/launch.rs`: the brief a ticket
  session gets.
- `crates/greenlift-programme/src/programme/drive.rs`: the `rnd` paragraph
  that `brief_with_main_red` adds to held events. Reuse its wording.
- `greentopo resolve ci.red-rnd-main-is-fixed-forward`.
- The HELD texts of f180, f184, f191, f195, f197 and f206
  (`relais programme launches follow-ups`).

## Answer looks like

The launch brief of a ticket on an `rnd` repository says how to tell a PR red
only on main's red jobs, and to merge it with the inbox line, with a test on
the brief text. Or a Resolution that says why the held-event path alone is
enough.
