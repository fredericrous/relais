# Full reviews: primary holds fleet rows

Round 1 (body ed6bda647e8a): seven seats, all approve-with-changes, all on sonnet.

| Seat | Tokens | Seconds | Findings |
|---|---|---|---|
| backend | 66k | 78 | atomicity of the new writes; tenure stale after a rollback; `LeaseLost` on a write may be a re-claim; new checks must run in the client; sweeps skip events; the bump pull request; picture (rejected: stays small) |
| architect | 67k | 78 | the homelab tick has no operator identity; rollback breaks `resume`; a rearm was not expressible |
| lang:rust | 78k | 68 | the lock a fleet write takes; NULL-only backfill; checks in `run_all_with_clock`; sweeps; prefix match, `/`, byte order |
| platform | 32k | 67 | rollback and `tenure_epoch`; Phase 4 checks; the revert |
| po | 61k | 65 | claiming just to read ends `resume`; tick identity; the equal key (edit of homey-quill rejected: a leftover); Phase 4 proof |
| tui | 33k | 22 | the `event` row's key, order and test |
| unix | 35k | 45 | older readers of `event`; backfill; the feature doc |

Rejected in part (backend 2): a release does not end the tenure; it changes only with the holder.

Round 2 (body 2c593d084126): backend, architect, platform, po, tui approve; lang:rust and
unix approve-with-changes. No high or blocking finding. Carried into implementation:

- lang:rust 1 (medium): checks that session sweeps leave events alone, that ids sort by bytes (`B`, `a-c`, `ab`) and that `/` is refused.
- lang:rust 2 and unix 1 (low): `/` is refused in `claim_event` (`slug`, `key`) and `write_fleet_row` (`slug`, `id`, `key`) too.
- platform, backend: check the trigger in `pg_trigger` and no NULL `tenure_epoch` after the rollout.

Codex: not run, usage limit until 2026-12-26 (exit 1).
