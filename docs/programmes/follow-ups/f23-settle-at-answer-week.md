+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-03"
+++
# A week of worker stops settles within 60 s

## Question

[f21](f21-settle-at-final-turn-with-shells.md) made the plugin stop a
worker that answered but is still held open by its own background shell,
and report it `completed`. Before it, 9 of 9 workers that stopped with a
shell running settled 124–1,108 s late. Does the change hold live?

- Over a week from the plugin reinstall, does any relais worker's
  `SubagentStop` in `hook_journal` settle more than 60 s before its
  dispatch's `dispatch_ended`?
- Does any attempt end `TerminalResultMissing` after the plugin stopped
  its worker (the answer carries the `relais plugin: the worker ended its
  turn …` note)? It should be none.
- How many `TaskStop`s did the plugin send per dispatch? It should be at
  most 1.
- How many "still runs 30 s after its stop" and "no answer in 30 s" notes
  were written? A rising count points to stops that do not take.

## Look at

- `~/.local/state/relais/hook_journal.jsonl*`: `SubagentStop` payloads of
  relais workers (`background_tasks` with a `running` shell), joined to the
  ledger's `dispatch_ended` by agent id, as f18's
  [`wall_time_split.py`](f18-assets/wall_time_split.py) does.
- The attempts' `WorkerResult` evidence for the note.
- One live run, in the first session after the reinstall: a worker that
  ends with a background shell. Check that `pgrep` shows the shell and every
  process group it started (`pgrep -g`) gone, and that the attempt is
  verified. With a free host slot, run the same probe with
  `greengate slot run -- sleep 988`. The slot should come back in
  `greengate slots --json`, and the job's own pid should be gone
  (`kill -0` fails).

## Answer looks like

The counts above, with the week's dates. Close it if no stop settles more
than 60 s late and no plugin-stopped attempt ends `TerminalResultMissing`.
Otherwise, name the runs and the cause.

## Resolution

gist: the change does not hold: 12 of 144 worker stops over two weeks settled 61–1,206 s late, the plugin stopped no worker, and a live probe's shell ran its full 301 s; the likely cause is that the stop rule waits for a `running` listing while an agent held by its own shell is listed `waiting`.

2026-12-09. Counted by
[`settle_at_answer.py`](f23-assets/settle_at_answer.py) from the runs'
`events.jsonl`, `hook_journal.jsonl*` and the workers' transcripts. The
journal now starts on 2026-12-02 at 20:29 +0100, so the week from the
reinstall is counted from transcripts (the last `end_turn` inside the
dispatch stands for the stop), and a second week from the journal.

| | reinstall week | journal week |
|---|---|---|
| window (+0100) | 11-25 22:19 to 12-02 22:19 | 12-02 22:19 to 12-09 13:45 |
| worker dispatches ended | 86 | 68 |
| with a stop | 81 (transcript) | 63 (61 journal, 2 transcript) |
| timed out, no stop | 5 | 5 |
| settled within 1 s | 66 | 55 |
| settled more than 60 s late | 7 | 5 |
| results carrying the plugin's note | 0 | 0 |

- **Late stops, reinstall week** (lag, run): 195 s
  `run-661678ee301de-14da4`; 83 s `run-6617978c7d850-106ff`; 359 s and
  1,206 s `run-6617a8c84dac0-a753` (two dispatches); 277 s
  `run-6617cabd77556-5a8b`; 211 s `run-6617fc3c68b43-18624`; 178 s
  `run-6618388162d7b-ea97`.
- **Late stops, journal week**: 182 s `run-661cee5ad3e65-610e`; 129 s
  `run-661d3a7d742b1-dc19`; 399 s and 61.5 s `run-661e815b8df8c-1329d`
  (two dispatches); 103 s `run-661f0cdb5a4d8-12bb9`.
- In all 12 the worker's transcript shows a background shell of its own
  with no end seen at the answer (asked for, or moved to the background
  at the 120 s limit). Several answers are "waiting for the results":
  `run-661e815b8df8c-1329d` ended `exit 0` on "The test run hasn't
  finished, so I'm waiting for its completion notice", 399 s after it.
  The script's own-shell test is loose in the other direction: it also
  flags workers that settled on time, so it does not say how many held
  workers there were.
- **`TerminalResultMissing` after a plugin stop: 0**, but only because
  the plugin stopped nothing. The three attempts that ended with no
  terminal result have other causes: the wall time
  (`run-661de4960ec70-4d61`), an API error
  (`run-6620908df2e6c-ae04`) and a person's interrupt mid-turn
  (`run-6623281bc9169-13497`).
- **`TaskStop`s per dispatch: none seen.** No worker result of either
  week carries the `relais plugin: the worker ended its turn …` note,
  which every dispatch the plugin stops and ends gets. The call itself
  is not countable: the journal has no `TaskStop` row (a plugin's tool
  call passes no hook).
- **"Still runs 30 s after its stop" and "no answer in 30 s" notes: not
  countable.** They are `stderr` rows of the plugin's pane, kept in the
  session's memory only. With no stop sent, none is expected.

**Live probe**, 2026-12-09, plugin 0.106.0 (relais 0.107.0), Claude Code 2.1.340,
`run-66232e687b675-41f2` (an `inspect` run in this ticket's worktree; it
waited 30 min for a host slot). The worker started `sleep 301` in the
background and answered `DONE shell b35l3o99m` at 13:20:18 UTC; its
`SubagentStop` is journalled at 13:20:18.9. 47 s later the dispatch was
open and `pgrep` still showed pid 40491, in process group 40486. The
sleep ended on its own at 13:25:19, 301 s after it started: nothing
stopped it. The dispatch was still open at 13:34, 14 min after the
answer and 9 min after its shell had ended, with no line added to the
worker's transcript and no `stderr` note on the run. The run was then
cancelled, so it has no verified attempt. The `greengate slot run`
variant was not run: no host slot was free.

**Cause (likely, not observed directly).** `observe`
(`claude-plugin/hooks/dispatches.ts`) sends the stop only when the
answered agent is listed `running`. The engine's types
(`AgentStatus` in the plugin's `claude-code` types, dated 2026-11-20)
say `running` is "a turn", and that an agent held "on background work
it owns" is `waiting`; `idle` is "between turns, until a message wakes
it". `waiting` and `idle` are neither `running` nor an ended status, so
such a dispatch gets no stop and no end until the list changes. f21's
plan and its tests assume the held agent is listed `running`. Nothing
records the listed status, so this is read from the types and from the
probe's behaviour, not from a listing.

**Verdict: not held.** The measure does not pass, and the before/after
is unchanged in kind: held workers still settle when their shell ends,
or later. The fix is a new ticket, the driver's to file: stop an
answered agent that is listed `waiting` or `idle` past the grace as well
as `running`, with a probe that records what `$.agent.list()` shows for
a held worker, and the status in the journal so the next measure can
count it. The probe's open dispatch after its shell ended (a headless
`claude -p` session) is a second thing for that ticket to explain.
