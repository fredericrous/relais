+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the stranded doc comment says SIGTERM always removes ref locks

## Question

The doc comment on `output` in `stranded/repository.rs` says SIGTERM makes `git fetch` remove the ref locks it holds. That is not always true: a signal during the ref writes can leave a 0-byte lock (see curly-yarn). Correct the claim wherever it appears.

## Look at

- `crates/greenlift/src/stranded/repository.rs`: the doc comment on `output`.
- `changes/stranded-fetch-stops-gracefully.md` and `features/stop-a-running-command.md`, which may state the same claim.

## Answer looks like

Each of the three places says what git removes on SIGTERM and SIGINT, and names the ref-write window where a lock can stay, or the claim is gone. A grep for "remove the ref locks" and "lock files on SIGTERM" finds no uncorrected line. The change is a doc fix only, and `relais programme check` exits 0.

## Resolution


## Handoff

2027-01-02, held. The doc edits of the plan `docs/plans/2027-01-02-lock-removal-claim-corrected.md`
are committed on this branch and meet its phrase counts; `cargo fmt --check` and `relais programme
check` exit 0. relais run `run-6640ce1a8d17d-5e2a` ended `budget_exhausted`: the check
`pre-commit-cargo-test` used the whole work budget on a loaded host, so the candidate is not
verified by relais. Next: verify it (`kind: verify`, `candidate {run: run-6640ce1a8d17d-5e2a}`),
then close this ticket and land the branch. If `curly-yarn` landed first, reread the sentences
against its sweep.

leftovers:
- the same unqualified claim stays in `map.md` (the keen-silo fold line) and in keen-silo's
  Resolution: dated records of one experiment, which this ticket does not edit.
