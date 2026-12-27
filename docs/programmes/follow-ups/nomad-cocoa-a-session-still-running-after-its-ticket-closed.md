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
