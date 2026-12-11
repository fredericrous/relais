+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: A cache-warm wk-3 pod compiles relais in 12 s instead of 1m52s, but its `cargo test` still takes about 8.3 min at 2 CPUs against CI's 6m08s Linux leg, and 82 tests fail there for missing `ps`/`pgrep`, so t34 is not worth running yet.

Measured 2026-12-10/11 in a pod on wk-3 (`talos-wk-3-gpu`), the gate pod shape: 2 CPU limit (`cpu.max 200000 100000`), 4Gi memory, `gate-batch` priority, image `gate-runner:main-210b52f` (rustc/cargo/clippy 1.94.1, gcc 12.2), crates only through the proxy, `target/` and `CARGO_HOME` on `gate-cache-1` (local-path, wk-3's NVMe, not the Ceph OSDs). Tree: relais at `f3eac8a97`; the command is `cargo test --no-fail-fast`.

**Deployed (homelab PR #1604, merged):** `crates.packages.svc:8080`, an nginx caching proxy (`apps/packages/cratesproxy.yaml`; index 5 min, `.crate` 365 d, upstream TLS verified, 25Gi local-path PVC, pinned to wk-3); both gate egress policies allow :8080 and exempt `app=crates-proxy` from the packages deny; the image installs rustup 1.29.3 (sha256 pinned), toolchain 1.94.1 with rustfmt and clippy, gcc, and `/.cargo/config.toml` replacing crates-io with the proxy. Checked live: from a gate pod the proxy answered the index and a crate (second fetch `HIT`), and `static.crates.io` direct timed out. Over the runs the proxy logged 397 HIT and 217 MISS and holds 22 MiB. The measurement pod's `rustc --version` was `1.94.1`.

| Run (times as m:s, or seconds where marked) | Compile | Whole `cargo test` | CPU used | Disk written | Notes |
|---|---|---|---|---|---|
| Pod cold (empty `target/`, empty `CARGO_HOME`, proxy filling) | 1m52s | 9m45s (585 s) | 374 s | 10.1 GB | 125 registry crates, 217 proxy MISS |
| Pod cold, proxy warm | 1m53s | 9m42s (582 s) | 367 s | 10.1 GB | same, all HIT |
| Pod warm, fresh checkout of the same tree (new mtimes) | 12 s | 8m19s (499 s) | 276 s | 9.5 GB | workspace crates rebuilt |
| Pod warm, second tree (12 merges older) | 29 s | 8m14s (494 s) | 293 s | 9.6 GB | |
| Laptop cold: not comparable (loaded by other sessions, stopped at a failing test binary) | 9m54s | n/a | | | |
| Laptop warm: not comparable (loaded) | 0.4 s | tests alone 26m summed over binaries | | | |
| CI Linux leg (ubuntu-latest, run 48657480783) | | 6m08s whole job | | | t23 read 6m45 |

Pod I/O is `io.stat` of the pod's cgroup. Peak memory was 4.29 GB at a 4Gi (4.29 GB) limit, and CPU throttling totalled 7 to 8 s per run. `target/` is 2.1 GB for one tree and 3.3 GB after a second, `CARGO_HOME` 100 MB.

**Reading it.** The cache works: the proxy is hit on every fetch after the first, a cold build with a warm proxy equals a cold one (the compile is CPU-bound, not fetch-bound), and a warm `target/` cuts the compile to 12–29 s. But the compile was only 1m52s of the 9.7 minutes; the tests are the rest. A warm pod run is 8.3 min against 6m08 for CI's whole leg, so the pod saves no wall time. The warm run on a second tree reused the volume as t31 asked, and sccache is not needed: a different tree rebuilt in 29 s.

**Prune decision (t31 left it here).** The `fetch` init container deletes a whole volume once it passes 40Gi. `gate-cache-1` was unbound and empty before this run, so the only content is relais's `target/` (2.1 GB for one tree, 3.3 GB after a second) and `CARGO_HOME` (100 MB): about 3.4 GB of 40Gi, and no exemption is needed. A volume that also carries a lane's per-repo caches (as `gate-cache-0` does) has less room, so read its size first; revisit when `target/` plus those caches pass 30Gi, which leaves a margin under the prune.

**Not green yet in the image.** 82 of 3,704 tests failed, 61 of them in `relais --lib`: `ps`, `pgrep` and `kill` are missing (`sh: ps: not found`), and a few more tests need other tools. The failing tests are not a cache fault. Do not read the pod's `cargo test` as passing. The laptop also fails `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` on every run.

**For t34, whether the warm time makes it worth running: no, not as it stands.** It becomes worth running once the image carries `procps` (and the other missing tools) and the pod gets more than 2 CPUs and above 4Gi memory (the peak touched the cap), since the tests, not the build, are what a cache cannot shorten.

**Things found on the way (follow-ups, not done here):**
- wk-3 preempted the `gate-batch` pod twice within an hour, in favour of `forgejo-runner-heavy` pods (priority none) when the node ran short of memory; a multi-minute gate pod there can be killed at any moment.
- A gate pod's first DNS lookup often times out (20 s, then answers): `/etc/resolv.conf` lists the node-local resolver 169.254.20.10 first and the egress policy denies the host, so every lookup waits for the second server. It slows npm and the proxy alike.
- The Quota `greengate-gates-priority` admits only `gate-batch` pods (`pods: 0` otherwise); a manual pod needs `priorityClassName: gate-batch`.
- Pre-existing: the `/cache` volume is mode 777 under local-path, so uid 1000 writes without `fsGroup`.
