+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The graph viewer says nothing when a key cannot act

## Question

In `relais programme graph` (f190), the arrow keys, `h`, `l`, `Home` and `End`
clamp silently when every column already fits, and `f` does nothing when no
ticket is worked. Seen on `docs/programmes/phase8-learner`: the person pressed
keys and "nothing happened". Should the viewer show a short footer hint after
such a key ("all columns fit", "no worked ticket to follow")?

## Look at

- `crates/relais/src/cli/programme/graph/view.rs` (the key handler, `press`) and `tty.rs`
- the slots viewer (`crates/relais/src/cli/slots/view.rs`), which already answers an unknown key with "no such key; ? for help": the same footer-notice mechanism may serve both

## Answer looks like

A key that cannot act shows a notice in the footer for about two seconds, with a
unit test per case (all columns fit, no worked ticket), or a reason the silence
is right.

## Resolution

gist: the graph viewer shows a 2-second footer notice when a key cannot act ("all columns fit", "no worked ticket to follow"); `View` carries the notice and `press` takes whether a ticket is worked, with a unit test per case and one for the expiry. The slots viewer's notice is its own `LiveContext` field; the two share the idea, not the code.
