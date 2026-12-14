---
status: active
branch: prog/follow-ups/f147-merged-branch-second-parent-claim-reads-merged
repos: [relais]
ticket: relais:follow-ups/f147-merged-branch-second-parent-claim-reads-merged
---
# Name the second-parent claim limit of branch_is_merged

## Goal

A fresh `prog/` claim cut from a commit that entered main as a merge's second parent has the shape `branch_is_merged` reads as merged. Git alone cannot tell it from a merge-commit merge (same tip, no commit of its own). A guard needs claims or worktrees, which `load.rs` deliberately does not read (f82: a live claim holds its ticket by itself). Decision: name the limit, do not guard. Rare (claims are cut from the default branch's tip, which is a merge commit, not its second parent, except right after a fast-forward-less odd cut) and the cost is one released ticket while a claim still holds it.

## Changes

- `load.rs`: the `holds-until:` comment on `branch_is_merged` names this limit beside the fast-forward one.
- SPEC "Standing": one sentence naming it.
- Ticket f147: Resolution, `status = "closed"`, `gist:`.

No behaviour change, no test.

## Code review

backend
