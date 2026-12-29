+++
type = "grilling"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# how this Mac runs greenlift migrate when every drive session holds a claim

## Question


fluent-ferry is held: `greenlift migrate` refuses while the orchestrator runs or a claim is held, and every
drive session holds a claim. Decide how the migration runs with no person: for example a one-shot job
outside any session (launchd) that stops the orchestrator, waits for claims and runs to end, migrates,
installs and starts it again, with `greenlift migrate --revert` on failure. The other choice is to hand it
to the person as a `hitl` ticket. The steps are in fluent-ferry's `## Handoff`.

## Answer looks like

One way chosen, and the ticket that carries it out filed.
