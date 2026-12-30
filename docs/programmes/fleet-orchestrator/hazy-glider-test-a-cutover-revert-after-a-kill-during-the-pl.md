+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# test a cutover revert after a kill during the plugin install

## Question


Add a test to the cutover job's suite (`scripts/greenlift-cutover.py`, merged in PR #1731) for a revert after the job is killed during the plugin install (step 7). The revert must leave 0.125.0 able to read its state and lift only the job's own stop. Filed from the leftovers of salty-harbor.

## Resolution

gist: `KilledInTheInstall` in `scripts/test_greenlift_cutover.py` kills the job inside step 7's `greenlift install` and checks the restart's revert: 0.125.0 reads its state again, and only the job's own stop is lifted.

The test runs `Job.swap()` on a temporary home whose fleet is migrated, with fake `relais` 0.125.0, `greenlift` and `claude` executables, and raises a `BaseException` right after the install command, which is all a SIGKILL leaves. A fresh `Job` built from the receipt on disk then runs. In both cases (the job's stop, someone else's) the outcome is `reverted`, `~/.local/state/relais` is a real directory again, `bin/relais --version` prints 0.125.0 (the fake exits 1 unless that directory holds the ledger), `bin/greenlift` is gone, settings.json is the copy from before and the half-written one is kept as `settings.json.replaced`, and the relais plugin is back without greenlift's. The old binary runs `orchestrator start` once for the job's stop, and its fake exits 1 unless state, settings.json and the plugins are all back by then; it never runs for a stop with another reason, both receipts saying `own_stop: true`. Each of four mutations fails the test on its own: dropping the kill-time settings restore, dropping the `is_our_stop` term in `lift`, restoring settings before the old plugin's install, and lifting right after `migrate --revert`. The fakes stand in for the binaries, so whether the real 0.125.0 reads the reverted state is left to `greenlift_cutover_scratch.py`. No change to `scripts/greenlift-cutover.py` was needed.
