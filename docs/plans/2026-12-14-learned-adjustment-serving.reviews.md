# Full reviews: learned adjustment serving

Round 1 (all approve-with-changes), round 2 (backend, rust, typescript: approve).

- architect: cache gate and recovery rule, env signal one-way risk, typed `AlreadyActive`, downgrade note: accepted.
- backend: failure handling, observability, numbers, input→expected Verification, fold Phase 4, Picture, Code review reasons: accepted.
- po: post-release measure and rollback trigger, SQL stop path, `/model`-floored no-id test: accepted.
- tui: error text for a bad id, stderr warning, doc the env command: accepted; a debug log for plugin drops: rejected (no logging channel in the plugin).
- unix: env parsing rule, child-only env, stderr warning, v53 in one transaction: accepted.
- rust: read failure, `Inputs.echoes_activation`, `Option<u32>` legacy NULL, wire validation, `*` in the index test: accepted. Round 2 carried: check the migration runner wraps a step in a transaction.
- typescript: precedence, cache-gate no-id, `TaskState` field not derived from `explored`, env test: accepted; a shared vector file: rejected (round 2: withdrawn, keep the case tables identical on both sides).
