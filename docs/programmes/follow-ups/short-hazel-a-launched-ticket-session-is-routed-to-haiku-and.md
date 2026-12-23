+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A launched ticket session is routed to haiku and ignores --model

## Question

The session router rewrites a `programme launch` ticket session to haiku and ignores `--model` (homelab an-t77 sessions bbbb8a1e and 8e3d2b2d built nothing; probe: `claude -p --model sonnet` gives haiku, `RELAIS_SESSION_ROUTING=off` gives sonnet). `launch` should turn routing off or honour `--model`.

## Look at

- `crates/greenlift-routing/src/router/` and `claude-plugin/hooks/router.ts`
- `crates/greenlift-programme/src/programme/launch/claude_code.rs` (the launch environment)

## Answer looks like

A launched ticket session runs on the model it was asked for, with a test on the launch environment or the router.

## Done when

- `programme launch --model sonnet` yields a sonnet session without the caller setting `RELAIS_SESSION_ROUTING=off`.
