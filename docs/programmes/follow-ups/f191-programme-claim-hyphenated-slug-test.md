+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Pin a hyphenated programme slug and ticket id in a relais unit test

## Question

Filed from decisions follow-ups f248 (2026-12-16). f248 showed live that
`relais programme claim` and `frontier` read `prog/follow-ups/f248-…` as one
whole slug and one whole id. relais's tests only use short slugs and ids
(`prog/p/t2`, `prog/demo/D`); no unit test has a hyphenated one. Add one that
claims and reads the frontier on a `prog/<hyphen-slug>/<hyphen-id>` branch.

## Look at

- `crates/relais/src/programme/load.rs` (`branch_plan`, `ref_heads`) and its tests.

## Answer looks like

A test whose slug and id both contain a hyphen, failing if either is split.

## Resolution

gist: `a_hyphenated_slug_and_ticket_id_are_read_whole` pins `follow-ups` and `f248-some-slug` through `branch_plan` and `ref_heads`; a prefix id or slug matches nothing (#1143).
