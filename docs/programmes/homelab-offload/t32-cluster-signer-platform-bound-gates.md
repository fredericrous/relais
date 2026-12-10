+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["decisions"]
+++
# Amend ADR-0073: the cluster runs and signs platform-bound `x86_64-linux` gates

## Question

The person chose, 2026-12-10 (relais follow-ups f63, option b), that
`cargo test` runs on the cluster and the in-cluster signer signs it as a
platform-bound gate, so CI's `x86_64-linux` test leg skips on it. Today
only `platform=any` gates go to the cluster: ADR-0069's context says so
(the map's Destination was widened ahead of this ticket on 2026-12-10), and `ci.cluster-attestation-signer` (head
ADR-0073) already makes the principal `cluster-signer@x86_64-linux`.

Write the ADR that supersedes ADR-0073's `ci.cluster-attestation-signer`
head with one added clause: a gate declared for `x86_64-linux` may run on
the cluster, its pass is signed by the same signer as an `x86_64-linux`
block, and that block covers exactly CI's `x86_64-linux` leg under
`ci.platform-bound-checks-stay-strict` (never macOS or Windows). Check
whether `ci.platform-schedule` (ADR-0094) or greengate's placement code
names `platform=any` as the only cluster-eligible kind, and amend what does.

## Look at

- decisions `docs/adr/0069-…`, `0073-…`, `HEADS.md` rows
  `ci.cluster-attestation-signer`, `ci.platform-schedule`; the rule
  `ci.platform-bound-checks-stay-strict` (ADR-0087).
- greengate: where a gate's `platform` decides cluster placement.
- relais follow-ups f63's Resolution (the measured legs: ~41 Linux of ~140).
- decisions lesson: the new ADR, its HEADS row, `aval.pack` and the plan
  pointer land in one commit (the pre-commit gate checks the whole tree).

## Answer looks like

A merged decisions PR with the new ADR and its HEADS row; `greentopo
resolve ci.cluster-attestation-signer` names it. Decided by the person
(f63); the agent writes it.

## Resolution

gist: ADR-0104 (decisions#563) supersedes ADR-0073's `ci.cluster-attestation-signer`: a gate its repository's trusted conf declares for `x86_64-linux` may run on the cluster and is signed as an `x86_64-linux` block covering only CI's `x86_64-linux` leg.

- `ci.platform-schedule` (ADR-0094) does not name `platform=any` as the only cluster-eligible kind; no amendment. The "only `platform=any`" wording is in ADR-0053's Consequences and ADR-0069's Context (history) and in greengate's placement code, which t34 changes.
- The clause is inert until t34's greengate release; a skip also needs the cluster image to run CI's same command and tool version (`ci.skip-needs-the-same-command`).
- `greentopo resolve ci.cluster-attestation-signer` names ADR-0104.
