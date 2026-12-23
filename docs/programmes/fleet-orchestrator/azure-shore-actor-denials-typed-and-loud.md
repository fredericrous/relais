+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# relais's actor denial source says what it skipped, in typed variants

Moved from homelab-offload t65 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t62 landed `relais::actor_denials::read` (PR #1238). Its backend and Rust
code reviews raised findings that were left unfixed:

- Malformed lines and lines with an unreadable time are skipped without a
  trace. Count them and name the count in the `Incomplete` text.
- When coverage is Unknown because the log starts after the run or the SAN
  has no line, the `verified` denials already read are emptied. Keep them.
- The coverage reasons are free text and the read error is a
  `Result<&str, &str>`. Replace both with typed variants.
- A line's time is modelled as two options. Model it as absent, unreadable,
  or at a time T.
- Missing tests: a 403 with a non-null `upstream` but empty `details`, and an
  `[egress]` line with an unreadable time.
- From t64's probe (2026-12-22, Substrate v1.1.0): a refused TCP attempt that
  is not HTTP leaves two JSON forms the parser does not count. A ClientHello
  that gets no reply is `leg":"clienthello"`, `chain":null`, `flags":"NR"`
  (count it as a denial). A non-HTTP byte stream on a port is status 400,
  `details":"http1.codec_error"`, `authority":null`; its port is on the
  `[egress]` line beside it. Count both, taking the target from that line.
- `bad address` is a failed lookup. Count it with the NXDOMAIN lookups, not as
  an unknown line.
- From flat-oyster's probe (2026-12-23): a refused `tlsPassthrough`
  connection to a blocked address (`leg":"passthrough"`, `flags":"UH"`, no
  status) counts as nothing. Count it as a denial.

## Look at

- `crates/relais/src/actor_denials.rs` (or wherever `actor_denials` lives on
  main) and its tests.
- t62's Resolution, and t51's "Coverage rule".

## Answer looks like

The module skips no line silently, keeps verified denials under Unknown,
uses typed reasons and a three-state time, and has the two new tests;
`cargo test -p relais --lib actor_denials` passes.

## Resolution

gist: `relais::actor_denials::read` counts every line it cannot use, keeps verified denials under Unknown coverage, and counts the three refusal forms the probes found.

- **Skipped lines.** `Skipped { malformed, unreadable_time }` is in both coverage variants, and their text names each non-zero count with its scope. Envoy's own logger lines and their indented continuations are not malformed. Lines of other actors and lines outside the run are filtered by design and not counted.
- **Coverage.** `DenialCoverage` is `Incomplete(Skipped)` or `Unknown { reason, skipped }`. `UnknownReason` is `LogUnread(LogReadError)`, `LogStartsAfterRun` or `NoLineForActor`. `read` takes `Result<&str, LogReadError>`. Only an unread log empties `verified`.
- **Time.** `LineTime` is `Absent` (kept in the run's window), `Unreadable` (never in it, counted, and enough to show the actor was seen) or `At(t)`.
- **New denial forms.** A `clienthello` with no `chain` and `NR` targets `destination`. A 400 `http1.codec_error` with no `authority` targets the last tunnel the same SAN opened, on its `[egress]` line. A `passthrough` with `UH`, no status and no upstream targets `sni`.
- **Lookups.** `bad address` counts with the NXDOMAIN lookups.

Limits: two tunnels of one actor open at once can cross, and a 400 then takes the later one's target. `UH` is Envoy's "no healthy upstream", so an allowed `tlsPassthrough` host that resolves to no address reads as a denial too.

Checked on the live gateway log for `t64-probe/narrow-1797978747`: the 400s target `10.107.192.69:8317` twice and `10.111.133.163:22` once, with no malformed and no unreadable line. Plan: `docs/plans/2026-12-23-actor-denials-typed-and-loud.md`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/azure-shore-actor-denials-typed-and-loud.md
