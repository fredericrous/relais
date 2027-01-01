+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a refused report names a local branch the checkout lacks

## Question

From dapper-bell (greenlift PR #1859), filed by its fold.
On the deployed primary, at 22:38:19, `dapper-a`'s refused report said
`its commits stay unpushed on local branch prog/r1/t1`, yet its stand-in
session created no branch and the checkout listed `main` alone. The line is
built at `crates/greenlift/src/cli/programme/drive/fleet.rs:1074` (low,
wording). Make the refused report name the local branch only when the checkout
holds it, and say otherwise that nothing is left unpushed, with a test.

## Look at

- dapper-bell's Resolution ("One wrong line") and its evidence in
  `~/.claude/greenbelay/attestations/dapper-bell/`.
- `crates/greenlift/src/cli/programme/drive/fleet.rs` near line 1074.

## Answer looks like

A PR whose test holds that a refused report for a ticket with no local `prog/`
branch does not claim commits stay unpushed on one.

## Resolution

gist: a refused report names the local `prog/` branch only when the checkout holds it, else says nothing is left unpushed here.

`say_refused` checks `refs/heads/prog/<slug>/<id>` in the map checkout
(`Pass::holds_local_branch`); a checkout that cannot be read is said to be unread, and that commits may stay unpushed.
Test: `a_refused_report_names_the_local_branch_only_when_the_checkout_holds_it`.
