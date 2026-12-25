+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# verification profile scoped by crate

## Question

relais's `verification.profiles.default` runs the whole workspace's tests, so a run that touches only `greenlift-programme` and the `relais` CLI spent most of its 2.8 h budget queued for host slots (run-662f95bc99ec8-cd3e, budget_exhausted). Can the profile run only the crates a candidate touches, plus their dependants, and still catch what CI catches?

## Look at

`relais.toml` `[verification.profiles.default]`; run-662f95bc99ec8-cd3e journal

## Answer looks like

A profile that runs `cargo test -p <touched crates and dependants>`, measured on two past runs.

## Resolution

gist: no change: `relais` depends on every other crate and holds 86 to 90% of the suite's test time, so a crate-scoped profile saves 9 to 13% of it; the budget went to the slot queue.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/murky-guava-verification-profile-scoped-by-crate.md

**No, not usefully.** The profile keeps the whole suite. Measured 2026-12-24.

**The dependants always include `relais`.** `cargo metadata` shows every other
workspace crate reaching `crates/relais`, directly or (`greenlift-ports`)
through `greenlift-ledger`. Any candidate that touches a crate therefore runs
the `relais` tests, which are most of the suite.

Two past runs that touched only `greenlift-programme` and `relais` crates,
with the per-binary times of their full `cargo test` logs (`attempt1-cmd6.log`)
summed by crate:

| Run | Suite's test time | `relais` | `greenlift-programme` | The 8 other crates (what scoping skips) |
| --- | --- | --- | --- | --- |
| `run-662ed74a80377-104d5` | 1628 s | 1462 s | 18 s | 148 s (9%) |
| `run-662ca5003e058-1480` | 1490 s | 1286 s | 16 s | 188 s (13%) |

These are computed from the logs; no scoped suite was run. The build time a
scoped run would save was not measured. Even if it saved the whole build (2m29
and 4m11), the cut would be 17% and 25%.

**The cited run never reached the tests.** `run-662f95bc99ec8-cd3e` spent about
2 h after its candidate in the host slot queue and 33 s in checks (`make
toolchain`, `cargo-fmt`), then ended `budget_exhausted` while still queued. A
shorter suite would not have changed its own path. Since then a host-slot
overrun extends the total budget (01b6fd3568).

**Where the time goes.** The 34 runs whose events or manifest name the
`child-cycles-ledger` gate (only this profile has it), 2026-12-17 to 12-24. A wait is
counted against the check that started after it:

| Check | Times run | Host slot wait | Run time |
| --- | --- | --- | --- |
| `make toolchain` | 80 | 14.2 h | 0.01 h |
| `clippy` | 42 | 6.5 h | 2.31 h |
| `pre-commit-cargo-test` | 42 | 4.8 h | 14.95 h |
| `module-cycles` | 36 | 4.7 h | 0.10 h |
| `cargo-fmt` | 37 | 4.5 h | 0.23 h |
| three `child-cycles-*` gates | 103 | 9.0 h | 0.08 h |
| `plugin-test` | 22 | 0.9 h | 0.16 h |
| all | | 44.6 h | 17.8 h |

At 9 to 13%, scoping would save about 1.3 to 2 h of the 14.95 h of tests. Each
command takes its own turn in the queue, so the four cycle gates waited 13.7 h
to run for 0.18 h. That is the larger lever, and it needs no loss of coverage.

**What scoping would cost.** The gate is `amont run --stamp
pre-commit-cargo-test`, whose declaration is a plain `cargo test`. A `cargo
test -p …` command records no stamp for it, so a base could no longer be proven
by that stamp and its baseline skipped.
