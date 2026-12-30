# Reviews: the stranded pass says the launch records it skipped

- Round 1 (sonnet): backend approve-with-changes (50k, 50 s): 1 medium, how the
  unit test reads the lines; 2 low, the feature file. lang:rust
  approve-with-changes (47k, 55 s): 1 medium, `fenced_here` returns its lines
  and `holds` prints them. tui approve-with-changes (44k, 30 s): 1 medium, a
  `next:` per line (rejected: the line names the file and its cause, as the
  sibling launch-record warnings do); 2 low, the entry is a whole line. unix
  approve (32k, 32 s): 1 low, say the effect.
- Round 2 (sonnet): backend, lang:rust and unix approve (40k, 43k, 29k);
  tui approve-with-changes (20k): 1 low, the effect on the directory and marker
  lines too (carried into implementation).
- codex (high): approve-with-changes: 1 medium, two broken records in the
  binary test, so that a pass printing only its first line fails (carried into
  implementation).
