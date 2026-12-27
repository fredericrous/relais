+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Programme views share one view crate

## Question

Filed 2026-12-27 by the person. A second programme view, the quest log
([creamy-dog](creamy-dog-a-quest-log-pane-beside-the-programme-map.md)), is to
run as its own command in a herdr pane beside `relais programme graph`. The
person does not want the quest log to depend on the map: both views should
depend on one shared crate instead, in line with
[relais-modularise](../relais-modularise/map.md).

Which pieces does that crate hold, and does moving them leave the map's
behaviour and golden frames unchanged? Today the pieces both views need sit in
three places:

- the drawing primitives (`Frame`, `Cell`, `Style`, `Tint`, `GlyphSet`) in
  `crates/greenlift-programme/src/programme/render.rs`, re-exported by `graph.rs`;
- the ticket view model (`GraphTicket`, `NodeState`) in
  `crates/greenlift-programme/src/programme/graph.rs`, next to the map's layout;
- the loader that builds it from origin, and the terminal loop (refresh, keys,
  quit, the 5-minute quiet, `--once` and `--ascii`) in
  `crates/greenlift/src/cli/programme/graph.rs`, `graph/view.rs` and `graph/tty.rs`.

The map's layout (`layout`, `Folding`, `Focus`, `paint.rs`) stays the map's.

## Look at

- The crate boundaries of [relais-modularise](../relais-modularise/map.md) and
  its build-time target (t01): the shared crate sits on `greenlift-core` at most,
  and neither view crate depends on the other.
- `crates/greenlift/tests/programme_graph.rs`: the golden frames must pass unchanged.
- [quaint-candle](quaint-candle-a-held-ticket-names-its-reason-and-stops-bouncin.md):
  the hold reason it adds to `ticket_held` should arrive in the shared view
  model, not in one view's copy. If quaint-candle lands first, carry the reason
  across; if this lands first, leave a field for it.

## Answer looks like

A merged relais PR that adds the shared crate and moves the primitives, the
ticket view model, the loader and the terminal loop into it. `programme graph`
uses the crate with no change in behaviour (golden frames and the
`greenlift-programme` tests pass), and `cargo tree` shows no edge between the
map and the quest log.

## Resolution

gist: programme views share `greenlift-view`; the map is its own crate, `greenlift-map`

- `greenlift-view` holds the cells, the ticket model (with an empty `hold`
  field for quaint-candle), the loader, the terminal shell and the loop, behind
  a `Pane` trait. `greenlift-map` holds the layout, the painter and the cursor.
  A quest log depends on `greenlift-view` alone.
- `greenlift-view` sits on `greenlift-core` and `greenlift-programme`, not core
  alone as "Look at" asked: the loader reads what lives in
  `greenlift-programme`. decided-by: agent (ADR-0080).
- Behaviour unchanged: `programme graph` golden frames and tty tests pass, and
  base and new builds print the same `--once` output.
