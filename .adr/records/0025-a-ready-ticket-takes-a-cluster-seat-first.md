---
id: ADR-0025
status: accepted
decisions:
  - key: programme.ticket-place
    choice: "the drive starts a ready ticket in a cluster actor when it is eligible (no `place = \"mac\"`, the map's repository has a `[drive.cluster.<repo>]` launcher in the machine settings, and the ticket names no other repository), no cluster start of it failed that UTC day, and a cluster seat is free; else on the Mac, under the Mac's own rules. The rule is deterministic: no model chooses a place. An actor's `HELD fork-pr` report is not a hold: the drive ships the pull request with `greengate ship`, only when its head repository is the entry's `fork` and its branch is the ticket's, then folds `DONE <PR>`"
    first: true
    reason: the person accepted this rule on 2026-12-17 (fleet-orchestrator t55), because the Mac's load was 235 and the cluster should take eligible work first, not only the overflow
  - key: programme.host-session-cap
    choice: one count covers the host - the live `work` claims of every programme on the node, those of ended sessions and of sessions launched into a cluster actor left out - against the slot cap plus a headroom (`RELAIS_DRIVE_SESSION_HEADROOM`, else machine.toml `[drive] session_headroom`, else 2); with no slot manager the cap is 1 with no headroom; no session starts on the host while load shuts the host slots; a slot held by a session with no claim is reported and not subtracted. `[resources] cluster_seats` bounds the actors, counted as the larger of those listed and those launched and still live
    replaces: [ADR-0021]
    reason: a session in an actor uses none of the host's processor or memory, so counting its claim would give back none of the places the cluster is there to free
  - key: programme.start-asks-the-host
    choice: "every command that starts a ticket session on the host takes a place under the host session cap - the drive walk for its own launches, `relais programme relaunch` before it claims, `relais programme launch` by hand before the claim moves to the session - counted under `orchestrator/starts.lock` with the ticket's own claim left out; with no place it starts nothing, exits 3 and says `host_full`, `load_high` or `starts_busy`. `launch --cluster` takes a cluster seat and asks for no host place. A bare `claim` starts nothing and is not gated"
    replaces: [ADR-0024]
    reason: a cluster start that asked for a host place would wait for the very places it is meant to spare
---
# 0025 — a ready ticket takes a cluster seat first

## Context

fleet-orchestrator t55 decided which sessions start in the cluster and t56 counts its seats. Until t58 no tick launch left the Mac: the launcher was an environment variable of the whole process, and an actor's claim held one of the host's places. An actor cannot merge, so its last word is always `HELD fork-pr awaiting checks and merge: <PR>`, which a pass read as a hold.

## Decision

1. **Place.** The walk keeps the one order of ADR-0021 and picks the place ticket by ticket. A full Mac, a Mac shut by load and a spent worktree budget stop Mac starts only. The kill switch, a pause, a red main and a signal stop both.
2. **An actor that never started.** The launcher exits 75 only when no actor ran and none is left. The ticket keeps its claim and starts on the Mac, and not in the cluster again that UTC day. Any other end is an ordinary end: an actor may hold the only copy of the work.
3. **Merging an actor's pull request.** The report is text written inside the actor, so only the pull request's number is taken from it. The fork and the branch are read from the forge. `programme.stranded-work` merges code only with an implementation review on record on the node; this path does not ask for one, as the person accepted in t55 (answer 3): the actor ran its own review, and the record of it stays in the actor.

## Consequences

- With no `[drive.cluster.<repo>]` entry, or no `cluster_seats`, every start is on the Mac, as before.
- An older relais refuses machine settings that hold `[drive.cluster]`: remove the table before a downgrade.
- An older `relais programme check` reports `place` as an unknown key.
- `relaunch`, which an event run calls, still starts on the Mac.
- A pull request merged from an actor carries no review record on the Mac. When one that is not the ticket's own is merged, or fewer than 6 of the first 10 cluster starts end in a merged one, remove the table.
