---
id: read-actor-denials
code:
  - crates/greenlift/src/actor_denials.rs
---
# Read an actor's denials

## Scenarios

### gateway-log-read

**Trigger.** A caller passes the egress gateway's log text for one actor's run.
**Outcome.** The refusals the gateway logged for that actor's SAN in the run window are returned as verified denials, with the count of suspected ones and how far the log can be trusted.

### gateway-log-unread

**Trigger.** A caller reports that the egress gateway's log was forbidden or could not be read.
**Outcome.** Coverage is Unknown with that reason, no denial is verified, and the suspected count from the actor's own output is still given.

## Rules

- Only lines that name the actor's exact SAN count, and only those inside the run window; a line with no time counts as inside it.
- A verified denial is a line in which the gateway itself refused the connection or request: TLS to an address no rule names, a 403 with no upstream, a non-HTTP attempt, or a passthrough connection with no healthy upstream. An `[egress]` line with code 403 counts too, though no gateway build prints one today.
- A passthrough to an allowed host that resolves to no address reads the same as a refused one, and is counted as verified.
- A 403 that the called service answered is not a denial.
- A verified denial names its target and its time when the log gives them, and leaves them out otherwise.
- A non-HTTP byte stream names no target, so it takes that of the actor's latest opened tunnel, which can be the wrong one when two are open at once; it names none when the log holds no opening line of the actor, or when the latest one is outside the run window or has an unreadable time.
- A failed name lookup leaves no gateway line, so it is only suspected: it is counted from the actor's own output and never listed as verified.
- Coverage is never complete: with the log read back to the run's start it is Incomplete, so an empty list of denials does not mean the actor was refused nothing.
- Coverage is Unknown when the log was not read, when the gateway pod is newer than the run's start, or when the actor's output shows an allowed call yet the log holds no line of it in the run window (a line of it with an unreadable time is enough to rule this out).
- Denials read from the log are kept when coverage is Unknown.
- A line that is no actor's access record (the gateway's own logger lines aside), and a line of this actor whose time cannot be read, are counted and named in the coverage text.
- An access record of an unrecognised shape is not a denial and is not counted as unrecognised, so a new form of refusal would not show.

## Notes

Nothing calls it yet: it has no consumer until the coordinator reads the gateway log (fleet-orchestrator ticket good-moon grants that read). It takes the log as text and does no read of its own.

After, per Scenario (the source of `depends_on`):

- `gateway-log-read`: -
- `gateway-log-unread`: -
