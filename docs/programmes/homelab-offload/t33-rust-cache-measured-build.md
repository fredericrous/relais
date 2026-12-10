+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t31-rust-build-cache"]
repos = ["homelab", "relais"]
+++
# Measure a cold and a warm relais `cargo test` in a wk-3 pod with t31's cache

## Question

t31 picks the cache option on paper and says the measured build is its own
ticket. With that option deployed, how long does relais's `cargo test` take
in a wk-3 pod cold and warm, against the laptop's and CI's Linux leg?

## Look at

- t31's Resolution (the chosen option, egress, disk).
- The gate-runner image (no Rust toolchain or C compiler today, t23).
- t09's egress floor: a cache widens egress only to a named mirror host.

## Answer looks like

The cache deployed in homelab through a merged PR, the gate-runner image
carrying the pinned Rust toolchain, and a table: cold, warm, laptop, CI
Linux leg, in minutes, with the pod's I/O on wk-3. One line: whether the
warm time makes t34 worth running.
