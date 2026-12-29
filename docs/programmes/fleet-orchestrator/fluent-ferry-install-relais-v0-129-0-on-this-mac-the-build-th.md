+++
type = "task"
mode = "afk"
status = "closed"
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
gist: relais on this Mac is now 0.129.0 (x86_64 release binary, checksum-verified, installed at /usr/local/bin/relais).

The Mac is x86_64. Downloaded `greenlift-0.129.0-x86_64-apple-darwin.tar.gz` from the
v0.129.0 release, checked it against `SHA256SUMS`, and replaced `/usr/local/bin/relais`
(was `relais 0.125.0+fabric.1`; backup kept at `/tmp/relais-dl.PNpISM/relais-0.125.0.bak`).
`relais --version` now prints `greenlift 0.129.0`. Nothing was switched to `external`.
