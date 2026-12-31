# Reviews: a second signal with no git read alive kills

- backend (sonnet): approve-with-changes, then approve; two low findings applied (Held cannot see a signal death; mutation message and load command). 39k + 28k.
- lang:rust (sonnet): approve-with-changes, then approve; one low, same as backend#1. 41k + 21k.
- unix (sonnet): approve, then approve; one low, same as backend#1. 28k + 31k.
- tui (sonnet): approve both rounds. 26k + 10k.
- codex: approve-with-changes; one medium, carried into implementation: the shared fake must not run the real removal when its own wait expires, it exits nonzero.

