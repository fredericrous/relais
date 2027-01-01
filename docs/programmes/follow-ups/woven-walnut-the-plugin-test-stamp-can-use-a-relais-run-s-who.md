+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the plugin-test stamp can use a relais run's whole time budget

## Question

During fleet-orchestrator still-chalk (greenlift PR #1869), the `plugin-test` stamp took 3686 s on a loaded host. That used up the whole time budget of relais run `run-663e2dd143632-8dbe`, and the run was held. Find why `plugin-test` runs so long under load. Then shorten it, scope it to the changed paths, or leave it out of a run's budget, and say which. See the gate timings in [murky-guava](murky-guava-verification-profile-scoped-by-crate.md). Filed from the leftovers of still-chalk.
