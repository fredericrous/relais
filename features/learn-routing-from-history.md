---
id: learn-routing-from-history
code:
  - crates/greenlift-routing/src/learn/cycle.rs
  - crates/greenlift-routing/src/learn/dataset.rs
  - crates/greenlift-routing/src/learn/decision_label.rs
  - crates/greenlift-routing/src/learn/envelope.rs
  - crates/greenlift-routing/src/learn/evaluate.rs
  - crates/greenlift-routing/src/learn/features.rs
  - crates/greenlift-routing/src/learn/fixtures.rs
  - crates/greenlift-routing/src/learn/learner.rs
  - crates/greenlift-routing/src/learn/mod.rs
  - crates/greenlift-routing/src/learn/predict.rs
  - crates/greenlift-routing/src/learn/registry.rs
  - crates/greenlift-routing/src/learn/revert.rs
  - crates/greenlift-routing/src/learn/salvage.rs
  - crates/greenlift-routing/src/learn/typed_gate.rs
  - crates/greenlift-routing/src/learn/typed_rollback.rs
  - crates/greenlift/src/cli/learn.rs
  - crates/greenlift-routing/src/review_outcome.rs
  - claude-plugin/hooks/learning.ts
  - crates/greenlift-core/src/task_labels.rs
---
# Learn routing from recorded history

## Scenarios

### cli:greenlift dataset build

**Trigger.** A person snapshots a versioned dataset from the ledger.
**Outcome.** A versioned dataset is written from the ledger.

### cli:greenlift dataset export-tasks

**Trigger.** A person exports the recorded tasks for the orchestrator to label.
**Outcome.** The recorded tasks are written out for labelling.

### cli:greenlift dataset import-task-types

**Trigger.** A person imports classified task types back.
**Outcome.** The classified task types are stored with their tasks.

### cli:greenlift train

**Trigger.** A person fits transforms and predictors on an owned dataset.
**Outcome.** Transforms and predictors are fitted and saved as an artifact.

### cli:greenlift evaluate

**Trigger.** A person compares a candidate artifact with baselines on held-out data.
**Outcome.** The candidate artifact is scored against the baselines on held-out data.

### cli:greenlift promote

**Trigger.** A person activates an evaluated artifact.
**Outcome.** The evaluated artifact becomes the active one.

### cli:greenlift rollback

**Trigger.** A person returns to the previous artifact.
**Outcome.** The previous artifact becomes the active one.

### cli:greenlift learn cycle

**Trigger.** A session or a person runs a learning cycle that builds, trains, evaluates and promotes inside the envelope.
**Outcome.** The cycle builds, trains, evaluates and promotes within the envelope.

### cli:greenlift learn last

**Trigger.** A person reads the most recent learning cycle.
**Outcome.** The most recent cycle's result is shown.

### cli:greenlift native review-outcome

**Trigger.** A person or the cycle ingests the plan-review outcomes ledger of another tool.
**Outcome.** The other tool's plan-review outcomes are ingested into the ledger.

### slash:/greenlift-learning

**Trigger.** A person grants or removes automatic promotion from the session.
**Outcome.** Automatic promotion is granted or removed.

### plugin:session.start

**Trigger.** A session starts and the plugin notes the last cycle and starts a due one.
**Outcome.** The last cycle is noted and a due cycle is started.

### plugin:tool.check Write|Edit|MultiEdit|NotebookEdit|Bash

**Trigger.** The model is about to write the automatic-promotion envelope.
**Outcome.** The write is refused, so the envelope stays the person's.

## Rules

- A dataset is a versioned snapshot of the ledger and never changes after it is built.
- An artifact is promoted only when its evaluation on held-out test records passes every evidence gate (coverage, quality floor, converged fits, calibration); it is not compared with the active artifact.
- A promoted artifact can be rolled back to its predecessor.
- Automatic promotion happens only inside an envelope a person granted.
- Learning uses recorded outcomes only, never unrecorded runs.
- The last learning cycle can be read.
- A learning cycle that finds nothing to improve promotes nothing.

## Notes

Build an owned dataset from the ledger, train, evaluate, promote and roll back routing artifacts, by hand or in an automatic cycle inside the person's envelope.

Rule check: the code cannot fully establish "never changes after it is built" for a dataset. `dataset_build_command` in crates/greenlift/src/cli/learn.rs names the file by the second and writes it with `std::fs::write`, so a second build within the same second replaces the first; nothing else rewrites a dataset file.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift dataset build`: run-a-task-verified
- `cli:greenlift dataset export-tasks`: run-a-task-verified
- `cli:greenlift dataset import-task-types`: -
- `cli:greenlift train`: -
- `cli:greenlift evaluate`: -
- `cli:greenlift promote`: -
- `cli:greenlift rollback`: -
- `cli:greenlift learn cycle`: run-a-task-verified
- `cli:greenlift learn last`: -
- `cli:greenlift native review-outcome`: -
- `slash:/greenlift-learning`: -
- `plugin:session.start`: -
- `plugin:tool.check Write|Edit|MultiEdit|NotebookEdit|Bash`: -
