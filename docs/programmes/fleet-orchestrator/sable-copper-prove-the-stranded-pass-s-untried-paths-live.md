+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Prove the stranded pass's untried paths live

## Question

lemon-cave's live pass (2026-12-25, relais 0.122.0) left these paths of
`relais programme stranded` unproven outside fixtures:

- The first live merge: decisions #925 and sre-agent #171 were green and
  contained `main` after the pass; a later pass should merge them.
- Whether the 14 hold pages were delivered.
- The five pushes refused by `greengate land` (see mystic-snail): after
  their hour of back-off, a second failure on the same head should go to
  a session.
- The lease that `greengate land --force` takes, a SIGTERM during a real
  rebase, and a torn `events.jsonl` line on a full disk: not checked by
  hand.

## Look at

- `events.jsonl` for `stranded_merged` and `stranded_held` lines since
  2026-12-25; the page log.
- lemon-cave's Resolution, part 3.

## Answer looks like

- Each path above observed live, or reproduced in a scratch repository,
  with the evidence; a defect found is filed in this map.
