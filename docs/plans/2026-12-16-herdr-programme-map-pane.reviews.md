# Reviews: each programme tab in herdr shows its ticket map

- **backend** (sonnet-5-5): R1 approve-with-changes (24k, 46 s): adds=screen [blocking], Phase 2 files, best-effort map step + race, standings measure, --ascii, rollback, cargo filter — all accepted. R2 (32k, 24 s): carried — failed load must not count as "no live session"; live check of self-close; PTY sentence placement. Final re-runs (34k, 6 s; 36k, 9 s): carried — `?` needs a handler; older tab puts map below followers (medium).
- **lang:rust** (sonnet-5-5): R1 approve-with-changes (25k, 26 s): `split_pane` ignores map, signal/read loop, PTY tests, cfg(unix) + Windows check, SAFETY — accepted. R2 (32k, 20 s): carried — failure-injection tests for map rename/run/split; SIGHUP PTY test asserts exit only; self-close clock starts after first load.
- **tui** (sonnet-5-5): R1 approve-with-changes (19k, 17 s): NO_COLOR, --ascii, small panes, errors, footer, hidden counts, EPIPE — accepted. R2 (25k, 9 s): carried — TERM=dumb/unset takes the --once path.
- **unix** (sonnet-5-5): R1 approve-with-changes (19k, 22 s): exit codes, both-TTY rule, write_all/EPIPE, signals, size precedence, non-UTF-8 — accepted. R2 (26k, 12 s): carried — --width accepted when implicitly non-interactive; EOF/EIO exit codes and a `| head -1` test.
- **game-ux** (sonnet-5-5): approve-with-changes (20k, 225 s): hidden worked count, header key hint, 30 s re-follow — accepted; carried — reverse-video on change, idle header before self-close.
- **ux-research** (sonnet-5-5): approve-with-changes (23k, 241 s): off-screen worked cue, no auto-follow within 10 s of a key, `? keys` — accepted; carried — legend/glance test, 3-worked-not-fitting check, status order for edge-less programmes. Sources: Frisch & Dachselt InfoVis 2013; WCAG 2.2.2.
- **codex**: approve-with-changes: poll not VMIN=0/VTIME (idle read = EOF), explicit first-follower split, cycle detection — accepted; carried — anchor clipped at 40 cols by the predecessor column.

