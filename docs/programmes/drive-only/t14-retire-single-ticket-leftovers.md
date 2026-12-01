+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t13-live-proof-and-measure"]
repos = ["relais", "greenbelay", "skills"]
+++
# Remove what only single-ticket mode used

## Question

After the live proof passes, delete the code and text only a single-ticket session reached: the one-ticket reservation path in `programme next`, the named-ticket relay branch that no prompt now takes, and any pin or test that guards them. Keep what the size boundary still needs (its resume line names a ticket).

## Look at

- t13's Resolution.
- `rg 'next --claim'`, `namedTicket` in the relay, and the pins in `crates/relais/src/install/mod.rs`.

## Answer looks like

Each removed path listed with the test that proved nothing reaches it. Every suite passes. A line in each repository's `CHANGELOG.md`.

## Resolution
