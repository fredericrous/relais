# Homelab tick operator identity: full reviews

All seats ran on sonnet-5-6; Codex ran last on the body the panel accepted.

## Round 1

- backend (52k, 74 s): approve-with-changes. 1 blocking `adds=contract` (accepted); 2 high live check writes shared state (accepted, merged); 3 high token lifetime at 80% rotation (accepted: 86400 s); 4 medium `swap_fleet_control` untested (accepted); 5 medium revocation needs SQL (accepted); 6 medium make `relais` ambient (rejected: task tokens already cross 8080 in plain HTTP, an-t46; zigzag-horse decides the tick's network); 7 low 401 audit caller is `?` (accepted).
- lang:rust (46k, 44 s): approve-with-changes. 1 high cert guard test must seed the row; 2 medium `SERVICE_ACCOUNT` precedence test; 3 medium revocation; 5 low swap test; 6 low doc comments (all accepted); 4 medium 10-minute bound (rejected: backend#3's expiry instead).
- platform (37k, 60 s): approve-with-changes. 1 high sentinel values and cleanup; 2 medium token on stdin and trap; 3 medium Rollback section; 4 low namespace comment (all accepted).
- tui (35k, 27 s): approve-with-changes. 1 high script output contract; 2 high refusal reason in the log; 3 medium audit claim (all accepted).
- unix (30k, 42 s): approve-with-changes. 1 high status from `wget -S`, exit codes; 2 high trap and stdin token; 3 medium inert values (accepted); 4 medium token lifetime (rejected: backend#3).

## Round 2

- backend (67k, 23 s): approve-with-changes. Round 1 resolved but 6 (carried as a leftover). New: 8 medium give the swap a concrete `expected` and require a conflict body; 9 low record the plain-HTTP leftover. Both carried into implementation. Re-run after Codex (70k, 13 s): approve-with-changes, the Codex edit resolved, no new blocker.
- lang:rust (57k, 13 s): approve. New 1 low: scope the stderr line to credential refusals and read it in the live check (carried).
- platform (46k, 13 s): approve-with-changes. New 5 low: inside the pod the token is a `wget --header` argument (carried).
- tui (41k, 11 s): approve.
- unix (36k, 9 s): approve-with-changes. New 1 low: a failed cleanup must not exit 0 (carried).
- architect (39k, 41 s, first seated by `adds=contract`): approve-with-changes. 1 medium the tick is a full operator and its `claude -p` children could read the token (carried: the Resolution hands it to zigzag-horse); 2 low the one-process-per-pass claim is a requirement, not a fact (carried); 3 low `operator-seed.yaml` header comment (carried).
- po (36k, 30 s, first seated by `adds=contract`): approve-with-changes. 1 medium the hand-off to zigzag-horse and the stand-in pod (carried); 2 medium check the Mac's 8081 door after the rollout (carried); 3 low a rollback trigger (carried).

## Codex

- codex (high effort): approve-with-changes. 1 high cleanup must own only its own resources: a per-run sentinel and a dedicated task pod with a plain insert (applied). 2 medium a 200 can carry a refusal: check the response bodies (carried).
