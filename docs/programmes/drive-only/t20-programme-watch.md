+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t17-a-dead-driver-is-noticed", "t05-launcher-in-relais"]
repos = ["relais"]
+++
# relais programme watch says which sessions are alive

## Question

Can one command list every claim session and driver of a programme as `alive`, `dead`, `silent` or `ended` (t17): process liveness by the session uuid in argv or the recorded pid, then transcript mtime against 30 min? `--end-dead` frees a dead session's claims through `end_session_once`.

## Look at

- t17's Resolution; t05's launcher and its drive state file.
- `crates/relais/src/programme/claim/store.rs` (`end_session_once`, tombstones).

## Answer looks like

`relais programme watch --json` rows `{session, role, state, silent_min}`, with tests for a killed pid, a transcript older than 30 min and a clean tombstone.

## Resolution

decided-by: agent (ADR-0092). Plan `docs/plans/2026-12-02-programme-watch-says-who-is-alive.md`.

gist: `relais programme watch <slug> --json` lists each claim session and the driver that handed it as `alive`, `silent`, `dead`, `ended` or `unknown` from Claude Code's session registry, `pgrep` and transcript age; `--end-dead` frees only `dead` rows.

- **Rows.** `{session, role, state, silent_min, tickets, pid}`, every key present. Every holder of a live `work` claim (`ticket` when its claim came `from` another session, else `driver`), then the newest `from` session that holds nothing (`driver`). Text: five tab-separated fields, `-` for empty, no header.
- **Evidence.** The process comes from Claude Code's registry, `$CLAUDE_CONFIG_DIR/sessions/<pid>.json`, read under ADR-0088 (only `*.json`, `peerProtocol` 1, never a `*.key`, an unreadable or partial registry is no evidence), and from `pgrep -f -- <uuid>` (killed after 2 s, only for a canonical uuid). The transcript age is the newest mtime of `projects/*/<uuid>.jsonl` and its `subagents/*.jsonl`. The interactive driver has no uuid in argv, so the registry is what finds it; nothing in relais had recorded its pid (t17's inference was wrong).
- **Judgement**, first match: a tombstone is `ended`; a live process, or a claim refreshed under 2 min ago (the launcher's hand-over), is `alive`, or `silent` past 30 min of transcript; with `pgrep` answering no, a registry file whose pid is gone is `dead` (`kill -9` leaves it); a holder the non-empty registry names nowhere is `dead` only with a uuid id and a transcript absent or over 30 min old, else `unknown`; a `from`-only driver named nowhere is `ended`; anything else is `unknown`.
- **`--end-dead`** re-reads each `dead` row just before freeing it (`skipped <s>: now <state>`), frees it with `node::end_session` as SessionEnd does (`freed <s>: <n> claims`, `failed …; retry: …`, `lock busy: …`), exit 1 on a failure.
- **Measured, Claude Code 2.1.334.** A `claude -p --session-id` session writes its registry file at start; a clean exit and SIGTERM delete it, `kill -9` leaves it with a gone pid, and after SIGHUP the file went while the process lingered. `/clear` mints a new session id in the same process. Piloted: on drive-only, one `driver` row (the real driver, `alive`, `silent_min` 0, its three tickets), 1.8 s under a load of 22; on a throwaway programme, a real haiku `claude -p` session claimed a ticket, was killed with `kill -9`, read `alive` while an orphaned child still carried its uuid, then `dead`, and `--end-dead` freed its claim.

Fog made precise: liveness needs no new record, the host's registry carries the pid, and a fresh transcript without a process is `unknown`, never `dead`. Follow-ups: [f65](../follow-ups/f65-one-session-liveness-probe.md) (one probe shared with greenbelay and t11's `pgrep`), [f66](../follow-ups/f66-end-dead-retaken-claims.md) (count claims `--end-dead` freed that their session took back; t22 runs it unattended only while 0). When t11 merges, `watch` can also read its launch records' pids.
