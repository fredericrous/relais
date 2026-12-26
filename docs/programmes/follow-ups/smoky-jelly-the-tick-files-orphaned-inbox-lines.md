+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The tick files orphaned inbox lines

## Question

Filed 2026-12-26 by the person, from a review of the multi-agent
design-pattern article (MachineLearningMastery, 2026-12-24). Its symptom
"agents duplicate work in a shared workspace" comes from "no clear ownership
rules", and the fix is to "assign clear ownership of each task or resource".
The repository inbox (`<git-common-dir>/greenharness/inbox.md`) is a shared
workspace with no owner once its writer is gone.

The rule today: a live session files its own lines at its boundary, and an
orphaned line (2 days old or more, or from an abandoned take) may be filed by
"any session". In practice no one does. On 2026-12-26 the greenbelay
SessionStart inbox notice showed orphaned lines in five repositories:

- duro-app: 5 lines, from 2026-12-23;
- greengate: 2;
- homelab: 3;
- relais and trade-agents: counts not shown.

Some are real bugs, for example greengate `ci wait` failing on Forgejo
`statuses: null`.

`relais programme file-inbox` ([beige-pear](beige-pear-file-inbox-lines-as-tickets.md))
already files lines as committed tickets with one pull request, and is
idempotent. Make the tick the owner of orphaned lines:

1. About daily, the tick runs `file-inbox` on each repository under the root
   whose inbox holds orphaned lines only. Lines under 2 days old whose session
   is alive stay theirs.
2. It opens the pull request and merges it on the repository's green, as a fold
   does. A refusal (forge unreachable, exit 23; partly filed, exit 25) is
   retried next time and appended to `events.jsonl` as `inbox_unfiled` after 3
   tries.
3. Slug: the repository's `follow-ups` map, as the notice says today.

## Look at

- `crates/relais/src/cli/programme/file_inbox.rs` and its exit codes.
- The tick's hourly steps (the worktree sweep) for where a daily step goes.
- greenbelay's SessionStart inbox notice for how "orphaned" is computed: use
  the same rule, not a second one.

## Answer looks like

A merged relais PR in which the tick files orphaned lines, with a test where an
orphaned line becomes a ticket and a live session's line is left alone, and a
count, one week after the release, of orphaned lines across the root (target:
none older than 3 days).
