+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "greenbelay"]
+++
# A dead driver or a silent ticket session is noticed

## Question

On 2026-11-25 the driver and its ticket agent died at 12:47:53, and nothing noticed for 2 h 41 min, until the person typed "continue" (t15). Earlier an agent was silent for 6 hours and the driver never checked on it. What notices a driver or ticket session that is gone or gone silent: a heartbeat in the claim, a supervisor, the clear-relay? Who restarts it? Should killing processes by pattern or port across sessions get a greenbelay guard? The inferred kill came from an unrelated subagent's `pkill -f` and `lsof … | xargs kill`, and relais #590 covers relais workers only.

## Look at

- t15's Resolution, and t03's on how a driver learns a session ended.
- `crates/relais/src/programme/claim/store.rs` for the claim's liveness test and the `ended/<session>` tombstone.
- `~/.local/state/greenbelay/clear-relay/` and the greenbelay hooks that see Bash calls.

## Answer looks like

The signal chosen, who acts on it, and the time from death to notice, with a task ticket per change. One line on the kill guard: filed or ruled out, with why.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t17-a-dead-driver-is-noticed.md. Read code, history and `claude --help`; no session was run. Items marked inferred were not read or run.

**Today.** A work claim holds 8 h after its last refresh (`claim/rules.rs:17,117`), refreshed only by a repeated claim or a `SessionStart` resume or compact (`hook/respond.rs:473-495`), so it cannot tell a dead session from a thinking one for 8 h. The SessionEnd hook frees claims and writes `ended/<session>` (`store.rs:369-383`), but a kill or a closed terminal fires no SessionEnd (inferred). The clear-relay is a plugin inside the Claude process and dies with it. Nothing outside Claude watches a driver or a ticket session. greenbelay's only kill rule, `pkill-option-after-pattern`, covers one getopt trap. relais #590 covers relais workers only.

**Signal: whether the process is still running first, how long since the transcript was last written second, not a claim heartbeat.** A `claude -p --session-id <uuid>` session carries its uuid in argv, so `ps` finds it; the driver's pid is recorded at claim time (inferred). If the process is gone, with no tombstone and no `DONE`/`HELD` result, the session was killed. If the process is running but `~/.claude/projects/*/<uuid>.jsonl` has not been written for 30 min, it is silent (threshold inferred). A heartbeat in the claim is rejected: a hung session cannot refresh it, and the clear-relay and tombstone see clean exits only.

**Who acts.** A launchd job outside Claude runs every 60 s (inferred: launchd survives login):
- **Dead ticket session:** it frees the session's claims (`end_session_once`) at once instead of after 8 h.
- **Dead driver:** it resumes the driver with `claude -p --resume <uuid>`, at most once per 10 min. The resume refreshes the claims, and t11's adoption picks up the running sessions.
- **Silent session:** it writes a `silent` line and kills nothing.

At each refill the driver reads `relais programme watch --json`. It relaunches a dead session on its `prog/` branch and reports a silent one as `held: silent <n> min`.

| Event | Before | After |
|---|---|---|
| Ticket session dead | 8 h, or the person | about 1 to 2 min |
| Driver dead | 2 h 41 min, the person | about 1 to 2 min, plus resume start-up |
| Session silent | never noticed | flagged at 30 min |

Tickets: [t20](t20-programme-watch.md), [t21](t21-skill-reads-watch.md), [t22](t22-watcher-resumes-a-dead-driver.md), [t23](t23-kill-guard-spares-sessions.md). t20 to t22 need t05's launcher to record each session's uuid and pid (inferred).

**Kill guard: filed as t23, narrow.** On 11-25 the kill came either from `pkill -f` or from `lsof … | xargs kill`; which one did it was not determined. A plain ban on `pkill -f` is rejected: it is a normal dev-server idiom, and #590 shows the problem is which processes the pattern matches, not the command.
