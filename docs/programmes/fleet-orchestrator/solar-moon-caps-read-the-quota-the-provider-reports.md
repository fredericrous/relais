+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# caps read the quota the provider reports

## Question

The person (2026-12-26) decided that the orchestrator's caps follow what the
provider reports, read through the CLIProxyAPI the fleet already uses, behind
an interface that lets the product be swapped (another proxy, the provider's
own endpoint) without touching the budget code. What does that interface look
like, and how do the tick's admission and the brownout steps read it?

This amends two decisions:

- homelab-offload t03: "spend: still capped by relais's ledger". The ledger
  stays, as the fallback and the accounting; the caps read the provider.
- fleet-orchestrator t34: the window sizes (USD 102 per 5 h, USD 5026 per
  week) are p90 estimates because "Anthropic publishes none". It does, per
  account, in its response headers, and the proxy records them.

## Facts (probe 2026-12-26 15:13 UTC, CLIProxyAPI v8.0.59)

- `GET /v8/management/credentials` with the management key (Secret
  `cliproxy/cliproxy-management`, key `key`; Vault
  `dynamic/cliproxy/management`) returns `files[]`, one per upstream account.
  The client key the sessions use cannot read `/v8/management`.
- Per account: `model_quotas.<model>.observed_at` and `.signals`, the raw
  `Anthropic-Ratelimit-Unified-*` headers: `5h-Utilization`, `5h-Reset`,
  `5h-Status`, `7d-Utilization`, `7d-Reset`, `7d-Status`,
  `7d-Surpassed-Threshold`, `Representative-Claim`, `Usage-Scopes`,
  `Fallback-Percentage`, `Overage-Status`.
- Units: utilization 0–1 (`0.62`), resets Unix seconds, status `allowed`, ….
- The figures are per account, not per model: every model of one account
  carries the same 7d value, written by whichever response came last. Read
  the newest `observed_at` across the account's models.
- Fable has its own weekly pool: `7d_oi-*` and `Usage-Scopes.claimed`
  (account #0: shared 7d 62 %, Fable 6 %).
- The 5 h headers appear only near the limit: only the busy account had them
  (`0.18 allowed`). Absent 5 h means "not near", not "unknown".
- Readings go stale: account #0's Fable figures were from 12-17 (no Fable
  traffic since).
- The proxy's own enforcement is in `cooldowns[]`: `reason`
  (`credential_quota`, `quota`), `http_status` (429), `retry_at`, `scope`
  (`credential` or `model`). At the probe, account #1 was at 99–100 % weekly
  with a credential cooldown until 2026-12-27 07:00 UTC; the p90 estimate
  could not see that one of three accounts was out.
- `failed` counts per account (376–454) are present; their meaning is unread.

## Answer looks like

- A `QuotaSource` trait in relais: `read() -> Vec<Window>`, a `Window` being
  account, kind (`5h`, `7d`, `7d-fable`, `day-usd`), utilization 0–1,
  `resets_at`, `observed_at`, and `exhausted_until` from a credential
  cooldown. Each adapter converts to these units; the budget code names no
  product.
- Adapters: `cliproxy` (v8 credentials), `ledger-estimate` (today's t34
  figures, the fallback). `anthropic-oauth` (`/api/oauth/usage`) and
  `litellm` (per-key `max_budget`) are named in the trait's doc, not built.
- Headroom per kind is the sum over accounts of (1 − utilization); an account
  with a credential cooldown counts 0. The tick's admission and the brownout
  steps read headroom instead of the p90 sizes.
- A reading older than a bound falls back to the ledger estimate for that
  account, and the tick journals which source each step used. A missing
  reading never stops anything.
- The management key is read on the coordinator only, never mounted in a
  worker pod; it never appears in output, events or spans.
- `relais orchestrator start` prints each account's 5 h and 7 d figures, its
  reset and the reading's age.
- Tests: unit parsing of a recorded response (account emails removed), the
  stale fallback, the cooldown-is-zero rule, the per-account newest reading.
- The t03 and t34 Resolutions get an "Amended 2026-12-26" note pointing here.

## Look at

- `crates/greenlift-programme/src/programme/budget.rs`, `orchestrator.rs`.
- `crates/greenlift/src/cli/orchestrator.rs` (`start`, `tick_budget`).
- t34 and t28 Resolutions; homelab-offload t03, t27.
- homelab `docs/operations/cliproxy.md` (management route, key rotation).
