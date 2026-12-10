---
status: done
branch: prog/follow-ups/f48-cargo-pins-env-flake
repos: [relais]
adrs: []
ticket: relais:follow-ups/f48-cargo-pins-env-flake
plan-id: p-01M9FDZBVT042C799X5J07EQ9G
---
# cargo_pins_the_host_slot_for_tests names why it is red outside cargo

## Review panel
👉 **Decide:** none — approve if the guard stays strict and only its failure message names the cause.
📍 relais · 1 phase · next: Phase 1, the messages. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit.
**Changed by review:** messages name the variable and the command to run; three direct-run cases verified; one `const WHY`.
**Verdicts:** round 2 rust, unix approve, backend, tui approve-with-changes; 3 carried; words 530 → 671 (×1.27); remove 0, merge 0.

## Picture
```
cargo test -- verify::heavy      the test binary run directly
  [env] of .cargo/config.toml      [env] never applied
  HOST_SLOT   = ""                 HOST_SLOT = the shell's value:
  HOST_SLOTS  = "0"                  unset, or held:<pid>-<n>
        |                            under `greengate slot run`
        v                                    |
  cargo_pins_... green                       v
                                   cargo_pins_... red, by design,
                                   with a message naming why
```
The same test, started two ways: only cargo applies `[env]`, so the
direct run sees the shell's value and the guard goes red.

## Goal
f48 asks whether a sibling test sets or removes `GREENHARNESS_HOST_SLOT` in
the process while `cargo_pins_the_host_slot_for_tests`
(`crates/greenlift-verify/src/verify/heavy/tests.rs:1239`, moved from
`crates/relais/src/verify/heavy/tests.rs:1090`) reads it. It does not:

- No code in `crates/` calls `set_var` or `remove_var` on it; the only
  `remove_var` is `RELAIS_PERMISSION_MODE` in `cli/mod.rs`. `run.rs`'s
  `env_remove` and the lease's `env.insert` touch a child `Command` only.
- Reproduced today on `origin/main` (fd3fb1528), with the binary built by
  `cargo test -p greenlift-verify --features greenlift-core/testing --lib --no-run`
  (the binary path is the `Executable` line it prints):
  - the binary run directly, filtered to `verify::heavy`, inside
    `greengate slot run`: red, `left: Ok("held:8160-0")`; the other 72 green;
  - the binary run directly, this one test alone (`--exact`), with both
    variables unset: red, `left: Err(NotPresent)`, in 0.21 s, so with no
    siblings at all;
  - `cargo test ... -- verify::heavy` inside `greengate slot run`: 73 green.

The cause is the run, not a race: `[env]` in `.cargo/config.toml` reaches a
test only when cargo starts it, and the #645 investigation ran the test
binary directly. The test is the guard that says so, so it stays strict; its
failure message now names the cause, so the next person who runs the binary
directly reads the reason instead of filing a flake.

## Non-goals
- The test does not read the spawned command's env, and is not serialised
  with writers: there are none, and either would remove what it guards (the
  other tests queueing on the real host slots).
- It does not skip outside cargo: the direct run above passed 72 tests with
  a real `held:` marker and `GREENGATE_HOST_SLOTS` unset, which is the leak
  it exists to report.

## Code review
- relais: lang:rust (backend unix tui left out: messages and comments only)

## Change
1. `tests.rs` `cargo_pins_the_host_slot_for_tests`: each `assert_eq!` gets a
   message, its shared cause held once in a local `const WHY: &str` and
   interpolated as `"{WHY}"` (a const is not a format literal), naming the
   cause: `.cargo/config.toml`'s `[env]` reaches only
   tests `cargo test` starts; a test binary run directly inherits the
   shell's value. Each message starts with the variable it checks
   (`GREENHARNESS_HOST_SLOT`, `GREENGATE_HOST_SLOTS`) and ends with the
   command to run instead, on its own line so it copies cleanly and no line
   passes 80 columns:
   `cargo test -- verify::heavy` from the workspace root (the workspace
   build turns on the `testing` features the crate's tests need).
   The doc comment says the same in one line.
2. `.cargo/config.toml`: the comment line that names the test adds that it is
   red when the test binary is run directly, by design.
3. The ticket gets its Resolution, `status = "closed"`, and a `gist:` line.
   No map file is edited.

## Phases
- [x] Phase 1 — `crates/greenlift-verify/src/verify/heavy/tests.rs` (the
  messages and doc comment), `.cargo/config.toml` (the comment), and the
  ticket's Resolution in
  `docs/programmes/follow-ups/f48-cargo-pins-env-flake.md`; one commit. No
  `changes/` fragment: nothing a user of relais sees changes.

## Verification
- `cargo test -p greenlift-verify --features greenlift-core/testing --lib -- verify::heavy`
  in a host slot: green.
- The binary from the `Executable` line of `--no-run`, run directly with
  `--exact verify::heavy::tests::cargo_pins_the_host_slot_for_tests`:
  (a) under `env -u GREENHARNESS_HOST_SLOT -u GREENGATE_HOST_SLOTS`: exit
  101, `left: Err(NotPresent)`; (b) inside `greengate slot run`: exit 101,
  `left: Ok("held:<pid>-<n>")`; (c) with `GREENHARNESS_HOST_SLOT=` set and
  `GREENGATE_HOST_SLOTS` unset: exit 101, the second message shows. Each
  output names its variable, `grep -F 'run directly'` matches, the command
  sits on its own line, and no line passes 80 columns.
- The pre-commit gate's run on the commit: `cargo test` reports 0 failed
  for `greenlift-verify`, and `cargo clippy` shows no new warning in
  `heavy/tests.rs`.

## Outcome
Observed on the commit's tree (bcb96e1d1):
- `cargo test -- verify::heavy` from the workspace root, in a host slot
  (the command the message prints, run instead of the `-p` form): exit 0,
  73 passed, `cargo_pins_the_host_slot_for_tests ... ok`.
- The binary run directly with `--exact`: (a) env unset: exit 101,
  `left: Err(NotPresent)`; (b) in `greengate slot run`: exit 101,
  `left: Ok("held:47259-0")`; (c) only `GREENHARNESS_HOST_SLOT=` set: exit
  101, the `GREENGATE_HOST_SLOTS is not 0.` message. `run directly` matched
  each; the longest message line is 70 columns (81 before the first line
  was shortened).
- The pre-commit gate deferred `cargo test` and `cargo clippy` (host busy);
  they run at the push gate, not yet passed here.
- Carried from review: the 80-column limit is measured on the message
  lines only; the root command was run verbatim.

## Full reviews (reference)
- backend (sonnet): r1 approve-with-changes (19k, 20 s): direct-run
  verification underspecified (accepted), gate line vague (accepted).
  r2 approve-with-changes (26k, 18 s): the 80-column limit must exclude
  libtest's `thread … panicked at` header; run the recommended command
  verbatim. Both carried into implementation.
- lang:rust (sonnet): r1 approve (17k, 18 s): one `const WHY`
  interpolated as `"{WHY}"`; grep a fixed phrase (both accepted).
  r2 approve (22k, 14 s): the workspace-root command gets `testing`
  through resolver-2 dev-dependency unification (confirmed).
- tui (sonnet): r1 approve-with-changes (15k, 14 s): give the command,
  name the variable, 80 columns (all accepted). r2 approve-with-changes
  (20k, 15 s): run the exact printed command from the root (carried).
- unix (sonnet): r1 approve-with-changes (16k, 14 s): `env -u` for the
  red case, the `Executable` line, reach the second assert (accepted).
  r2 approve (19k, 10 s).
- ⚠ codex: exit 1, usage limit until 16:05; not relaunched.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=edeeab38f171 -->
