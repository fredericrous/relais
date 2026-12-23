+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# id check in other repositories CI

## Question

Which other repositories hold programme maps (decisions, homelab on Forgejo, duro-app, …), and how does each one's CI run `relais programme check --with-ref origin/main` with the `refs/programmes/ids/*` refs fetched, as relais's `programmes` job does after PR 4 of the ticket-id allocator plan?

Until a repository runs it, its maps get unique ids from `new-ticket` but its merge race stays open. The Phase 0 probe passed on Forgejo (create-only push through mTLS), so Forgejo needs the same job in `.forgejo/workflows/`.

## Look at

relais `.github/workflows/ci.yaml` `programmes` job and `scripts/check-programmes.sh`; each map-holding repository's workflows

## Answer looks like

A list of the map-holding repositories, and one ticket filed with `relais programme new-ticket` in each repository's own follow-ups map (that repository's CI job is its work), or a reason that repository is left out, with its cost named: its merge race stays open. Each repository runs relais's gate (the typed check output once it exists, or the script distributed from relais), never a copy that pins the message text on its own. This ticket's own work stays in relais.
