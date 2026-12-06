+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "agent-console", "homelab"]
+++
# How the orchestrator reaches the person

## Question

When a session waits on the person, is held, or keeps dying, how is the
person told, away from the terminal included: a macOS notification, a push
to the phone (ntfy or similar on the homelab), the agent-console cockpit, a
digest? What exists on this host and in the homelab today, and how many
alerts a day would the states of t01 produce?

## Look at

- `agent-console/README.md` (the fleet cockpit) and what it reads.
- The homelab for a notification service already deployed
  (`homelab/` manifests: ntfy, gotify, Alertmanager receivers).
- `<relais state>/watch/actions.log` and the clear-relay log for a day's
  volume of events.

## Answer looks like

The channel recommended, with what exists and what must be built, and a
noise budget: which events alert at once, which go to a digest.

## Resolution

Relais inspect run `run-661f0cdb5a4d8-12bb9`, 2026-12-06: read the homelab
manifests, agent-console and the local logs; nothing was run.

gist: a separate Discord `sessions` channel through its own webhook, posted by relais, plus a daily digest and a macOS `osascript` banner; Discord is the homelab's only phone push, and session alerts must stay out of the noisy page channel.

- **Exists:** Discord receivers for Alertmanager and Flux
  (`kubernetes/homelab/monitoring/controllers/prometheus-operator.yaml`,
  `flux-notifications/provider.yaml`, the monitor cluster's
  `alertmanager.yaml`). No ntfy, gotify, pushover or apprise anywhere.
  agent-console has no notification code. Nothing calls `osascript`.
  Unverified: the Happier relay's push and `agentPushNotifEnabled`.
- **Rejected:** ntfy (a new stateful service); Alertmanager routing (the
  page channel already carries 7 to 15 critical names an hour,
  `homelab/docs/plans/2026-11-19-critical-alert-means-a-page.md`).
- **Noise budget:** at once: a headless driver waiting on the person over N
  minutes, a `HELD` report, a `clear-refused` relay, a session dying twice in
  an hour. Digest: submits, clears, `DONE` reports, one recovered death,
  disarms, interactive waits. Dedup per session and state episode.
- **Volume:** the clear-relay logged 1,301 events over 2026-11-14 to
  2026-12-06 (65 a day), of which 2 were `clear-refused`. About 26 sessions a
  day asked an `AskUserQuestion` (360 of 5,575 transcripts over 14 days).
  The at-once rate is unknown until the watcher's action log fills.

Ticket: [t19](t19-session-notifier.md).
