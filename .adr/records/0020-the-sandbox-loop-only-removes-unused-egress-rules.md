---
id: ADR-0020
status: accepted
decisions:
  - key: sandbox.policy-adaptation
    choice: inside a `[sandbox] auto_narrow` envelope, relais may only remove a whole actor egress rule that a fixed count of clean runs did not use, restores it byte for byte when a run then needs it, never adds a rule from a denial, and never touches any other part of the sandbox floor
    first: true
    reason: an actor chooses what it gets denied on, so a denial cannot be evidence for allowing anything; removing an unused rule from a default-deny allowlist can only narrow reach, and restoring a rule a reviewed commit had put there grants nothing new
---
# 0020 — the sandbox loop only removes unused egress rules

## Context

The old loop was manual: a person read denials and edited rules (#164,
#170). Relais work now runs in actors, where the floor is the actor's
sandbox, no token or secrets or hostPath, and a default-deny egress
allowlist (homelab-offload t46). The one policy file a launch applies is
homelab repository's `egress-policy.yaml` for the relais actor (under its
substrate scripts). On 2026-12-24 it holds two rules, CLIProxyAPI and Forgejo, and
every run needs both.

What the gateway log can show limits what a loop can know (t51, t64):

- a denied name is NXDOMAIN and leaves no line, so denial coverage is never
  Complete;
- a successful `http` or `https` call leaves only an `[egress]` line with an
  address and a port, no host name;
- every `tlsPassthrough` connection is logged with its SNI.

## Decision

**What is observed.** For each ended ticket run in an actor: the gateway log
for the actor's SAN (`relais::actor_denials` for denials, the `[egress]`
and passthrough lines for use), the run's report, and the actor's own
output. The tick reads it; no model is called.

**What may change.** One thing: the removal of one whole rule from the actor
egress policy file, as a pull request to homelab. The loop writes no other
path: not the worker pods' Cilium policy, the actor template, a credential
grant (`namespace-policy.yaml`), a gate namespace's policy or a pod spec.

**Denials never widen.** The loop adds no rule, host or port from a denial.
Denials are reported in the daily digest, bounded and marked as the actor's
own text. A host that work needs arrives as an ordinary reviewed change.

**Who approves.** `[sandbox] auto_narrow = { granted_at, by, source }` in
machine.toml is the envelope, granted and revoked as `[learning]
auto_promote` is (ADR-0003): the install records it unless an `off`
tombstone is there, and the model's own writes of it are refused. Inside it
the pull request merges on green checks, with no person. Without it the loop
only reports what it would remove.

**Evidence threshold.** A rule is removed when 20 counted runs, spread over
at least 14 days, did not use it. A run counts when it ran under the current
text of the policy file, reported `DONE`, its log was read back to its start,
and every `[egress]` line in it maps to a rule of the file. An edit of the
file restarts the count. A rule is eligible only when the log can show its
use: a `tlsPassthrough` rule (by SNI), or a rule whose every host is an
exact in-cluster name the tick resolves to one stable address. Any other
rule is never removed by the loop. A read that fails, or a line that maps to
no rule, means the run does not count, never that the rule was unused.

**Rollback.** A removal is watched until 20 further runs have counted. It is
restored at once when a verified denial or the actor's own output names a
removed host, or when two runs in a row end without `DONE`. The restore is a
revert of the loop's own commit, byte for byte, and is the only addition the
loop ever makes. It passes the floor check below like any other write; a
restore that fails it, or finds the file edited since, becomes a ticket.

**Anti-flap.** A rule that was restored is not removed by the loop again
until a reviewed change edits that rule. One removal is under watch at a
time per policy file. After a restore, 10 counted runs pass before the next
removal.

**The floor is never edited.** Before each write the tick parses both files
and refuses unless:

> the new rule list equals the old one minus exactly one rule, or equals,
> byte for byte, the file as it stood before the loop's own removal,

and no rule in the result names `vault`, the apiserver by name or address,
`world`, or a wildcard host. A file that already holds such a rule is left
alone and reported. Removing from a default-deny allowlist cannot widen
reach, and t09's and t46's items other than egress are not in the one file
the loop writes. homelab-offload t26's apiserver rule for detached gate pods
is in a gate namespace's Cilium policy, which the loop does not write.

## Not built yet, on purpose

Today no rule qualifies: both are used by every run, so the loop would
change nothing. It is built when the actor policy holds an eligible rule
that not every run needs, which per-repository actor rules would bring
(fleet-orchestrator t59 and the GitHub launcher). It needs the coordinator's
read of the gateway log first.

Gate pods are outside this decision. Their denial signal is Hubble (t10),
their allowlist is a short reviewed Cilium policy, and nothing here changes
it.

## The stated limits

- "Unused in 20 runs" is not "never needed". A rule for a rare step can be
  removed, and the first run that needs it pays for it before the restore.
- A denied name leaves no log line. A run that needed a removed host may
  show it only in its own output; the two-runs rule is the backstop.
- The counts (20 runs, 14 days, 10 after a restore) are chosen, not
  measured. ADR-0003 uses 10 labelled runs; absence is weaker evidence.
- With bypass permissions the model can edit machine.toml. The guards stop
  an accidental grant, not a deliberate one, as in ADR-0001 and ADR-0003.

## Consequences

- `[sandbox]` will join machine.toml. A relais that does not know the table
  refuses it, so relais is upgraded before the table is written.
- Widening stays what it is today: a change somebody writes and reviews.
