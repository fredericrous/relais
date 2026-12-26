+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Migrate wording: marker hint, known_gone comment, journal path twice

## Question

Wording found in `greenlift migrate` after the last review round of [super-bolt](../relais-modularise/super-bolt-relais-is-greenlift-in-the-tree.md):

- the in-place-marker hint names the `.git` directory instead of the checkout;
- the `known_gone` comment overstates the unmounted-volume case;
- `run` prints the journal path twice.

## Answer looks like

- Each of the three reads right, with a test where the output is asserted.
