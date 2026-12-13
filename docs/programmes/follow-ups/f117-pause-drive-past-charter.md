+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Pause a drive whose map outgrew its charter

## Question

Filed from f73's Resolution. Two programmes grew far past what was approved with no gate noticing. Should a drive pause when its map holds more than twice the tickets it was approved with?

## Look at

- parse.rs, the map front matter keys.
- The launch loop in `cli/programme/drive.rs`.
- The programme skill's Chart step 5 `Approve`.
- f73's Resolution, point 4: an open ticket of an anchored map whose `serves` names no G id is already refused by `check`, so the tripwire reads `check`'s result and does not repeat it.

## Answer looks like

Approval records `charter_tickets = <n>`, the number of ticket files at approval, in the map's front matter. Maps already approved get it from the ticket count at their approval commit (`git log` of the `approved =` line), written by a one-off backfill. A drive pass on a map whose ticket count exceeds twice `charter_tickets` appends `scope_tripwire` to `orchestrator/events.jsonl` and starts nothing until the person raises `charter_tickets` or pauses the map.

Acceptance: a drive-pass test where 2n+1 tickets on a map with `charter_tickets = n` start nothing and append the event.
