# Full reviews: Relais is greenlift in the tree

Panel on sonnet, programme ticket session; codex not run.

## Round 1 (body 59128057ccbe)

- backend: approve-with-changes (53k, 69 s). #1 copy test rewrites real refs (rejected, dup po#1); #2 relais.toml unprotected (dup architect#2/#3); #3 stored refs/relais rows (accepted); #4 journal inside destination (dup architect#1); #5 old locks and in-place markers (markers via lang:rust#3; old internal locks rejected: orchestrator-stop refusal, plain-shell cut); #6 revert after greenlift writes (stated by Rollback); #7 .relais-holdout fallback (accepted).
- lang:rust: approve-with-changes (72k, 133 s). #1 journal (dup); #2 checkout preflight (accepted); #3 in-place markers (accepted); #4 protocol tag is write-only (accepted); #5 env strip both prefixes (accepted); #6 one commit (accepted); #7 rewrite ledger ref rows (rejected: map on read instead).
- platform: approve-with-changes (48k, 60 s). #1 version bump and CHANGELOG (accepted); #2 Rollback (accepted); #3 installer window (accepted); #4 tap owner, verify-brew, channel table (applied by hand without editing urban-timber; the re-enable is a fold leftover); #5 rehearsal and archive run (accepted).
- architect: approve-with-changes (45k, 64 s). #1 journal beside lock, resume (accepted); #2 protect both policy names (accepted); #3 consent.ts fallback (accepted); #4 missing checkouts (dup).
- po: approve-with-changes (29k, 43 s). #1 copy test isolation (accepted); #2 risk paths (accepted); #3 RELAIS_CHECK kept (accepted); #4 census classes (accepted).
- tui: approve-with-changes (27k, 36 s). #1 journal (dup); #2 per-step output (accepted); #3 revert refusals (accepted); #4 unmigrated machine refusal (accepted); #5 name set RELAIS_* (accepted).
- unix: rework (38k, 45 s). #1 journal (dup); #2 intent-first journal (accepted); #3 exit codes, streams, closed pipes (accepted); #4 launchd plist saved, socket one-way (accepted); #5 refuse on dir overrides (accepted); #6 dedupe checkouts (dup).

## Round 2 (body 3e552fdd08bb; backend re-run on 7a01df1171a8)

- backend: approve-with-changes (57k + 67k, 71 s + 14 s). #1 unmigrated refusal phase and check (applied). Carried into implementation: #2 launchd detection by plist under $HOME, launchctl stubbed in tests; #3 .relais-holdout discovery named and tested; #4 ledger copied with sqlite .backup, report on a second copy.
- lang:rust: approve-with-changes (45k, 60 s). #1 old-prefix bundles restore (applied). #2 dup of backend#1/unix#1. Carried: #3 plugin_test_script case per name.
- lang:typescript (first round for this seat): approve-with-changes (75k, 91 s). #1 shared policy resolver (applied); #2 guards both spellings (applied); #3 reclaim/clone preserve both (applied). Carried: #4 Actor::from_stored only; #5 each worker spawn site named and tested.
- platform: approve (43k, 48 s).
- architect: approve-with-changes (52k, 45 s). #1 dup of lang:typescript#2. #2 dup of unix#1. Carried: #3 holdout file in Phase 2.
- po: approve-with-changes (30k, 26 s). #1 raw-fabric runbook correction: a leftover for the fold (a ticket session does not edit another ticket).
- tui: approve-with-changes (28k, 25 s). Carried: #1 refuse on an unfinished journal.
- unix: approve-with-changes (39k, 44 s). #1 guard skips override dirs (applied). Carried: #2 refuse while a migration is unfinished; #3 journal revert intent.
