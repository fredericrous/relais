+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# The tick starts ticket sessions while the API is unreachable

## Question

On 2026-12-26 the API was unreachable (DNS) from about 13:49Z to at least
14:27Z. Every live ticket session ended with `terminal_reason: api_error`,
result `API Error: Can't reach the API server — check your internet or DNS (ENOTFOUND)`,
exit 1, no report:

| session | ticket | ended (`.end`) | cost |
| --- | --- | --- | --- |
| `3b2aff4e` | homelab agents-many-nodes broad-muffin | 13:49:00Z | |
| `082745d7` | homelab agents-many-nodes comfy-waves | 13:50:32Z | |
| `84fde5e9` | relais fleet-orchestrator homey-quill | 14:04:04Z | |
| `30c0a41e` | relais fleet-orchestrator icy-deer (bumped) | no `.end` | $25.75 |
| `392363b3` | relais fleet-orchestrator sheer-hare (bumped) | no `.end` | $14.38 |

Then the pass of 14:24:08Z to 14:25:22Z, with `free=5`, started five sessions in
`1842bd607c38-follow-ups` (homelab follow-ups, `launched=5 budget=998`):
fair-donkey `32ceea4c`, fond-quiver `f70ea2e2`, fuzzy-loom `5d9cae38`,
grim-goat `2f7ba5a4`, groovy-bishop `7a851ced`. All five ended at once with the
same `ENOTFOUND` error, at $0 (`32ceea4c` `.end` 14:27:15Z). Session records:
`~/.local/state/relais/launches/<session>.json`, `.exit`, `.end`.

Three questions:

1. **Starts during an outage.** t36 (closed) made a dead-network run keep its
   attempt and wait 600 s, but only for drive *event* runs. Nothing keeps the
   start step from launching ticket sessions while the API cannot be reached.
   Should a pass probe the API (or read the last connection-error run's time)
   before it starts sessions, and start none while it is down? The five
   launches above cost nothing, but each took a host place and moved a ticket
   to in-flight with a session that never ran.
2. **Interrupted tickets lose their place.** At 14:25Z the five interrupted
   tickets had a `prog/` branch and a worktree, no live claim, and a dead
   session. Two were bumped. All five rank as salvage (an earlier branch) or
   bumped, above standing tickets. Yet the pass gave all five free places to
   homelab follow-ups tickets, with no line saying why the interrupted ones
   waited (`relais programme frontier` shows them `in-flight` on their
   branches). Does a ticket whose session died without a report stay
   `in-flight` until a reap or a stranded pass clears it, and if so, should a
   session that ended on a connection error be treated as interrupted, so its
   ticket is salvage at the next pass?

3. **Coming back on its own, with backoff and jitter.** The person asked
   (2026-12-26) that after such an outage the tick restart itself: once a pass
   sees a connection error, it waits before trying again, the wait doubling
   per failed probe up to a cap, with random jitter so the homelab tick, the
   relais tick and event retries do not all hit the API in the same second
   when it returns. When the API answers, the pass restarts the interrupted
   tickets first (question 2). Today the waits are fixed: t36's 600 s retry
   for event runs, and `refusal_backoff_seconds` in
   `crates/greenlift-ledger/src/successor.rs` (60 s doubling to 600 s, no
   jitter) for refused launches. Can one helper serve all three?

## Look at

- `docs/programmes/fleet-orchestrator/t36-rearm-given-up-events.md` (its Resolution: the connection-error list and the 600 s retry for events).
- The drive's start step and how it judges a launch record whose session ended without a report (`crates/greenlift-programme/src/programme/launch.rs`, `record::judge`, `record::liveness`).
- `~/.local/state/relais/drive/1842bd607c38-follow-ups/pass.log` and the `dcf488b4b56c-fleet-orchestrator` pass log, 13:45Z to 14:30Z.

## Answer looks like

A decision on each question, and for each change a test: a pass whose last
session ended on `ENOTFOUND` less than N s ago starts no session and says so
in its pass log; a ticket whose session ended on a connection error is
started again first at the next pass once the API answers.; the wait between
probes grows to its cap and is jittered (a test with a seeded random source).

## Resolution

gist: the tick starts nothing while the API cannot be reached, probes with a
doubling jittered wait, and then starts the cut-off tickets first.

1. **Starts during an outage.** A launch or event run that ended on a
   connection error trips a host-wide gate (`orchestrator/outage.json`). While
   it holds, no Mac ticket session and no local event run starts, and
   `pass.log` says `api unreachable since …`. With no error on record a pass
   makes no network call.
2. **Interrupted tickets.** Yes: a ticket whose newest Mac launch ended on a
   connection error makes no `ended` event. It is ready again in the `salvage`
   tier, first within it (ADR-0021 keeps its tiers). The 25th such launch in a
   row is judged by an `ended` event.
3. **Backoff.** `greenlift_core::backoff` holds the doubling and the jitter,
   used by the gate (60 s to 600 s) and by refused successor launches. Event
   retries that died of the network wait for the gate instead of the fixed
   600 s.

`decided-by: agent (ADR-0080)`; reopen: set status = "open" in this file.
Plan and reviews: `docs/plans/2026-12-27-tick-waits-for-api.md`.
