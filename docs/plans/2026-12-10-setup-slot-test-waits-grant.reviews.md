# Reviews: The setup-slot test waits for the grant

## Full reviews (reference)
- backend (sonnet): r1 approve-with-changes (23k, 28 s): budget arithmetic,
  harness reproducibility, gate wording, follow-up id (all accepted). r2
  approve (28k, 14 s); carried: the setup_keeps_one_slot check should name
  its output, not "green".
- lang:rust (sonnet): r1 approve (28k, 32 s): harness (merged); max
  `slept` (rejected: it instruments the binary under test). r2 approve
  (32k, 9 s); carried: the Picture's "within a few polls" is unmeasured.
- tui (sonnet): r1 approve-with-changes (17k, 13 s): assert message
  (accepted), harness (merged). r2 approve (20k, 10 s).
- unix (sonnet): r1 approve-with-changes (20k, 27 s): harness, binary step,
  red counted from FAILED lines (merged). r2 approve (22k, 6 s).
- ⚠ codex: exit 1, usage limit until 16:04; not relaunched.
