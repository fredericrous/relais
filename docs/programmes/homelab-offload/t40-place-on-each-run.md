+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais records the place and reason on each run, and prints them

## Question

t08 decided which place a run takes and why, but nothing records it yet. Every
run line in `relais status` and in the ledger must carry the place and the
reason, as plain text: `place <laptop|cluster|node|deferred> [<name>]  reason
<code>: <detail>`. t16 shows these fields; t17 owns the fallback when a placed
run fails.

## Look at

- t08's Resolution, items 1 to 4: the signal, the order and the status text.
- t16 (remote run visibility), which shows these fields.
- The `relais status` line and the ledger writer in the relais crates.

## Answer looks like

- The coordinator computes `load5 / ncpu` on the laptop and records, per run,
  the place, the node or lane name when there is one, and one of the reason
  codes of t08 with its detail (`below-threshold`, `load-over-threshold`,
  `slot-wait`, `platform-bound`, `pinned`, `not-opted-in`,
  `cluster-unavailable`, `node-busy`, `deferred-to-ci`).
- A waiting `x86_64-linux` gate has no place to print in t08's text, since the
  laptop cannot run it. Decide it here; the recommendation is
  `place cluster  reason cluster-unavailable: lane quota full, waiting`, and
  the deferred form (`place deferred  reason deferred-to-ci: ...`) only when
  the gate's `onBusy` is `defer`. Record the decision in the Resolution.
- Status and ledger use no colour to carry meaning.

## Resolution

(open)
