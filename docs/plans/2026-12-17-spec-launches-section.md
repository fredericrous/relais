---
status: done
branch: prog/follow-ups/f199-spec-launches-section
repos: [relais]
ticket: relais:follow-ups/f199-spec-launches-section
---
# SPEC section 31 describes `relais programme launches`

## Goal

`docs/SPEC.md` section 31 does not mention `launches` or its heartbeat; only
the command's help text does. Add one paragraph after the claims paragraphs,
in the section's voice, agreeing with the help text.

## Steps

1. Add a `launches` paragraph to section 31: the records it reads, the five
   states, the heartbeat and its source (transcript for a detached session,
   the record for a pod actor), `--json`, `--prune`, exit codes.
2. Docs checks: the pre-commit gate (`greengate`) runs them at each commit; `greenbelay quiet -- cargo test -p relais --lib cli` exited 0 after the help-text edit.

## Code review

none (docs only)
