+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# Cap the greenspotter-cli-probe pre-push wait for a host slot

## Question

Filed from f192's final answer (PR #1292). The pre-push `greenspotter-cli-probe`
gate waited 1h46m for a host slot before its first passing rehearsal, well past
the 10 minutes `warnSlotWait` suggests, and several sessions queued on the same
probe. The gate's line is vendored from greenspotter's pack. Should relais bound
this wait, or share one probe run among queued pushes? Read the wait and
`warnSlotWait` before choosing.

## Look at

- `warnSlotWait` and the host-slot queue wait: LSP `workspaceSymbol`, then
  `findReferences` for its uses.
- f273 (host-slot overrun outside the total) and f157 (the probe's build
  deadline) for the shape of earlier slot and timeout changes.

## Answer looks like

A change in relais that bounds or shares the probe wait, with a test; or a
recorded no-change reason.

## Resolution

gist: no change in relais: the push path already caps the probe's slot wait at `warnSlotWait` (600 s, then defers), and every wait past it is a background rehearsal that holds no push.

`greengate.warnSlotWait` (default 600 s, 1 to 3600) bounds a heavy `warn`
gate only in land's pre-stage (`SlotWait::BoundedForWarn` in greengate's
`crates/greengate-runtime/src/host_slots.rs`). A background rehearsal waits
in line up to `greengate.timeout`, whatever `onBusy` says
(`SlotWait::Waits`): nobody waits on it and no push connection is open.

Read in `~/.local/state/greenharness-slots/waits.jsonl` on 2026-12-25 (5,567
probe rows):

- All 803 probe waits in land's pre-stage (`prestage: true`) ended at 600 s
  and deferred to CI as designed. None of them waited longer.
- All 465 admitted probe waits over 600 s were background rehearsals
  (`rehearsal: true`, no `prestage`), plus 2 waits outside a rehearsal. The
  longest was 102 min (relais-wt-lagoon-lookat), and f192's was 96.5 min
  (2026-12-23 04:51). That is the 1h46m in the question: the session waited
  for a passing background rehearsal when its land would have deferred at
  10 minutes.
- The probe waits as long as any other heavy job. Over the 3 days before
  #1310, admitted probe waits had p50 226 s and p90 3,411 s; all heavy jobs
  had p50 221 s and p90 3,289 s. Since #1310 (2026-12-23 16:53), which stops
  the probe running on docs-only pushes, the probe's p90 is 1,457 s and all
  jobs' p90 is 1,492 s.

So the long wait is the host's queue, not the probe's. A cap in relais has no
setting to use: `set warnSlotWait` already holds the push path to 10 minutes,
and `set timeout` would also cut every check's run time. Sharing one probe run
among the queued pushes is not sound either, because each push is a different
tree. The probe builds and runs that tree's binary, so its verdict belongs to
that tree only. #1310 already took the probe off the docs-only pushes that
made up 4 of the 13 queued jobs. A shorter background-rehearsal wait would be
a change to greengate's rehearsal policy, outside this map's Destination, and
nothing in the data shows a push held by one.
