---
status: active
branch: prog/follow-ups/f59-relais-check-follows-renamed-repos
repos: [relais]
adrs: []
ticket: decisions:follow-ups/f59-relais-check-follows-renamed-repos
---
# programme check follows a renamed repository

## Context

`relais programme check` accepts a ticket's `repos` entry only when a
directory of that name, holding `.git`, sits under the root. A checkout
rename (amont-agent to greenbelay) breaks every ticket naming the old name.

## Change

In `Programme::problems` (`programme/load.rs`) a `repos` name with no
directory of that name is also accepted when exactly one checkout under the
root has an `origin` URL whose last path segment (minus `.git`) is that name.
When nothing matches, the dangling-name problem keeps its text and gains the clause "(nor the origin of exactly one)" and the
one remedy: rename the ticket's `repos` entry to the checkout's directory
name, as one `repos`-only sweep over docs/programmes.

Only `check` changes; no alias list (a second record that drifts).

## Verification

Unit test over a temp root: a checkout `new-name` with origin
`.../old-name.git` satisfies `repos = ["old-name"]`; a name matching nothing
still reports, with the sweep message; the `ghost` CLI test follows the new
text. `cargo test -p relais programme`.

## Code review

backend

Observed (cargo test, `programme` and `--test it programme_cli`, all pass):
- `other` with origin `git@host:owner/old-name.git`, `repos = ["old-name"]`: `check` exit 0.
- plus `twin` with origin `https://host/owner/old-name`: exit 2, stderr names `old-name`.
- `ghost`: exit 2 with the exact new message, asserted in the `unknown-repo` case.
