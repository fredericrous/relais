# Full reviews: Cut the greenlift-admission crate

## Full reviews (reference)

All seats ran on sonnet-5-5. Round 1 reviewed body 6d8a1cc07477; round 2
reviewed db154754d162 (a delta resumed with the new block).

### Round 1
- **backend**: approve-with-changes (19k, 18 s).
  1. [medium] Seat `unix`: the move carries the `cfg(unix)` arms. Accepted.
  2. [medium] Check that `testing` stays out of production. Accepted, through the architect's patch.
  3. [low] Strip the crate prefix in the test-name diff. Accepted.
  4. [low] Name the Windows CI leg. Accepted, as ci.yaml.
  5. [low] Add a rollback line. Accepted.
- **architect**: approve (17k, 13 s).
  1. [low] A release-graph check for `testing`. Accepted.
- **po**: approve-with-changes (16k, 12 s).
  1. [medium] A rebuild expectation, and a driver finding when it is missed. Accepted.
  2. [medium] Release build without `testing`. A duplicate of the architect's finding.
  3. [low] A `relais --help` smoke check. Accepted, rewritten by hand because its patch overlapped another.
  4. [low] List the files over 700 lines in the Resolution. Accepted.
- **lang:rust**: approve-with-changes (20k, 22 s).
  1. [medium] The `fetch_count` module and its fns become `pub`. Accepted.
  2. [medium] The record sites call `fetch_count::` directly. Covered by finding 1's patch.
  3. [low] Production must not carry the counter. A duplicate of the architect's finding.
  4. [low] `default = []`. Accepted.
- **lang:python**: approve-with-changes (24k, 30 s).
  1. [medium] Gate negatives on a temp copy, with no committed test. Accepted, merged with unix 2.
  2. [low] Basis of the module count. Accepted.
  3. [low] A docstring line: the graph is intra-crate. Accepted.
- **tui**: approve (15k, 12 s).
  1. [low] A `module_path!`/`file!` grep. Accepted.
  2. [low] Record the gate message. Rejected: the gate's messages are its existing contract, which this cut does not change.
  3. [low] A duplicate of tui 2.
- **unix**: approve-with-changes (15k, 11 s).
  1. [medium] The counter stays keyed, with a 3x holdouts run. Accepted.
  2. [low] A MEMBERS drop exits 1, with the message on stderr. Accepted, merged.
  3. [low] Stream capture. Merged with unix 2.

### Round 2
- **architect**: approve (20k, 5 s). Finding 1 resolved.
- **lang:rust**: approve (23k, 5 s). All four findings resolved.
- **backend**: approve-with-changes (27k, 10 s). Findings 1 to 5 resolved.
  - New A [medium]: `-e features --edges normal` repeats a flag. **Carried into implementation**: the check runs as `cargo tree -p relais -e normal,features -i greenlift-admission`, with `-e all,features` as the positive control.
  - New B [low]: the 3x run is the check. Carried.
- **po**: approve-with-changes (19k, 7 s). Findings 1 to 4 resolved. New [low]: tie the rollback trigger to t18's quiet number. Carried.
- **lang:python**: approve-with-changes (28k, 9 s). Findings 1 to 3 resolved. New [low]: the same `cargo tree` flag defect as backend A. Carried, with the same fix.
- **tui**: approve (18k, 5 s). New [low]: also diff an admission refusal and a workspace error between the trees. Carried.
- **unix**: approve (19k, 9 s). Findings resolved. Two lows with no edit. Carried.
