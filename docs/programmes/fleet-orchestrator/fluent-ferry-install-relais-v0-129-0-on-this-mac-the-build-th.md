+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# install relais v0.129.0 on this Mac, the build that holds the lease-lost fix

## Question

The installed relais on this Mac is 0.125.0. The lease-lost fix that stoic-brick
checked (greenlift PR #1613, the losing node's passes leave the row unchanged)
ships from v0.129.0. Install v0.129.0 here, so the Mac runs the build the fix is in.

## Look at

- `relais --version` before and after.
- The tag `v0.129.0` on origin, and the install path this Mac uses for relais.

## Answer looks like

`relais --version` on this Mac reports 0.129.0. The lease-lost check reads the
fix on this host. Nothing is switched to `external` by this ticket.

## Resolution
Held, not closed. The v0.129.0 x86_64 binary was installed and checksum-verified, then put back to 0.125.0+fabric.1:
0.129.0 reads state from `~/.local/state/greenlift`, so with it the tick saw no live sessions and no bumps
(about 5 live tickets and 10 bumps sit in `~/.local/state/relais`). `relais migrate --dry-run` refuses while
the orchestrator runs, 5 sessions hold claims, a socket answers, run-663cd025f33dc-5ab1 is Verifying,
`~/.local/state/greenlift` already exists, and two in-place run markers and a broken checkout
(`kb-vision-wt-divine-canyon`) are left.
The 0.129.0 binary is at `/tmp/relais-dl.PNpISM/relais` (sha256 checked against SHA256SUMS).
Install it only together with `relais migrate`, after `orchestrator stop` and the sessions end.
