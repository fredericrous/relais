+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The size-tree push gate fails on files a change does not touch

## Question

The `greenspotter-size-tree` push gate failed on fleet-orchestrator t36's
push (#862) on `crates/relais/src/prune.rs`, `seed.rs`, `reap.rs` and
`quiet.rs`, none of which the PR touched (on origin/main they are 1498,
1151, 631 and 759 lines). The land went through anyway. A gate that fails
on every push for main's own tree trains each session to land past it.
Which is right: split or waive those files (relais-modularise's 700-line
target, ADR-0089's 1000-line ratchet with `holds-until:` waivers), or make
the gate read only the files a push changes?

## Look at

- The gate's definition in the greengate config and what
  `greenspotter size` reports on origin/main.
- decisions ADR-0089 (`code.size-signals`) and the size note in
  `docs/programmes/relais-modularise/map.md`.
- How the land went through with the gate red (#862's session).

## Answer looks like

The gate passes on origin/main's tree, by waivers or splits in relais or by
a gate change filed in the repository that owns it, and a push that adds
lines to an over-limit file still fails.

## Resolution

gist: waive, do not change the gate — the 13 package-group findings `size --tree` printed on main's own tree are answered with `holds-until: 2027-03-31` waivers on line 1 of each group's entry file.

- The gate (`pre-push greenspotter-size-tree`, advisory) never failed on the files a push touched: it reads the whole committed tree by design, and on origin/main it printed only `group` findings (no file over 1000 lines; the ratchet held at 33 = merge-base). The land went through because the gate is advisory.
- Gate change rejected: report-only-new-groups is a design change to a decided signal (ADR-0089), recorded as the person's call in greenspotter follow-up f06. `group_lines` was not raised: it would hide future groups.
- A push that adds lines to an over-limit file still fails: the file ratchet and `size --staged` growth are untouched.
- The waivers expire 2027-03-31; renewing or splitting belongs to the relais-modularise programme.
- Plan: `docs/plans/2026-12-12-size-tree-group-waivers.md`.
