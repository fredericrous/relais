+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# actor-denial-keeps-sni-host-name

## Question


Filed from azure-shore's final answer. A denied ClientHello line reports only its `destination` address and drops the host name in `sni`. ADR-0020's rollback matches removed hosts by name, so `ActorDenial` in `crates/relais/src/actor_denials.rs` needs an `sni: Option<String>` field. Related: [good-moon](good-moon-coordinator-reads-gateway-log.md).

## Look at

- `crates/relais/src/actor_denials.rs`: `ActorDenial` and the `clienthello` branch of the parser; the `CLIENTHELLO_PUBLIC` test line.
- `.adr/records/0020-the-sandbox-loop-only-removes-unused-egress-rules.md`.

## Answer looks like

`ActorDenial` carries `sni: Option<String>`, filled from the line's `sni` where present, with a test on `CLIENTHELLO_PUBLIC` that asserts it; `cargo test -p relais --lib actor_denials` passes.
