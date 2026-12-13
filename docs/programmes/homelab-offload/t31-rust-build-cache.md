+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = ["t23-gate-platform-inventory"]
repos = ["homelab", "greengate", "relais"]
+++
# How a cold pod builds a Rust gate without a full rebuild

## Question

The Rust gates (`cargo-test`, clippy) of amont and relais are the gates that
hold host slots longest: on 2026-11-07 a land's `cargo-test` waited 1m53s
behind other Rust suites, and slot waits reached 12–18 min (amont 2.3.0's
plan, `docs/plans/2026-11-07-a-land-waits-for-a-slot-once.md` in amont).
They stay on the laptop today. t23 said `cargo-test` is macOS-only; that was
wrong (reopened 2026-11-11: CI passes it on Linux for both repos), so a Linux
pod or Coder workspace could run them, and would start cold every time. The cluster
has mirrors for npm, Go and images, but none for cargo (map notes). Which
cache makes a cold pod's Rust build cost close to an incremental one:

- a crates.io mirror or proxy (registry and index, so no build fetches from
  the internet under default-deny egress);
- sccache, with which backend (an in-cluster S3 such as Ceph RGW, a
  node-local disk on wk-3, a PVC), and how its hit rate is measured;
- a per-repo `target/` cache keyed by `Cargo.lock` and toolchain, carried
  as an Argo artifact or a volume.

It also asks what each one costs in disk and I/O on wk-3, given t05's
finding that OSD disk I/O is the binding limit.

## Look at

- t05's Resolution (capacity, I/O limit) and t26's (Argo lane, snapshots).
- What exists on the homelab, read 2026-11-11: `amont-gates` already has a
  50Gi `gate-cache-detached` volume on wk-3's local-path storage (not on the
  Ceph OSD disks), plus two unused `gate-cache-N` volumes. Argo has no
  `artifactRepository` configured. The Ceph object store `ceph-objectstore`
  (RGW) is Ready. There is no cargo mirror; npm (verdaccio), pypi (proxpi) and
  Go (goproxy) exist under `apps/packages/`, and the gate namespace's egress
  policy allows only verdaccio and proxpi.
- The gate-runner image has no Rust toolchain or C compiler (t23's findings).
- relais seeds dependency trees by copy-on-write clone and stops seeding on a
  filesystem without reflink (ext4, overlayfs, CephFS): scratch for a Rust
  build needs XFS or btrfs (`workspace/reuse.rs:252-261`).
- sccache cannot cache incrementally compiled crates (`CARGO_INCREMENTAL=0`
  is needed) and needs the same absolute build path on every node.
- t23's inventory: which Rust gates could ever be `platform=any`.
- t09's floor: a cache must not widen egress beyond a named mirror host.
- `crates/amont-runtime/src/host_slots.rs` in amont: why Rust gates are
  heavy and how long they hold a slot (`waits.jsonl` names each gate since
  amont 2.3.0).

## Answer looks like

A desk answer, with no cluster pod run. One row per option: what it caches,
where it runs, the egress it needs, and the disk and I/O it costs on wk-3.
Then one line: the option the first Rust slice uses, or that no cache is
needed yet and why.

A measured cold vs. warm build in a wk-3 pod is **not** part of this ticket.
It is needed only once a cache option is chosen, and it then becomes its own
ticket, with the chosen option as its question.

## Resolution

gist: Rust gates in a cold pod use a cargo registry proxy (the one named egress host) plus a per-slot `target/` volume on wk-3's local-path disk; sccache and an Argo artifact wait.

A desk answer, 2026-12-10, from the repositories and the findings of t05, t09,
t23 and t26. No pod was run; sizes marked *(estimate)* are not measured.

**Facts that shape the options**

- Neither Cargo.lock has a git source, so a crates.io proxy covers every
  fetch: relais has 133 packages and amont 189. relais pins `1.94.1` with
  rustfmt and clippy in `rust-toolchain.toml`, so the image can carry that
  toolchain and no run fetches from static.rust-lang.org.
- relais's lockfile holds a C-building crate (`libsqlite3-sys`, `cc`); amont's
  holds none. The image needs a C compiler regardless, since rustc links
  through `cc` on linux-gnu (t23: the image has none today).
- The laptop's relais `target/` is 12G and amont's 895M. The relais figure
  spans every profile and months of builds. One test profile is a few GB
  *(estimate)*.
- Local-path on wk-3 is not on the Ceph OSD disks (wk-3 has no OSD, t05). The
  Ceph object store (RGW), PVCs on Ceph and CephFS all land on the OSD disks,
  where t05 found disk I/O binding.

**One row per option**

| Option | What it caches | Where it runs | Egress it needs | Disk and I/O on wk-3 |
|---|---|---|---|---|
| A. crates.io proxy | the registry index and each `.crate` file; no compiled output | one Deployment in `apps/packages/`, beside verdaccio, proxpi and goproxy | pods reach only the proxy's cluster host (a source replacement to a `sparse+` URL); only the proxy reaches `index.crates.io` and `static.crates.io` | a few GB for two lockfiles *(estimate)*; small sequential writes on first fetch; best on a local-path PVC, since a lost cache just refills. It needs no gate-namespace change beyond adding that one host |
| B. sccache | one compiler output per crate and flag set, so a changed crate recompiles and its dependants miss | in the pod, as `RUSTC_WRAPPER` with the binary in the image | none for a local-disk backend; RGW needs a path to the S3 endpoint | local disk: the existing `gate-cache` volume, no OSD I/O. RGW or a Ceph PVC: many small objects on the binding OSD disks, so no. It needs `CARGO_INCREMENTAL=0` and the same absolute workdir (say `/work`) in every pod. Hit rate is read from `sccache --show-stats --stats-format json` at the end of each run |
| C. `target/` cache keyed by `Cargo.lock` and toolchain | everything cargo wrote: dependencies and, with incremental on, the workspace crates | the gate pod, with the directory mounted from a volume | none | as a volume: the `gate-cache-N` PVCs on local-path, 50Gi each, nothing copied, no OSD I/O. As an Argo artifact: there is no `artifactRepository`, and it would be RGW, so each run would move several GB through the OSD disks both ways. No |

Three limits to know when comparing them:

- **C's mtimes.** A fresh checkout gives sources new mtimes, so cargo rebuilds
  the workspace crates. Registry dependencies, the long part, are
  mtime-independent and hit. With incremental left on, a rebuilt workspace
  crate is cheap.
- **C's growth.** A volume keyed by `Cargo.lock` collects stale artifacts and
  needs a prune (the toolchain bump or lock change starts a new directory;
  `cargo-sweep` or a size cap trims the old). It also pins one volume to one
  pod at a time, which fits slots: one `gate-cache-N` per slot. Those volumes
  are not empty: they already hold the pre-commit/push lane's per-repo caches,
  and the `fetch` init container prunes a whole volume above 40Gi
  (`apps/greengate-gates/pvcs.yaml`), while relais's laptop `target/` is
  already 12G. A Rust `target/` must fit under that prune or be exempt from it;
  the deploy PR for t33 settles which. The detached (Argo) lane uses its own
  `gate-cache-detached` volume with per-repo subPaths, which `fetch` prunes
  the same way, so the first slice's
  lane picks which volume is meant.
- **Reflink.** relais's own copy-on-write seeding stops on a filesystem
  without reflink (`workspace/reuse.rs:252-261`). The volume is mounted in
  place and not copied, so this does not apply; whether wk-3's local-path is
  XFS is unchecked and only matters if a copy step is added.

**The option the first Rust slice uses: A plus C-as-volume.** The proxy
(A) is needed under default-deny whichever cache follows: without it
a cold pod either fetches from the internet (widening egress past t09's floor)
or fails. The per-slot `target/` volume (C) on `gate-cache-N` gives a warm pod
close to an incremental build and adds no OSD I/O. sccache (B) waits: it
helps when several branches build at once, but it adds a binary and a hit-rate
signal to the image, and local disk already gives the same hit for the one
node that runs these gates. Revisit B if a warm run misses after a branch change or a second repository
shares a volume; t33's measurement should add a warm run on a second branch
to show it. "No cache is needed yet" was weighed and
rejected: CI's Linux leg builds and tests relais cold in 6 m 45 s (t23), so
a cold pod is not unusable, but the pod's gain is the slot waits (12-18 min
at worst) and a warm start only widens it.

**Left for t33** (it now carries this option as its question; its Answer should
also name the prune decision above): the proxy
software (Panamax mirrors all of crates.io and is far too large; a caching
proxy or a registry with a crates.io upstream fits, and none is verified
here), the gate-runner image's toolchain and C compiler, and the measured
cold, warm and laptop times with the volume's real size and wk-3's I/O. t34
is unchanged.
