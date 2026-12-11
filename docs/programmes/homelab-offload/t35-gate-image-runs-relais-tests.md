+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab", "relais"]
+++
# relais `cargo test` passes in a gate pod sized for it

## Question

t33 found the cache works, but a gate pod cannot run relais's `cargo test`
yet. 82 of 3,704 tests failed because `ps`, `pgrep`, `kill` and a few other
tools are missing from `gate-runner`. A warm run took about 8.3 min at
2 CPUs and 4Gi against 6m08s for CI's Linux leg, and memory touched the cap.
Add the missing tools to the image and give the `cargo-test` gate pod enough
CPU and memory that a warm run passes in less time than CI's leg.

## Look at

- t33's Resolution: the failing test list, pod shape and timings.
- homelab `gate-runner` image and the gate pod template (CPU and memory
  limits, the `greengate-gates-priority` quota, wk-3 capacity).
- t33's note that wk-3 preempted `gate-batch` pods for `forgejo-runner-heavy`
  (t37), which a longer, larger pod makes more likely.
- `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`,
  which t33 saw fail on the laptop on every run: if it fails in the pod too,
  it is not this ticket's fault; name it and file it as a relais follow-up.
- `gate-cache-*` size against t33's 30Gi recheck line (the volume prunes at
  40Gi).

## Answer looks like

A merged image change, the pod size chosen with the reason, and one warm
`cargo test --no-fail-fast` in a gate pod on the current relais tree: zero
failures, wall time below CI's Linux leg. If no size that wk-3 can hold
beats it, say so: t34 then has no wall time to save. A run preempted
(t37) is rerun, not recorded.

## Resolution

gist: With git 2.47, make and procps in `gate-runner` and a 4 CPU, 8Gi pod, a warm `cargo test --no-fail-fast` passes in a gate pod (3,786 passed, 0 failed) in 285 s against CI's 368 s, so t34 has 83 s to save; a 2 CPU pod passes but takes 432 s.

Measured 2026-12-11 on wk-3 (`talos-wk-3-gpu`), pod shape as t33 (`gate-batch`, uid 1000, `gate-cache-1` local-path, crates only through the proxy), image `gate-runner:main-f0f1560` (rustc 1.94.1, git 2.47.3), relais tree `a36c74868` (the branch head's code; the fixes below on top of `2fe9b1876`; the commits after it change only docs). The command is `cargo test --no-fail-fast`, warm `target/`, tini as PID 1 as in a real gate pod.

**Merged image changes (homelab).** #1621 adds `procps` (`ps`, `pgrep`, `pkill`, `/bin/kill`). #1625 adds `make` (the `relais init --command make` test) and git 2.47.3. The git change is not a package: bookworm ships 2.39.5, relais needs `git merge-tree --write-tree` and `--merge-base` (2.40 or later; 43 tests failed on it, and a first attempt from bookworm-backports failed in CI because that suite carries no git). The image now builds git from the kernel.org tarball, pinned by sha256, in a builder stage, into `/usr/local`.

**What the first pod runs showed, in order.**

| Run (pod, image) | Whole `cargo test` | Result |
|---|---|---|
| 4 CPU, 8Gi, `procps` image, `sleep` as PID 1 (cold `target/`) | 386 s | 73 failed: 43 for git 2.39, 9 not git |
| 4 CPU, 8Gi, same image, tini as PID 1 | 293 s | 68 failed: git, `make`, and the cases below |
| 4 CPU, 8Gi, git 2.47 image, tree with the relais fixes | 279 s | 1 failed (`every_worlds_fake_claude_is_the_one_warmed_inode`) |
| same, `TMPDIR=/cache/tmp` | 297 s | 0 failed, 3,786 passed, 6 ignored |
| final tree `a36c74868`, `TMPDIR=/cache/tmp`, warm, run in the foreground | 285 s | 0 failed, 3,786 passed, 6 ignored |
| 2 CPU, 4Gi, same | 432 s | 0 failed, 3,786 passed |
| CI Linux leg (t33) | 368 s (6m08s) | |

A first run with `sleep` as PID 1 fails the process-group tests, because orphans stay as zombies; the gate pod's image entrypoint is tini, so the later runs are the real shape. The 4 CPU runs were throttled for about 1 s in total, so CPU is not the limit above 4. A cold `target/` costs 40 s more (325 s). Peak memory read 2.9 GB on the 4 CPU pod (the cgroup counts page cache, 4.29 GB at the t33 cap) and well inside 8Gi.

**Pod size: 4 CPU and 8Gi, the `LimitRange` maximum.** Reason: 2 CPU takes 432 s, slower than CI; 4 CPU takes 297 s. The size is not set in the homelab manifests, so nothing changed there: `LimitRange` already admits 4 CPU and 8Gi, and the gate (t34) must ask for it. The quota arithmetic it leaves for t34: `limits.memory` is 12Gi, so one 8Gi cargo-test pod leaves 4Gi, one default 4Gi gate pod, and no room for the detached pod's 4Gi until one ends; `limits.cpu` 8 holds 4 + 2 + 2.1 only by a hair. wk-3 itself has room (62Gi allocatable, 51% used during the runs). No run was preempted: t37 (`gate-batch` survives the heavy runner) merged before them.

**relais bugs the pod found, fixed in this ticket's PR.**
- `libc::kill(pid as pid_t, ..)` made a PID above `i32::MAX` negative, and `kill(2)` reads a negative number as a process group. `kill(u32::MAX - 7)` in the tests signalled group 8, which in a pod is the first shell: it killed the test run and made `local_gate_round_trips_through_the_trait` read a live process. `alive`, `signal`, `signalable` and the three group paths (`group_alive`, `terminate_group`, `kill_group`, where a wrapped group number would have named one process) now refuse such a number, with a test that spawns a victim group and checks it is untouched.
- `a_signal_the_os_refuses_says_which_refusal_it_was` sent SIGTERM to PID 1, assuming init is not ours. In a gate pod init (tini) runs as uid 1000, so the test stopped the pod. It now skips that step when `/proc/1` is ours.

**Still the pod's to set (for t34).** `every_worlds_fake_claude_is_the_one_warmed_inode` hard-links a fake `claude` from `target/tmp` into the OS temp dir; on the pod the two are different mounts, the link fails and it falls back to a copy. `TMPDIR` on the same volume as `CARGO_TARGET_DIR` (here `/cache/tmp`) fixes it, and the gate command or the pod spec must set it. `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`, which fails on the laptop on every run (t33), passed in the pod whenever the run was a foreground `kubectl exec`. It failed (exit 0, not SIGINT) in two runs started with `setsid nohup ... &`: a background job of a non-interactive shell inherits SIGINT as ignored, so every descendant ignores the signal the test sends. The laptop failure is probably the same inheritance (not checked). So t34 must start the gate command in the foreground of the pod's entrypoint, not as a backgrounded job; the test is right, and no relais follow-up is filed.

**Volume.** `gate-cache-1` held 3.3 GB of `target/` and 0.13 GB of `CARGO_HOME` for this tree: far below t33's 30Gi recheck line (the prune is at 40Gi). The measurement directory was emptied after the runs.

**For t34: yes, worth running.** A warm gate in a 4 CPU, 8Gi pod finishes in 297 s against CI's 368 s, so the cluster saves about a minute and takes the laptop's whole `cargo test` load; the three things to carry over are the pod size, `TMPDIR` beside `target/`, and PID 1 as tini.
