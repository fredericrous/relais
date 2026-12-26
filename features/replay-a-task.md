---
id: replay-a-task
code:
  - crates/greenlift/src/cli/replay.rs
  - crates/greenlift/src/cli/learn.rs:judge_trial_command
---
# Replay a task under a candidate recipe

## Scenarios

### tool:replay

**Trigger.** The model calls the replay tool for a task and a candidate recipe.
**Outcome.** The replay runs and its trial is returned to the model.

### cli:greenlift dataset replay

**Trigger.** A person or the plugin replays the accepted run of a task under a candidate recipe.
**Outcome.** The accepted run is replayed in a scratch checkout and one arm's trial is recorded.

### cli:greenlift dataset judge-trial

**Trigger.** A person records a ground-truth verdict on a review-rejected replay trial.
**Outcome.** The verdict is recorded on the trial.

## Rules

- A replay runs in a scratch checkout and never touches the repository.
- A replay records one arm's trial against the task's accepted run.
- A review-rejected trial can be judged by a person, and the verdict is kept.
- Only a task with an accepted run can be replayed.
- A replay of the same task and recipe is recorded once.
- A replay that cannot start says which input is missing.

## Notes

Replay a task's accepted run under a candidate recipe in a scratch checkout, recording one arm's trial, and judge a rejected trial.

Rule check: the code cannot establish "A replay of the same task and recipe is recorded once". `replay_command` in crates/greenlift/src/cli/replay.rs mints a fresh trial id per replay (`mint_replay_trial`) and `insert_settled_replay_trial` in crates/greenlift-ledger/src/trials.rs writes each trial once, but no check refuses or merges a second replay of the same task and recipe.

After, per Scenario (the source of `depends_on`):

- `tool:replay`: run-a-task-verified
- `cli:greenlift dataset replay`: run-a-task-verified
- `cli:greenlift dataset judge-trial`: -
