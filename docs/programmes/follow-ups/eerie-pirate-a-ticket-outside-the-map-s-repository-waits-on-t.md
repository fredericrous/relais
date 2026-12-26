+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A ticket outside the map's repository waits on that repository's disk budget

## Question

The drive's worktree budget (f200) is read once per map, from the map's own
repository: `Pass::worktree_budget` takes `self.disk.repo_key` and that
repository's footprint (`crates/greenlift/src/cli/programme/drive/start.rs`,
`worktree_budget`), and the walk's gate (`has_worktree_room`, called from
`queue.rs` `Walk::start`) refuses every ticket of the map when it reads 0,
whatever repositories the ticket names. A ticket whose `repos` leave out the
map's repository therefore waits on a footprint it does not have.

Observed on 2026-12-26. `relais:fleet-orchestrator/good-moon-coordinator-reads-gateway-log`
has `repos = ["homelab"]`, is ready and is bumped (position 10, ready ahead of
every non-bumped ticket). At 07:51:23Z a host place was free.
`~/.local/state/relais/drive/dcf488b4b56c-fleet-orchestrator/pass.log` logged
`worktree budget: relais allows 0 more (free 39.1 GiB, floor 15.0 GiB, footprint 8.9 GiB, in flight 3); starting 0 of 4 ready`,
and the place went to `homelab:agents-many-nodes/lofty-fern-does-ci-eval-runner-class-routing-belong-to-g1`
(a factory ticket of another map, not bumped). The footprints the orchestrator
records (`~/.local/state/relais/orchestrator/footprints.json`) for the two
repositories, last five measures:

- relais (`dcf488b4b56c`): 7.34, 7.87, 5.93, 4.43, 8.94 GiB.
- homelab (`1842bd607c38`): 0.07, 0.03, 0.03, 0.03, 0.03 GiB.

good-moon's work is a homelab branch, already built and green (homelab pull
request 2529), and a check against the cluster. Its relais side is the
ticket's own Handoff and Resolution, a docs edit that builds nothing, so the
8.9 GiB the gate charges it is the size of a relais worktree with `target/`.

Should the gate read, per ticket, the budget of the repositories the ticket
builds in (its `repos`), and charge the map's own repository only the size of
a checkout without build output when the ticket does not name it? Or is the
map's footprint the right charge, because a ticket session can always build in
the map's repository?

Related, not duplicates: jaunty-orbit (says why a bumped ticket waits when its
repository's budget is 0; decided, being implemented) and wooden-kite (two maps
of one repository read different budgets in one pass).

## Look at

- `crates/greenlift/src/cli/programme/drive/start.rs`: `worktree_budget`, `has_worktree_room`, `repositories_of` (the ticket's repositories: the ones it names, and the map's own).
- `crates/greenlift/src/cli/programme/drive/queue.rs`: `Walk::start`, the budget gate before `start_candidate`, and `open_line`.
- `crates/greenlift-programme/src/programme/worktree_budget.rs`: `Budget::of`, `allowed`, `in_flight` (keyed by `repo_key`), `Footprints`.
- `docs/programmes/follow-ups/f200-repo-worktree-budget.md`: its question 1 asked for a cap "counted across every map that names the repository", because "a per-map cap would miss a ticket that reaches a heavy repository from another map's `repos`". Check whether its Resolution kept that, and whether the gate as built is per map instead.

## Answer looks like

A decision, and if it changes the gate, a test: a map in repository A whose
budget is 0, holding a ready ticket with `repos = ["B"]` while B's budget
allows one, starts that ticket (or the decision says why it must not, and the
pass log names the cause). When a ticket session's growth in the map's
repository is the reason to keep the charge, the answer says what that growth
was for the docs-only cases, measured.
