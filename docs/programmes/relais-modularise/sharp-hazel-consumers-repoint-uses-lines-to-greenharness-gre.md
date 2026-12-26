+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenbelay", "relais"]
+++
# Consumers repoint uses lines to greenharness greenlift

## Question

Other repositories still use `uses: fredericrous/relais/...` (the `rerun-unstarted` and `main-tests` actions, greenbelay's CI among them). They resolve only through GitHub's redirect, which holds while nothing is created at the old name. Repoint each reference to `greenharness/greenlift`, pinned to the same commit or a newer one.

## Answer looks like

- A search of the fleet's repositories finds no `fredericrous/relais` in a `uses:` line, and each repository's CI is green on the new path.
