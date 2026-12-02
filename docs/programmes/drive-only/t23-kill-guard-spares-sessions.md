+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t17-a-dead-driver-is-noticed"]
repos = ["greenbelay"]
+++
# A pattern or port kill spares other Claude sessions

## Question

On 2026-11-25 a subagent's `pkill -f` or `lsof -ti :<port> | xargs kill` is inferred to have killed five sessions (t15, t17). Should a greenbelay rule, `kill-matches-a-session`, find the pids a `pkill -f`, `killall` or `lsof … | xargs kill` would hit, and ask for confirmation when one of them is a `claude` or `relais` process the caller did not start? Start from the greenbelay journal: how often does such a kill occur at all?

## Look at

- t15 and t17's Resolutions; greenbelay's `pkill-option-after-pattern` rule (6.16.0) and its confirm step; relais #590.

## Answer looks like

The journal count, and the rule built at `warn` or `confirm` with tests, or ruled out with the count as the reason.

## Resolution

decided-by: agent (ADR-0092); reopen: set status = "open" in docs/programmes/drive-only/t23-kill-guard-spares-sessions.md

gist: ruled out, no `kill-matches-a-session` rule: of 238,010 Bash calls in the transcripts since 2026-10-16 about 75 killed by pattern or port, every one aimed at a named dev server, test run or port-forward, and the one kill that reached a session was already denied by `pkill-option-after-pattern` (6.16.0) or fixed in relais (#590).

**Count.** I scanned every Bash call in `~/.claude/projects` (238,010 calls, 2026-10-16 to 2026-12-02, main sessions and subagents). Calls whose command position holds `pkill`, `killall`, `| xargs kill` or `kill $(lsof …)` number about 75; the rest of the 490 raw matches are heredocs, commit messages and notes that quote the words. That is about 0.3 per 1,000 calls. The greenbelay journal itself holds three days, so the transcripts are the only record. By form:
- `pkill -f "<named process>"`: about 70. The patterns name one dev server with its port (`react-router dev --port 5799`, `storybook dev -p 6151`, `http.server 8767`), a test run (`vitest run …`, `cargo test …`), a slot wait or a `port-forward`. None names `claude`, and none matches one of its argv.
- `lsof -ti :<port> | xargs kill` or `kill $(lsof -ti :<port>)`: 6, all on dev-server ports (5198, 5199, 24101, 3017, 8095 to 8097). A `claude` process listens on no port.
- `killall`: none.
- A pattern that matched a `relais` process: three, `pkill -f relais-wt-f21` (2026-11-25) and two on `relais-wt-flaky-slot-poll`, a worktree name that sits in a relais worker's argv. The first killed its own driver; it is the case relais #590 and f26 fixed, by giving a worker's argv no worktree name.

**The five sessions.** The 11-25 subagent's call, which t15 and t17 left open between two forms, is in the transcript: `pkill -f "react-router-serve.*" -n 2>/dev/null; lsof -ti :24101 | xargs kill; …`. The `-n` after the pattern is the `pkill-option-after-pattern` shape: BSD `pkill` read it as a second pattern and, with `-f`, matched every process whose command line holds `-n`, the `login … --noprofile` of each terminal tab. That is the Ghostty-tab and fifteen-session incident of the same day, already denied since greenbelay 6.16.0. The `lsof … | xargs kill` half of the line names port 24101, which no session holds. So the death at 12:47:55 needs no second cause, and t17's "which one did it was not determined" is answered: the pattern with the stray option.

**Why no rule.** A `confirm` that ran `pgrep -f <pattern>` and asked when a `claude` or `relais` process matched would fire on none of the 75 calls except the already-fixed f21 case, so it would cost a `pgrep` and a prompt on about 0.3 calls per 1,000 for no recorded catch. A `pkill`, `killall` or `xargs kill` ban was already rejected in t17: it is the normal idiom for stopping a dev server. The remaining risk is a pattern broad enough to match a session, as `-n` made one; if that recurs without the option trap, reopen with the new count.

**Follow-ups.** None filed. Reopen when a session dies to a kill whose pattern matched a `claude` argv and the `pkill-option-after-pattern` rule did not fire.
