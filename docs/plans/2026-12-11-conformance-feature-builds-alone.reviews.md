# Full reviews (reference): conformance feature builds alone

Every seat ran on sonnet; Codex ran last, on the body the panel accepted.

## Round 1 (body bfbbe4b2d7cd)

- backend: approve-with-changes (17k tokens, 14 s). 1 blocking `adds=contract`: accepted. 2 medium, seat backend in Code review: accepted. 3 low, dev-dependencies only: accepted. 4 low, `--locked`: rejected, no lint command uses it.
- lang:rust: approve-with-changes (17k, 14 s). 1 medium, never `--all-targets` or `--tests` on the check: accepted. 2 low, `cargo tree` feature check: accepted. 3 low, compare the two command copies: accepted.
- platform: approve-with-changes (15k, 17 s). 1 medium, the release claim holds for relais's own binary only: accepted. 2 low, lint job time from the PR run: accepted. 3 low, CI and Makefile commands compared: accepted.
- tui: approve-with-changes (13k, 10 s). 1 medium, an `@echo` and a step `name:`: accepted. 2 low, a plain recipe line: accepted. 3 low, the fragment's wording: accepted.
- unix: approve-with-changes (13k, 11 s). 1 low, bare command: accepted. 2 low, the revert check names E0432: accepted. 3 low, the copies compared: accepted. 4 low, `--locked`: rejected, as backend 4.

## Round 2 (body 6e5ffc3a72e3)

- backend: approve-with-changes (18k, 11 s). Round-1 findings resolved. Carried into implementation: verify that nothing arms a storage-full failpoint outside tests (medium); record the lint job's duration on main and on the PR (low).
- lang:rust: approve (14k, 10 s). All resolved; two low notes ask for no edit.
- platform: approve (15k, 9 s). All resolved. Carried: the fragment says the gain and the dev-dependencies rule together (low); the two `cargo tree` commands written out in full (low).
- tui: approve (15k, 8 s). All resolved. Carried: the fragment carries the dev-dependencies rule (low); "about 1.5 min locally" (low).
- unix: approve (12k, 7 s). All resolved. Carried: `cargo tree` runs with default edges, without `-e dev` (low).
- architect (first read): approve-with-changes (16k, 15 s). Carried: the feature comment and the fragment state the contract change, and the fragment names `relais-primary`; checking the client's manifest is the homelab programme's (medium). The two command comments point at each other (low).
- po (first read): approve-with-changes (14k, 12 s). Carried: a throwaway crate outside the workspace builds with only the feature (medium); the Resolution says the fix reaches the client only in the next tag after v0.108.0 (medium); a check of the client's manifest after that release, as a follow-up (low). Rejected: a rollback threshold for the lint job (low), since the step is one line to remove.

## Codex (body 6e5ffc3a72e3)

- codex: approve-with-changes. Carried: one feature-only check on the declared minimum Rust version, 1.89, since the plain msrv build never compiles the newly enabled helpers (medium).
