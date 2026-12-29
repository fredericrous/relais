+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric"]
+++
# relais-fabric's client matches ResourceId::Decision

## Question

The relais-fabric client does not compile against `greenlift` main: two
matches in `crates/client/src/fleet.rs` lack an arm for
`ResourceId::Decision`. Add those arms so a private build of greenlift
linked to the client compiles, which a node needs before it goes `external`.

The client also still depends on the crate name `relais` at v0.124.0; that
renaming is relais-modularise's
[genial-violin](../relais-modularise/genial-violin-homelab-and-fabric-names-follow-greenlift.md),
not this ticket. Land the arms on whichever name the client depends on when
this runs.

Filed by the fold of
[homely-frost](homely-frost-a-lapsed-hold-resumes-and-releases-with-its-epoc.md)
(greenlift PR #1604), from its leftovers: its probe built only after a
scratch copy patched these two matches.

## Look at

- relais-fabric `crates/client/src/fleet.rs`: the two `match` over `ResourceId`.
- greenlift's `ResourceId` enum, where `Decision` was added.

## Answer looks like

A relais-fabric PR, merged: the client compiles (`cargo build`, `cargo test`
of the client crate) against the greenlift revision it pins, with
`ResourceId::Decision` handled in both matches. Commands and the merged PR
in the Resolution.
