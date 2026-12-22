+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Price the Claude 5.6 models in this machine's relais config

## Question

relais's machine config on this Mac (the per-user file the `native_unpriced`
refusal names, described under `[pricing]` in `docs/INTEGRATIONS.md`) has no
`[[pricing.models]]` entry for `claude-sonnet-5-6`, so a native run that routes
to `sonnet` is refused. It holds homelab follow-ups t177, t183 and t189, and
greengate follow-up f90. The file
also holds the trust grants, so agents are refused any access to it and the person edits
it. [f295](f295-native-runs-use-built-in-prices.md) can remove the need once
its fallback is released and installed; if that comes first, close this ticket.

`claude-opus-5-6` is included because `opus` is the escalation tier and would
be refused the same way when it resolves to that model.

## Steps

1. Append to the end of the file. Skip a model that already has an entry, and
   do not add a second `[pricing]` header.

   ```toml
   [[pricing.models]]
   ids = ["claude-sonnet-5-6"]
   input = 2000000
   output = 10000000
   cache_read = 100000
   cache_write_5m = 2500000
   cache_write_1h = 4000000

   [[pricing.models]]
   ids = ["claude-opus-5-6"]
   input = 4000000
   output = 20000000
   cache_read = 200000
   cache_write_5m = 5000000
   cache_write_1h = 8000000
   fast_input = 8000000
   fast_output = 40000000
   ```

   Only if the file has no `[pricing]` table, put this before the entries:

   ```toml
   [pricing]
   version = "2026-12-22"
   ```

   Rates: platform.claude.com/docs/en/about-claude/pricing, read 2026-12-22.
2. Check: `relais doctor` prints no `! pricing` line for either model.
3. Relaunch the held tickets, from the homelab checkout:

   ```sh
   relais programme relaunch follow-ups t177-preview-operator-size-waivers
   relais programme relaunch follow-ups t183-pkg-publish-vault-roles-and-tag-protection
   relais programme relaunch follow-ups t189-ghcr-auth-failure-fatal-with-verify-key
   ```

   Then, from the greengate checkout:

   ```sh
   relais programme relaunch follow-ups f90-ship-reads-branch-protection-contexts
   ```

## Answer looks like

`relais doctor` names neither model as unpriced, and t177, t183, t189
and greengate f90 are relaunched.
