+++
type = "grilling"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Does ADR-0080 cover a grilling ticket whose mode is hitl, decided by the agent?

## Question

Raised by the final answer of t05 (PR #1020, `862db63c3`). t05 is
`type = "grilling"` and `mode = "hitl"`, but its Resolution reads
`decided-by: agent (ADR-0080)`. ADR-0080's `work.programme-map` decision says a
grilling or prototype ticket is decided by the agent with its recommendation
and recorded `decided-by: agent`, and that a ticket whose mode needs the
person is never chosen by a handoff. Does that rule cover a grilling ticket
that is `mode = "hitl"`, or does `hitl` mean the person must decide? ADR-0018
(t03) set the same precedent, and its Resolution is also `decided-by: agent
(ADR-0080)`.

## Look at

- `.adr/packs/decisions.pack`, ADR-0080, key `work.programme-map`: the grilling
  rule, and the sentence on a ticket whose mode needs the person.
- `docs/programmes/phase8-learner/t05-adoption-adr.md` and
  `docs/programmes/phase8-learner/t03-adjustment-shape.md`: the `mode` line and
  the `decided-by` line of each.
- `greentopo show ADR-0080` reports no such record in the decision corpus at
  this checkout (it answered "did you mean ADR-0008?"). The rule is read from
  the vendored pack above.

## Answer looks like

Either a sentence confirming that a `hitl` grilling ticket is decided by the
agent under ADR-0080 (and the two Resolutions stand), or a decision that
`hitl` means the person decides, with t03 and t05 reopened by setting
`status = "open"`.
