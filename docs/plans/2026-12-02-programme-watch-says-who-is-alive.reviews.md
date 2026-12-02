# Full reviews: Programme watch says who is alive

All seats ran on sonnet. Round 1 on body 96dc1f54eac0, round 2 (resumed, delta) on cf9be0217e85.

## Round 1

- architect: approve-with-changes, 24k tok, 21 s. 1 high (named-nowhere `dead` after SIGHUP frees a live interactive driver) accepted; 2 medium (ADR-0093/0039 deviation filed as a dated ticket) accepted; 3 medium (`ended_at` and pgrep in watch.rs) rejected: `ended_at` needs the store's private dir, an identical pure addition rebases onto t11; 4 low (`state` may gain values) accepted.
- backend: approve-with-changes, 26k tok, 23 s. 1 high (transcript guard) accepted; 2 high (re-judge before free) accepted as a re-read just before each free, not under the lock; 3 medium (tests) accepted; 4 low (cost) accepted, then cut for the growth bound; 5 low (audit trail) accepted.
- lang:rust: approve-with-changes, 32k tok, 47 s. 1 high (empty or foreign registry) accepted; 2 high (canonical uuid only) accepted; 3 medium (pure judgement, Command::env) accepted; 4 medium (tests) accepted; 5 low (re-read) accepted.
- po: approve-with-changes, 22k tok, 14 s. 1 high (hold criterion for t22) accepted; 2 high (split `--end-dead`) rejected: the ticket's answer names it, the guards close the false-dead path, and t22 decides when to run it unattended; 3 high (SIGHUP) accepted; 4, 5 medium accepted.
- tui: approve-with-changes, 22k tok, 15 s. 1, 2 high (text format, stderr lines) accepted; 3, 4, 5 medium accepted; 6 low accepted.
- unix: approve-with-changes, 23k tok, 24 s. 1, 2 high (re-read before free, exit codes) accepted; 3, 4 medium accepted in effect (`print_stdout` already ends quietly on EPIPE; each free is one call), sentences cut for the growth bound; 5 medium (`--dir` precedence) rejected: `--dir` is the map's repository; 6, 7 low accepted.

## Round 2

- architect: approve, 33k tok, 16 s.
- backend: approve-with-changes, 37k tok, 15 s. 2 low carried into implementation: the `/clear` Decision-log line states the guarded rule; Phase 2 names the two follow-up ticket files.
- lang:rust: approve-with-changes, 40k tok, 15 s. Carried: tests for `--end-dead` leaving `unknown`/`silent`/`alive`, a failed free exiting 1, a hung fake `pgrep` reading as no evidence.
- po: approve-with-changes, 31k tok, 9 s. 1 medium carried into implementation: the named-nowhere `dead` holds only for a canonical uuid id; any other id is `unknown`.
- tui: approve, 30k tok, 10 s. Low carried: a hung `pgrep` test.
- unix: approve, 29k tok, 11 s.
