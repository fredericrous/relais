---
status: done
branch: prog/fleet-orchestrator/elite-kernel-test-an-unread-pass-checkout-whose-path-cannot-b
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/elite-kernel-test-an-unread-pass-checkout-whose-path-cannot-b
plan-id: p-01MB361CT0GV9J6517V83C3WKF
---
# Test an uncopyable not-read checkout

## Review panel

👉 **Decide:** none — approve if one test over a real checkout is the right level (decided-by: agent (ADR-0080)).
📍 relais · 1 phase · 381 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Changed by review:** the timed-out case joins the test; three mutations; clippy with `--all-targets`.
**Verdicts:** 4 approve; Codex approve-with-changes (1 carried); words 320 → 381 (×1.19).
📄 Full reviews: [reviews](2026-12-30-test-uncopyable-not-read-checkout.reviews.md)

## Picture

```
 drive pass hands down: timed out [], not read [b\n<ESC>]
                         |
        pass child asks for the origin of b\n<ESC>
                         |
   "... slow origin reads used up the time they share"
          one line, no command, no git started
```
The pass child says why the origin was not read, and offers no command to run.

## Goal

Cover the two cases of `inherited_detail` that no test reaches: a checkout
whose own path holds control characters, which the drive pass left not read
with nothing timed out, or which itself timed out. The message must offer no
command. A change that offered one, or printed the path raw, then fails a test.

## Non-goals

- No change to production code or to any message.
- The non-UTF-8 path is not repeated here: `command_target` has its own test.

## Code review
- relais: backend, lang:rust (unix, tui left out: one test, no output change)

## Behaviour

Nothing changes for a person. The new test,
`an_unread_checkout_whose_path_cannot_be_copied_is_offered_no_command`, sits
after `a_checkout_the_pass_left_unread_is_told_what_timed_out`, the
control-character pass test PR #1668 extended. That test is in `load.rs`; the
ticket names `origins.rs`, which holds the code under test. It is
`#[cfg(unix)]`, since Windows refuses a control character in a file name, and
uses a real checkout, so the key is matched by its canonical path.

It asserts that the error ends with
`this origin; slow origin reads used up the time they share`, names the
checkout escaped (`b\n\u{1b}`), holds no raw newline or ESC, holds no
`run: git`, and that no git was started. The same checkout handed down as
timed out gives the same, ending with `could not read this origin`.

## Phases

- [x] Phase 1 — the test: `crates/greenlift-programme/src/programme/load.rs`

## Verification

- Run the new test by name: the output reports 1 passed, not 0.
- Break the rule by hand (drop the control-character filter in
  `command_target`): the new test fails; restore the file: it passes again.
- The same with the own-checkout `command_target` call of `inherited_detail`
  replaced by `Some(own.as_path())`, and with `shown_path(repo)` replaced by
  `repo.display()` in the `Git` error of `load.rs`: it fails each time.
- `cargo test -p greenlift-programme --lib programme::load` passes, and
  `cargo clippy -p greenlift-programme --all-targets -- -D warnings` is clean.
- The push gates.

## Verification results

2026-12-30, on the committed test:

- The new test by name: 1 passed, 954 filtered out.
- Control-character filter dropped: fails, the message offers `run: git`.
- Own-checkout target replaced by `Some(own.as_path())`: fails in the timed-out case, the same way.
- `repo.display()` in the `Git` error: fails, the path is not escaped.
- Files restored: `programme::load` 76 passed, clippy with `--all-targets` clean.

## Implementation review

- implementation-review: approve-with-changes (87k, 35 s); fixed: this plan is closed with its observed results.
- backend: approve, no findings (56k, 22 s).
- lang:rust: approve, no findings (53k, 15 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=80f2d8fee45b -->
