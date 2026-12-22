+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-21"
+++
# Check live that a tick launch opens its pane in the repository's herdr space

## Question

Filed from [f164](f164-herdr-space-per-repo.md)'s final answer (PR #1045),
whose Answer asked for a live check the session did not run. After the release
carrying #1045, a tick launch of a ticket in another repository (for example a
homelab ticket) opens its viewer pane. Does `herdr workspace list` show a
workspace labelled after that repository, with a tab named after the programme
slug, and does `herdr pane list` show the pane in it? Is a session that was
already shown in a legacy `<repo>/<slug>` tab of the `relais` workspace left
with one pane?

## Look at

- `herdr workspace list`, `herdr tab list`, `herdr pane list` after the launch.
- `~/.local/state/relais/watch/actions.log`, `herdr-pending`, `herdr-skip`.
- `f164-herdr-space-per-repo.md` Resolution.

## Answer looks like

A Resolution naming the launch, the workspace and tab labels, and the pane id.
If the pane lands elsewhere or a second pane opens, the herdr output that shows
it, filed as a new ticket.

## Resolution

gist: on relais 0.115.0 the tick's launch of homelab ticket t198 opened pane `w5S:p4` in tab `follow-ups` of the `homelab` workspace; each of the six live sessions has one pane. The legacy-tab case can no longer be observed live.

Read on 2026-12-22 at about 20:06Z, relais 0.115.0 (#1045 shipped in v0.112.0).

- Launch: t198-actor-digest-bump-launch-grant-read of homelab `follow-ups`, session 881ca6ad, started 20:03:10Z. `herdr workspace list` shows `w5S` labelled `homelab`, `herdr tab list` shows `w5S:t1` labelled `follow-ups`, and `herdr pane list` shows `w5S:p4` in it. `herdr pane process-info` on that pane shows `relais programme follow 881ca6ad…`.
- Other repositories: decisions f361 and f362 are `w5T:p2` and `w5T:p3` in workspace `decisions`, tab `follow-ups`; relais f179 and f221 are `w5V:p2` and `w5V:p3` in workspace `relais`, tab `follow-ups`. With homelab t196 (`w5S:p2`) that is six sessions and one `follow` pane each.
- `actions.log` has no line for these launches (its last line is 2026-12-19). `herdr-pending` is absent, and `herdr-skip` is unchanged since 2026-12-15.
- Legacy tab: no `<repo>/<slug>` tab is left, so no session shown in one could be checked today. The evidence is [f164](f164-herdr-space-per-repo.md)'s Resolution, which records from the upgrade to 0.112.0 on 2026-12-15 that no session got a second pane, and the `herdr.rs` tests of [f180](f180-herdr-open-legacy-tab-workspace-test.md), which cover the legacy lookup.
