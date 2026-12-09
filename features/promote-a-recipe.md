---
id: promote-a-recipe
code:
  - crates/greenlift-routing/src/learn/comparison.rs
  - crates/greenlift-routing/src/learn/promote.rs
  - crates/relais/src/cli/recipe.rs
  - crates/greenlift-routing/src/route/candidate.rs
---
# Compare, promote and roll back a recipe

## Scenarios

### cli:relais recipe list

**Trigger.** A person lists recipe revisions.
**Outcome.** The recipe revisions are listed.

### cli:relais recipe show

**Trigger.** A person reads one recipe revision.
**Outcome.** The named revision is shown.

### cli:relais recipe diff

**Trigger.** A person diffs two recipe revisions.
**Outcome.** The difference between two revisions is shown.

### cli:relais recipe evaluate

**Trigger.** A person compares a candidate recipe with the live one over paired trials.
**Outcome.** The candidate is scored against the live recipe over paired trials.

### cli:relais recipe promote

**Trigger.** A person appends a candidate recipe to relais.toml.
**Outcome.** The candidate is appended to relais.toml as the live revision.

### cli:relais recipe rollback

**Trigger.** A person returns to the previous recipe revision.
**Outcome.** The previous revision becomes the live one.

## Rules

- A recipe is promoted only by a person's command.
- A promotion shows the revision to append and, only with --write, appends it to relais.toml and keeps the earlier revisions.
- A recipe is rolled back by appending a new revision that repeats the previous one, not by editing in place, and no evaluation is needed.
- Revisions can be listed, read and diffed without changing anything.
- A candidate is compared with the live recipe over paired trials.
- A recipe is never promoted without an evaluation.

## Notes

Compare a candidate recipe with the live one, inspect the revisions, and promote or roll back a recipe in relais.toml under the person's hand.

After, per Scenario (the source of `depends_on`):

- `cli:relais recipe list`: -
- `cli:relais recipe show`: -
- `cli:relais recipe diff`: -
- `cli:relais recipe evaluate`: replay-a-task
- `cli:relais recipe promote`: -
- `cli:relais recipe rollback`: -
