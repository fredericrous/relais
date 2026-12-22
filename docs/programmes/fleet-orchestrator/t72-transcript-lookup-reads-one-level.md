+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Finding a session's transcript does not walk every directory

## Question

`paths::find_transcript` finds `<session>.jsonl` by walking the whole of
`~/.claude/projects`, `subagents/` directories included, on every call. The
transcripts it looks for sit one level down, at `<slug>/<session>.jsonl`.
On 2026-12-22 a tick round took 30 to
85 minutes, and 11 minutes into one it had printed no pass line and a sample
showed it opening directories under `<slug>/<session>/subagents`.

How does a lookup stop costing a full walk, and which callers make many
lookups in one tick (the spend reading in `cli/report.rs` and
`programme/host.rs` are the candidates)?

## Look at

- `crates/greenlift-core/src/paths.rs`: `find_transcript`.
- Its callers: `crates/greenlift-programme/src/programme/host.rs` (which also
  holds the one-pass index `Transcripts`), `crates/relais/src/cli/report.rs`,
  `cli/programme/follow.rs`, `cli/programme/launch/transcript.rs`.
- Measured 2026-12-22 on this Mac, load about 90, with a Python copy of the
  walk and a session id that does not exist (the worst case): 4.64 s over
  16,147 directories, against 4.9 ms when only `<slug>/` is looked in. Of the
  main transcripts, 4,622 are one level down and 3 are deeper.
- Before-count: the last eight tick rounds of 2026-12-22 ended 32 to 84
  minutes apart (14:27, 15:19, 15:52, 17:16, 17:58, 18:51, 19:37, 20:32).
- [t60](t60-pass-loads-the-map-once.md) is the other open cost of a round.

## Answer looks like

A merged and released change with a test that a lookup does not open
`<session>/subagents`, a decision on the few deeper files, and a Resolution
with the time from the tick's start to its first pass line, and one round's
length, before and after on this Mac with the load stated.
