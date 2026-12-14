+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t03-adjustment-shape", "t04-activations-ledger"]
repos = ["relais"]
+++
# The decision record for learned routing

## Question

Which decision does the relais ADR for Phase 8 record: that the router's
learned adjustments are served inside the envelope the person grants at
install, under the four gates, with automatic rollback (an extension of
ADR-0001 and ADR-0003), and whether SPEC §30 and §16 are amended in the
same record. The next free ADR number is checked at that time (0015 is
referenced by the learning-loop plan at line 36).

## Look at

- `.adr/records/0001-*.md`, `0003-*.md`, `docs/SPEC.md` §16, §17, §30, the
  Resolutions of the two tickets this one waits on.

## Answer looks like

The ADR's key, choice and reason, agreed by the person, written in the
same PR as the first serving plan.

## Resolution

gist: ADR-0019 (`routing.learned-activation`): a stratum passing all four gates is activated only inside a separate `[session_routing] auto_activate` grant the person records, rolled back by the early trigger or `router rollback`; SPEC §30 gains an Activation paragraph and §16 is unamended.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/phase8-learner/t05-adoption-adr.md

Branches:

1. **Which decision:** the extension of ADR-0001 and ADR-0003 as asked (envelope, four gates, automatic rollback), plus a separate `auto_activate` switch so routing `on` never implies activation (the map: whether automatic activation is on is the person's).
2. **SPEC:** §30 amended (Activation paragraph); §16 not amended, because a count comparison trains nothing; a Laya backend would amend it.
3. **ADR number:** 0019 (0018 was taken by t03; the learning-loop plan's 0015 reference is stale).
4. **Where the learner runs:** activated only by `relais router evaluate` on demand or from a cycle; `relais report` evaluates and prints; never in `router-state` (settles that open fog item).
5. **Unwritten here:** the serving plan. No serving plan exists yet, so the record lands alone; the build plans cite it.
