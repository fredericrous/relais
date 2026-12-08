# The tick watches root sessions: full reviews

All seats ran on sonnet. Round 1 on body 212f2afea18e, round 2 (resumed) on 48566089cf00.

## backend
Round 1, approve-with-changes (21k, 26 s): relay starts uncapped (accepted: caps shared with wait runs, 1 h window); key before spawn (accepted: pending under lock, t27 attempts); give-up once (accepted via `gave_up_at`); wait-run stop vs ladder (accepted); separate cap (accepted); merge phases 1-2 (accepted); unknown count in roots.json (rejected: rows carry unknown).
Round 2, approve-with-changes (30k, 19 s): Verification lacks round-2 cases (carried); skip keys must not count toward caps or the ceiling (carried: skips go to marker files, not the store).

## lang:rust
Round 1, approve-with-changes (25k, 35 s): resumed id may fork (accepted: live check); ladder signature (accepted); `append_event` to the lib (accepted); pure judgement over probes (accepted); pgrep self-match (decision log); 59/60 s boundary (accepted).
Round 2, approve (32k, 12 s): fall back to stamp exclusion if the id forks (carried); skip keys outside the caps (carried).

## tui
Round 1, approve-with-changes (17k, 22 s): skip said once (accepted); `cd <cwd> &&` in the give-up line (accepted); stop lists as `would` lines (accepted); quiet ladder (accepted as: waiting prints nothing); golden tests (accepted); atomic roots.json (accepted); interactive summary (rejected: t19).
Round 2, approve-with-changes (23k, 9 s): `would` lines once per stop (carried).

## unix
Round 1, approve-with-changes (18k, 25 s): detached spawns (accepted: existing launcher); atomic roots.json (accepted); pgrep exit codes (accepted); exit codes (accepted); XDG empty/relative (accepted); O_APPEND single write (accepted); control chars (accepted: log_line escapes).
Round 2, approve-with-changes (24k, 15 s): `would` lines once per key (carried); give-up is at-most-once, say so (carried).
