# Reviews: fence line by cause

Round 1 (sonnet): backend approve-with-changes (47k, 116 s), lang:rust
approve-with-changes (37k, 101 s), tui approve-with-changes (32k, 26 s), unix
approve (34k, 28 s).

- backend#1, lang:rust#1 [low] one fresh `Scene` per cause, `cfg(unix)`, the
  two `next:` forms: accepted.
- lang:rust#2 [low] compare every cause in one assertion, so the old arm shows
  both lines wrong: accepted.
- tui#1 [medium] the "not this user's process" line needs a `next:` that
  checks the pid: accepted.
- unix#1 [low] the two rows say no signal is sent again and name their
  `next:` line: accepted.

Round 2 (sonnet): backend approve-with-changes (25k, 19 s), lang:rust approve
(22k, 19 s), tui approve (13k, 8 s), unix approve (12k, 5 s). Every round-1
finding resolved.

- backend#1, tui#2 [low] Rollback says two printed lines change; the `next:`
  line after `NotOurs` changes too: carried into implementation.

Codex (gpt-6-astra, final review): approve-with-changes.

- codex#1 [medium] a denied signal does not prove another owner (on Windows
  the access right can be missing on one's own process): say "permission
  denied for pid <pid>": carried into implementation.
- codex#2 [low] count the `stop` calls over two passes, 1 and 1 for a final
  cause, 1 and 2 for one that may pass: carried into implementation.
