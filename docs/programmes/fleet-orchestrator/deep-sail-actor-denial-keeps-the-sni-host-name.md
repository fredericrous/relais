+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# actor denial keeps the sni host name

## Question

From [azure-shore](azure-shore-actor-denials-typed-and-loud.md) (related to
[good-moon](good-moon-coordinator-reads-gateway-log.md)): a denied ClientHello
line in `relais::actor_denials::read` reports only its `destination` address
and drops the host name in `sni`. ADR-0020's rollback matches removed hosts by
name, so add `sni: Option<String>` to `ActorDenial`, filled from the line, with
a test on `CLIENTHELLO_PUBLIC`.

## Look at

- `crates/relais/src/actor_denials.rs`.

## Answer looks like

`ActorDenial` carries `sni`, and the test passes.
