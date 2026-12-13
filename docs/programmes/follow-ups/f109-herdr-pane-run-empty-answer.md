+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A viewer pane that opened is logged as a herdr failure and stamps the skip

## Question

Seen live on 2026-12-13 at 03:25 on relais 0.109.0 (the code is unchanged on main at v0.111.0). The tick launched homelab `an-t195-reflected-secrets-audit-guard` (session `86376f95`). herdr opened its viewer pane `w6:p5` in the tab `homelab/agents-many-nodes`, and the pane ran `relais programme follow` and showed the session live. relais still logged a failure: `herdr pane run w6:p5 /usr/local/bin/relais programme follow 86376f95-… answered no JSON (exit status: 0)`. It wrote `watch/herdr-cause`, `watch/herdr-skip` and a `watch/herdr-pending` entry for the pane that was already open.

`herdr pane run` exits 0 and prints nothing. The herdr API client in `crates/relais/src/programme/herdr.rs` (around line 157) parses stdout as JSON before it looks at the exit status, so an empty answer is an error. Every pane that opens normally stamps the skip, the launches that follow within about a minute skip herdr, and the pending queue tries again to open a pane that already exists.

Should an empty stdout with a successful exit status read as `Ok(Value::Null)`, the same as JSON with no `result` already does? Should the other herdr subcommands relais calls be checked the same way?

## Look at

- `herdr.rs`: the `call` implementation (`serde_json::from_slice`, then the `result` match), `open` and the `pane run` call site.
- `watch/herdr-cause`, `herdr-skip`, `herdr-pending` under `~/.local/state/relais/` and the skip-stamp code from t38 / f89.
- What `herdr pane run`, `pane rename`, `pane close` and `tab create` print on success with the installed herdr (`herdr pane run --help`).

## Answer looks like

A test in which a fake herdr exits 0 with empty stdout on `pane run`: `open` returns the pane id, no skip stamp and no pending entry are written, and nothing reaches the watch log. A non-zero exit with empty stdout is still an error. Then a live tick launch on the new release opens its pane with no `answered no JSON` line in `watch/actions.log`.

## Resolution

gist: an empty herdr answer with a successful exit reads as Ok(Null) in Cli::call; a failing exit stays an error.

Yes to both: the check sits before the JSON parse, so every herdr subcommand is covered alike. Non-empty non-JSON stays an error. Tests: exit 0 empty, exit 1 empty, non-JSON. Live tick check on the next release is left to the driver.
