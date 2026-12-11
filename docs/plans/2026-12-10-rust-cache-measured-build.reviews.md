# Full reviews (reference): rust cache measured build

Round 1. backend: approve-with-changes. Rejected: pass/fail threshold (the ticket asks for a table and one line); proxy-side egress policy (`packages` has no CNP). Accepted: checkout transport, nginx failure modes, three runs per cell.
Round 1. platform: approve-with-changes. Accepted all seven: both CNPs need port 8080 and the proxy label in the deny list (blocking), nodeSelector/Recreate, cache bound, TTL/lock/stale, digest pin and read-only root, rustup pin and CARGO_HOME, Cargo.lock sources check.
Round 2. backend: approve-with-changes; carried into implementation: state the t34 comparison in the Resolution, reword "only that Deployment reaches the upstreams", verify MISS then HIT in the proxy log.
Round 2. platform: approve-with-changes; carried: `df` on wk-3 before the merge (21g of cache plus `target/` volumes); the cargo `config.toml` sits at `/.cargo/config.toml`, verify with `cargo config get`. The access-log gap was fixed in the manifest.
