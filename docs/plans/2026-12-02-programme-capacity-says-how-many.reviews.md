# Full reviews: Programme capacity says how many

Panel seated from the files (`areas=cli,contract,lang:rust`), all on sonnet. Codex not run (ticket agent).

## Round 1 (body 467506d223cc)

- **architect** approve-with-changes (20k, 25 s). 1 blocking: keep a ceiling of 3 until ADR-0092 is amended. Rejected: the ticket asks for no constant 3; ADR-0092's 3 copies this host's cap; amendment filed as a follow-up. 2 high: a session's slots beyond its claims are demand. Accepted. 3 medium: mark the fallback in `--json`. Accepted (`fallback`). 4 low: the admission lock. Accepted (Decision log).
- **backend** approve-with-changes (24k, 48 s). 1 high: same as architect 2. Accepted. 2 medium: expected values, exit tests, JSON contract. Accepted. 3 medium: `po` in Code review. Rejected: no code-review profile agent for po. 4, 5 low: picture arithmetic, unparsed claim path. Accepted.
- **lang:rust** approve-with-changes (29k, 41 s). 1, 2 high: use `verify::host_plan`, `status_in_on` with `plan.machine`, and `shared_host_slots`. Accepted. 3-5 medium: `slot_dir_problem`, contention upper bound, test lease setup. Accepted. 6, 7 low: input struct, weight-2 comment. Accepted.
- **po** approve-with-changes (19k, 25 s). 1-3 high: a cap-4 test, expected values of the measured run, the dead-claim cost. Accepted. 4 medium: the fallback of 1 for `GREENGATE_HOST_SLOTS=0`. Accepted (Decision log, release note). 5 low: one PR. Accepted.
- **tui** approve-with-changes (18k, 24 s). 1 high: error lines. Accepted (existing lines, pinned). 2, 3 medium: fallback wording, stream order and quiet `--json`. Accepted. 4, 5 low: ASCII, lock stall. Accepted.
- **unix** approve-with-changes (18k, 23 s). 1 medium: a fallback marker. Accepted. 2 medium: retry a busy lock. Rejected: `status_in_on` does not fail on a busy lock. 3, 4 low: quiet `--json`, EPIPE. Accepted.

## Round 2 (body 198c73e194fb)

- **backend** approve (35k, 20 s). All resolved. Low, carried: name the owner of the stall measurement; widen the identical-records comment beyond weight-2.
- **lang:rust** approve (38k, 19 s). All resolved. Low, carried: the test holds the `Lease` from `poll`, not the `Waiter`; the release note says `fallback` text is not parsed.
- **architect** approve-with-changes (28k, 15 s). Ceiling now medium, accepted as rejected for behaviour; the ADR-0092 amendment ticket is filed before merge. Medium, carried: one shared slot-pool resolution in `verify/heavy.rs` instead of a third copy. Low, carried: name the function made public.
- **po** approve-with-changes (26k, 15 s). Carried: the stall trigger (more than 30 min on dead claims, or over 10% of `free` 0 answers with no live session, holds or rolls back until t21) goes into the follow-up ticket. Medium, carried: a `shared_host_slots` test; `heavy.rs` changes no behaviour.
- **tui** approve (26k, 12 s). Low, carried: the release note lists `fallback`; the fallback writes at most two stderr lines.
- **unix** approve-with-changes (26k, 11 s). Medium, carried: a closed-stdout test; an invalid machine.toml warns on stderr while using the default directory.
