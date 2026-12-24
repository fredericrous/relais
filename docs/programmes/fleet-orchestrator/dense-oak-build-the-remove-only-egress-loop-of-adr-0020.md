+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t59-actor-launcher-for-any-forgejo-repo", "velvet-elder-actor-launcher-for-github-repos", "good-moon-coordinator-reads-gateway-log"]
repos = ["relais"]
+++
# build the remove-only egress loop of ADR-0020

## Question

Build the sandbox loop that ADR-0020 (`sandbox.policy-adaptation`) decides:
inside a `[sandbox] auto_narrow` envelope, remove one whole actor egress rule
that 20 counted clean runs over at least 14 days did not use, restore it
byte for byte when a run then needs it, and never add a rule from a denial.
It is built only if the actor policy then holds a removable rule that not
every run needs; otherwise this ticket closes saying so, with no code.

## Look at

- `.adr/records/0020-the-sandbox-loop-only-removes-unused-egress-rules.md`
  (the decision, and its floor: no rule may name vault, the apiserver, `world`
  or a wildcard host).
- The polar-plow Resolution (`polar-plow-sandbox-adapts-from-denials.md`):
  rollback and anti-flap rules.
- The actor policy in the homelab repository: the EgressPolicy rules present
  today. Today it has two rules, CLIProxyAPI and Forgejo, and every run needs
  both, so the answer is probably "nothing removable yet".

## Answer looks like

Either a merged change that implements the envelope, the counter, the
removal, the revert and the anti-flap rule as ADR-0020 states them, with a
test for each, and a `## Resolution` that links its PR; or a `## Resolution`
with `status = "closed"` that states the actor policy still has no removable
rule and names the rule count checked.
