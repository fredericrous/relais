---
id: report-cost-and-outcomes
code:
  - crates/greenlift-report/src/report/
  - crates/greenlift/src/cli/report.rs
  - crates/greenlift/src/cli/counter.rs
  - crates/greenlift/src/seed.rs
  - crates/greenlift-routing/src/learn/summary.rs
  - crates/greenlift-routing/src/learn/drift.rs
  - crates/greenlift-routing/src/router/report.rs
  - crates/greenlift/src/native_pricing.rs
  - crates/greenlift-core/src/orchestration/
  - crates/greenlift/src/cli/learn.rs:seed_command
  - crates/greenlift/src/cli/learn.rs:report_seed_result
  - crates/greenlift/src/cli/learn.rs:guard_failure
---
# Report cost, outcomes and counters over many runs

## Scenarios

### cli:greenlift report

**Trigger.** A person asks for cost and outcome figures since a date.
**Outcome.** Cost and outcome figures since the date are shown.

### cli:greenlift report runs

**Trigger.** A caller asks for when each run started and ended.
**Outcome.** Each run's start and end are listed.

### cli:greenlift counter

**Trigger.** A person asks for the shared day counter, dropped spend and waiting settles.
**Outcome.** The day counter, dropped spend and waiting settles are shown.

### cli:greenlift usage import

**Trigger.** A person or the report imports the usage the orchestrating session spent from its transcripts.
**Outcome.** The session's usage is imported once and counted in the report.

### cli:greenlift dataset seed

**Trigger.** A person seeds a new ledger with a described set of runs to check the report.
**Outcome.** The ledger is seeded with the described runs so the report can be checked.

## Rules

- Figures cover the runs since the date given and no others.
- Usage the orchestrating session spent is included, apart from the runs' own cost.
- Dropped spend and waiting settles are shown by the counter.
- A report over a ledger with no runs says so rather than showing zeros as results.
- A seeded ledger yields the figures its description implies.
- The report's machine-readable form carries the same figures as its text.
- Usage is priced from the machine's own price table, then greenlift's built-in list; usage on a model neither names has an unknown cost, never zero.
- Importing usage twice does not count it twice.
- A machine-readable failure is one `{"error","exit"}` object on stdout.
- Outcomes by worker model count each run once, under the model that wrote its candidate; a contained salvage counts toward that model's success, an infrastructure stop is kept out of its rate, and who answered a salvage is shown beside the count.

## Notes

Report cost, outcomes and counters over many runs since a date, including usage the orchestrating session spent.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift report`: run-a-task-verified
- `cli:greenlift report runs`: run-a-task-verified
- `cli:greenlift counter`: -
- `cli:greenlift usage import`: -
- `cli:greenlift dataset seed`: -
