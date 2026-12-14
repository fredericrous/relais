# Full reviews: Relais ports build, PR 0b contract

All seats ran on sonnet-5-5.

## Round 1 (body 5f58c68a3ff6)

- **backend**, approve-with-changes (21k tok, 29 s): the `windows_sys` entry is unmeasured (accepted); the programme cut is undecided (accepted); `sync --check` on 0.22.1 is unverified (accepted); prove the CI gate turns red with a throwaway push (rejected: CI runs the same bare command as the local planted proof); a wall-time threshold (accepted); install hints in the failure (accepted); drop the PR 8 inputs (rejected: they keep the reshape facts for PR 8).
- **lang:rust**, approve-with-changes (38k tok, 41 s): the watch cut as written leaves the cycle (accepted, with a different cut: `watch/host.rs` becomes the sibling leaf `programme/host.rs`); pick `Held` into `load` (accepted); `has_handoff`'s visibility and its test (accepted); tests after each cycle commit (accepted); `gather` declared in `hook/mod.rs` (accepted).
- **platform**, approve-with-changes (25k tok, 30 s): one install step for both binaries through `gh release download` (accepted); verify `sync --check` (accepted); rewrite the stale comments (accepted); plant `windows_sys` (accepted); state the commit order and the rollback (accepted).
- **tui**, approve-with-changes (16k tok, 13 s): the failure message's shape (accepted); version check before `cargo fmt` (accepted); one report per cycle (accepted); checksum failure text (accepted); wrong-version cases (accepted).
- **unix**, approve-with-changes (17k tok, 18 s): `command -v` and an exact `=` compare (accepted); `unzip -j` of `ast-grep` only, so `sg` stays off PATH (accepted); bare runs, so exits 1 and 3 fail (accepted); install before `sync --check` (accepted).

## Round 2 (body bb3dff3ef180)

- **backend**, approve (27k tok, 15 s). Carried: run `greenspotter check` after each cycle commit; name where the 2026-11-08 comment lives (`ci.yaml`, above the greenspotter step).
- **lang:rust**, approve (45k tok, 15 s). Carried: `respond.rs`'s truncation test needs to import `gather`; the `host.rs` tests move with the leaf.
- **platform**, approve (29k tok, 9 s). Carried: no `rusqlite` plant inside `greenlift-core` outside `storage_full*` (none exists today).
- **tui**, approve (20k tok, 7 s). Carried: make the install hint a copyable command; pass greenspotter's exit code through.
- **unix**, approve (21k tok, 6 s). Carried: `set -euo pipefail` in the install step.

## Implementation delta (body 2ba7adff6588, then d285fbaa3c53)

Implementation found the `Held` cut left the load↔pause cycle, and that the cycle check reads TypeScript (35 edges in `claude-plugin/hooks`) with a staged rename widening it to the whole tree.

- **backend**, approve-with-changes then approve (35k + 38k tok): `check .` timing (accepted, 15.5 s); TS plant and strip test (accepted, measured); follow-up id in reasons (rejected: assigned when filed); plugin purity and tests (accepted); visibility (rejected: fields already pub); picture line (accepted).
- **lang:rust**, approve (56k tok): the `impl Programme` in `pause.rs` is legal; `paused` keeps `pub`. Carried: run the load tests after that commit.
- **lang:typescript** (new seat), approve-with-changes (21k tok): diff purity and plugin tests (accepted); a planted TS cycle (accepted); a shared reason (rejected: one hub, one reason); drop the wall-time bound (rejected: the decided plan sets it).
- **platform**, approve (38k tok). Carried: the follow-up id in the reason once filed.
- **tui**, approve-with-changes (27k tok): per-edge reasons (rejected: the import line names the edge); record the widened refusal (accepted, in the spike); timing and a TS plant (accepted).
- **unix**, approve (28k tok): waivers load-bearing (accepted, measured).
