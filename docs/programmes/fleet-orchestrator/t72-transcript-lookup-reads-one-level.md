+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution
gist: a transcript lookup reads `<slug>/<id>.jsonl` and no longer walks `subagents/`; an absent id went from 32 s to 0.06 s (v0.118.0).

`find_transcript` lists `~/.claude/projects` once and asks each slug;
`Transcripts::index` lists each slug and nothing below (PR #1300, released as
v0.118.0 by #1304). Every caller of the two, the spend reading included, gets
this; no new index was added.

Deeper files (decided-by: agent, ADR-0080): not looked for. No uuid-named
`.jsonl` sat deeper than `<slug>/<id>.jsonl` on 2026-12-23 (4,692 main transcripts); the 3 deeper
files counted here were workflow `journal.jsonl` files under `subagents/`.

Measured on this Mac, 2026-12-23, before (0.117.x) and after (0.118.0):

| | before | after |
|---|---|---|
| `usage import --session <absent id>` | 31.96 s, 12.78 s (load 83-149) | 0.07, 0.06, 0.05 s (load 70) |
| tick start to the spend written | 23.8 min (load about 100) | 26 s (load 31), 112 s (load 535) |
| tick start to the first pass line | over 30 min, none printed when last checked (load about 100) | not captured, see below |
| one round | 70 min (load about 100); 55 and 76 min (load not recorded) | 28 min (load 31-500), 70 min (load 535-940) |

The pane's lines carry no time and the first pass line was missed. The nearest
record is the first drive event in `events.jsonl`: 89 s and 163 s after the
start of the two rounds above. The orchestrator was stopped by the person at
14:59, so no further round could be timed.

The number of sessions `measure` imported in each round was not recorded, so
how much of
the change in tick-to-spend time is due to the lookup is not known.

A round is still long. From the 0.06 s measured for an absent id we infer that
the lookup is no longer the cost; what the rest of a round is spent on was not
profiled; [t60](t60-pass-loads-the-map-once.md) is one known cost.

