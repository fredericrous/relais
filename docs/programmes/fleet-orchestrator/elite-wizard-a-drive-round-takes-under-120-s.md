+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive round takes under 120 s

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). After t60 a `drive --all --dry-run --no-fetch` round over 34 maps
takes 427 s at load 9.8 (622 s on v0.124.0), against t60's 120 s target. Git
ran during 125 s of it (`rev-parse` 46 s over 935 calls, `status` 36 s,
`log` 19 s); the other ~300 s are outside git and were not timed call by call
(an earlier profile put `gh api` at 66 s and `lsof` at 11 s, beside each
map's `capacity` probe). What takes the 300 s, and which cuts bring a round
under 120 s?

## Look at

- Time each child per call: `capacity`, `gh api` (the main-CI guard, whose
  cache a dry run does not write), `lsof`, `pgrep`.
- Ask `git status` once per checkout per round, and read each repository's
  refs in one call (`for-each-ref`) instead of one `rev-parse` per ref.
- `crates/relais/src/cli/programme/drive/in_process.rs` and the memo in
  `crates/greenlift-programme/src/programme/load/git.rs` (t60).
- [starry-garden](starry-garden-drive-round-reads-have-a-deadline.md): the
  round's ordering reads.

## Answer looks like

A merged change with a test, and a Resolution with the round time before and
after (release binary, load stated), the profile outside git, and the time to
the first pass line.
