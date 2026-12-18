+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Does ADR-0080 cover a grilling ticket whose mode is hitl, decided by the agent?

## Question

Filed from [t05](../phase8-learner/t05-adoption-adr.md)'s final answer (PR
#1020, `862db63c3`). t05 is `type = "grilling"` and `mode = "hitl"`, but its
Resolution reads `decided-by: agent (ADR-0080)`. ADR-0080's
`work.programme-map` decision says a grilling or prototype ticket is decided
by the agent with its recommendation and recorded `decided-by: agent`, and
that a ticket whose mode needs the person is never chosen by a handoff. Does
that rule cover a grilling ticket that is `mode = "hitl"`, or does `hitl` mean
the person must decide? ADR-0018 (t03) set the same precedent, and its
Resolution is also `decided-by: agent (ADR-0080)`. `greentopo show ADR-0080`
reports no such record at this checkout, so the rule is read from the
vendored pack.

## Look at

- `.adr/packs/decisions.pack`, ADR-0080, key `work.programme-map`: the grilling
  rule, and the sentence on a ticket whose mode needs the person.
- `docs/programmes/phase8-learner/t05-adoption-adr.md` and
  `docs/programmes/phase8-learner/t03-adjustment-shape.md`: the `mode` line and
  the `decided-by` line of each.

## Answer looks like

Either a sentence confirming that a `hitl` grilling ticket is decided by the
agent under ADR-0080 (and the two Resolutions stand), or a decision that
`hitl` means the person decides, with t03 and t05 reopened by setting
`status = "open"`.

## Resolution

gist: a `mode = "hitl"` grilling ticket run in a drive is decided by the agent under ADR-0080; the t03 and t05 Resolutions stand.

Yes. In a ticket's front matter, `hitl` means the ticket needs the person
*outside a drive*, and that is how the relais `programme` skill defines it:
`mode = "afk" # afk (agent alone) | hitl (needs the person outside a drive)`.
Its ticket-type table lists grilling as `hitl` and says: "Outside a drive, the
person answers ... In a drive, the agent takes the recommendation and records
`decided-by: agent` (ADR-0080)". ADR-0080's `work.programme-map` text in
`.adr/packs/decisions.pack` says the same about the drive: "the person's
approval of a programme covers its tickets ... A grilling or prototype ticket
is decided by the agent with its recommendation ..., recorded `decided-by:
agent` in the Resolution and reopenable".

The two rules apply at different times and do not conflict. "a ticket due later than today or whose
mode needs the person is never chosen" is in the handoff clause: a session
choosing its next work outside a drive skips a `hitl` ticket because the person
is not there to answer. The drive clause covers the case where the person has
already approved the programme: their approval decides the ticket's questions,
so the agent takes the recommendation.

[What a learned adjustment is, and how the plugin applies it](../phase8-learner/t03-adjustment-shape.md)
(t03) and [The decision record for learned routing](../phase8-learner/t05-adoption-adr.md)
(t05) are `mode = "hitl"` grilling tickets. Both were closed by drive sessions,
so their `decided-by: agent (ADR-0080)` Resolutions are correct and neither is
reopened. `greentopo show ADR-0080` finding no record at this checkout is
expected: ADR-0080 is a fleet decision that lives in the vendored pack, not in
relais's own `docs/adr/`.

No change to any code or config. No follow-ups.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f174-hitl-grilling-decided-by-agent.md
