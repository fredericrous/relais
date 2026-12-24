# Idle quiet watch costs less: full reviews

All seats ran on sonnet. Round 1 bound body d7033abe7abd; round 2 bound
4aa2f8c8de8f.

## Round 1

- backend: approve-with-changes (45k tokens, 68 s). 1 high: the idle pace
  stretches the 4-poll dead-run grace to about 4 s (accepted, via
  lang:rust#1). 2 high: no real-host check of `surfaces()` (accepted: two
  live rows). 3 medium: `support.ts` (duplicate of lang:typescript#1).
  4 medium: stamp before read (duplicate of lang:rust#2). 5 medium: a pass
  mark for CPU (duplicate of lang:rust#4).
- lang:rust: approve-with-changes (36k, 115 s). 1 high: dead-run grace
  (accepted). 2 medium: stamp before read, cache only successful parses
  (accepted). 3 medium: a pure `Pacer` so the reset is tested (accepted).
  4 low: "far below before" cannot fail (accepted: at most one third).
- lang:typescript: approve-with-changes (43k, 45 s). 1 high: `support.ts`
  has no `session.surfaces` answer (accepted). 2 medium: assert on
  `calls.quiet` and test attach after a terminal (accepted). 3 medium: live
  check (duplicate of backend#2). 4 low: the attach hook returns `next(e)`
  (accepted). 5 low: a pass mark (duplicate).
- tui: approve-with-changes (41k, 29 s). 1 high: dead-run grace
  (duplicate). 2 high: live rows (duplicate). 3 medium: a throwing
  `surfaces()` must not stop `session.start` (accepted, applied by hand).
  4 low: a pass mark (duplicate).
- unix: approve-with-changes (42k, 34 s). 1 high: dead-run grace (accepted,
  Goal wording). 2 medium: stamp timing (duplicate of lang:rust#2). 3 low:
  the 10-line cap covers up to 1 s of log after a pause (accepted, stated as
  an accepted difference). 4 low: a pass mark (duplicate).

## Round 2

- backend: approve-with-changes (52k, 11 s). Round-1 findings resolved.
  6 low: the Picture does not show the grace exception; 7 low: the CPU rows
  should name an isolated `QUIET_ACTIVE_DIR`. Both carried into
  implementation.
- lang:rust: approve (40k, 9 s). All resolved.
- lang:typescript: approve (46k, 8 s). All resolved.
- tui: approve-with-changes (42k, 9 s). Round-1 findings resolved. 5 low:
  the headless check must filter `pgrep` by parent pid, with the
  interactive session as the positive control. Carried into implementation.
- unix: approve (43k, 7 s). All resolved.

Codex: not launched (a programme ticket session; not run on this host).
