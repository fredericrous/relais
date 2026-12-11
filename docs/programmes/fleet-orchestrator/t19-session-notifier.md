+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = ["t08-alert-channel", "t02-what-it-may-do-to-a-root-session", "t23-orchestrator-stop-start", "t27-tick-drives-programmes"]
repos = ["relais", "homelab"]
+++
# relais posts a daily digest and pages only what nothing else can do

## Question

Build t08's channel, one channel only: a webhook of its own for a Discord
`sessions` channel (its URL in a file read by path, never a flag or a log
line). The tick posts at once, once per session and state episode, only
what neither a rule nor a model run can settle: a ticket still `HELD`
after its model run, a session given up after its retries, the kill switch
tripped (by hand or by the spend ceiling). Once a day it posts a digest
written by code from the action log: what started, closed, was held,
resumed and relayed, the attached sessions left waiting or idle, and the
day's spend. No macOS banner.

## Look at

- t08's Resolution and the revised t02; `crates/relais/src/programme/watch.rs`
  and `cli/programme/watch.rs` (`act`, the action log).
- The homelab's Discord receivers, for how its webhooks are stored.

## Answer looks like

A merged change; one real page reaches the phone from a scratch `HELD`
that its model run could not settle, a second identical event the same
day does not, and one digest is posted from a day's action log.

## Live proof (held: needs the sessions webhook)

The code is merged (see the PR in the plan docs/plans/2026-12-08-session-notifier.md);
the ticket stays open, `hitl`, until one real page
reaches the phone. Recipe, runnable cold once the webhook file exists:

1. The person's steps (only they can):
   - create a `sessions` text channel in the homelab Discord server and its
     webhook (channel settings, Integrations, Webhooks, New Webhook);
   - set that channel's notifications to "All Messages" on the phone;
   - `install -d -m 700 ~/.config/relais && install -m 600 /dev/null ~/.config/relais/discord-sessions-webhook`,
     then paste the URL into that file (one line).
2. `relais programme notify` once (first run: starts at the end of
   `events.jsonl`, pages no history).
3. Append a scratch held ticket:
   `printf '{"at":"%s","kind":"ticket_held","programme":"scratch","ticket":"t19-proof","title":"Scratch held ticket","event":"00000000-0000-4000-8000-000000000019"}\n' "$(date -u +%FT%TZ)" >> ~/.local/state/relais/orchestrator/events.jsonl`,
   then `relais programme notify`: expect `notify: 1 paged` and one push on
   the phone.
4. Append the same line again (same programme, ticket, UTC day) and run
   `relais programme notify`: expect `notify: 0 paged`, no push.
5. `relais programme notify --digest <yesterday, YYYY-MM-DD>`: expect
   `digest posted` and one digest message.
6. Record the three observations in a `## Resolution` with
   `status = "closed"` and a `gist:` line.

## Handoff

held: the code is merged (PR #759); the live phone proof needs the person's Discord `sessions` webhook in `~/.config/relais/discord-sessions-webhook` and the phone's channel notifications. Only they can do step 1 of "Live proof"; once it exists, relaunch the ticket and run steps 2 to 6.
