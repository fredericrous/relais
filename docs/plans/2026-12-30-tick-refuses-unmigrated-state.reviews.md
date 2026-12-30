# Reviews: a tick on unmigrated state starts nothing

## Full reviews (reference)

- backend (sonnet): approve-with-changes, both rounds. #1 test controls, applied. #2 refused
  tick pages nobody, covered by the doctor line and launchd scratch. #3 (low) Verification
  lacks doctor and migrate rows, carried. 57k then 63k tokens, 80 s then 18 s.
- lang:rust (sonnet): approve-with-changes, then approve. #1 test setup, #2 existing-directory
  case, applied. Note: `doctor` is in the library, so run the test with `greenlift_core::paths`
  and pass the result into `tick_finding`; controls need a second, unclaimed ticket.
  53k then 68k tokens, 75 s then 37 s.
- tui (sonnet): approve-with-changes, then approve. #1 doctor line, #2 stderr text, applied.
  64k then 70k tokens, 62 s then 9 s.
- unix (sonnet): approve-with-changes, both rounds. #1 launchd.err scratch, applied. #2 (low)
  an empty `watch/` is scratch too, carried. 67k then 73k tokens, 52 s then 10 s.
- codex: approve-with-changes. #1 (medium) case with claims on both sides, carried.
  #2 (medium) `watch/` must be a real directory and `launchd.err` a regular file, no symlink
  followed; refusal tests, carried.
