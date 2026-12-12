+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Four yanked crates warn on every land

## Question

After f53, `cargo audit` still reports four yanked crates: serde, serde_core and serde_derive 1.0.229, and pin-project-lite 0.2.17. Does `cargo update -p` onto the next non-yanked release clear all four without another change?

## Look at

- `cargo audit` output on `origin/main`.
- `Cargo.lock` entries for the four crates.

## Answer looks like

A `Cargo.lock` bump after which `cargo audit` prints no warning, or the crate that holds one back and why.
