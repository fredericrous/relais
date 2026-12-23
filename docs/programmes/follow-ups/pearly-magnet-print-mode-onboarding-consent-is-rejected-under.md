+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Print-mode onboarding consent is rejected under bypassPermissions

## Question

Under `claude -p --dangerously-skip-permissions`, onboarding consent is still rejected ("declined (dismissed)"): `consent.ts` `ask()` did not see `bypassPermissions` (`store.permissionMode` is set in `register.ts:632-640`). Diagnose: does print mode deliver `permission_mode` to the plugin hooks? Found by homelab an-t05, laptop pre-check, 2026-12-05.

## Look at

- `claude-plugin/hooks/consent.ts` (`BYPASS_MODE`, `isBypass`)
- `claude-plugin/hooks/register.ts` (where `store.permissionMode` is set, now near lines 651 and 665)

## Answer looks like

A measured answer: which hook events carry `permission_mode` in print mode, and a fix or a documented limit.

## Done when

- The cause is recorded with a hook payload from `claude -p --dangerously-skip-permissions`.
- Consent is accepted under bypass mode, or the limit is documented.
