---
status: done
branch: prog/fleet-orchestrator/onyx-hawk-unread-checkout-lists-drop-paths-containing-a-co
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/onyx-hawk-unread-checkout-lists-drop-paths-containing-a-co
plan-id: p-01MB42ENJSFNFMT2YSVRRJ66FY
---
# Unread lists carry colon paths

## Review panel

👉 **Decide:** none — approve if escaping the separator is enough.
📍 greenlift · 1 phase · 519 words · next: implement Phase 1. Panel: backend (sonnet-5-6), codex (cli 0.169.0).
**Changed by review:** test setup under a `:` symlink target; old unit test rewritten; Windows gate.
**Verdicts:** 1 approve; 3 carried; words 374 → 519 (×1.39).

## Picture

```
drive pass
    | unread_env                       (new: '%' as %25, ':' as %3A)
    v
GREENLIFT_ORIGIN_{TIMED_OUT,NOT_READ}  ':' between paths
    | handed_down                      (new: decodes %25 and %3A)
    v
claim / launch / capacity
```

The pass encodes each path into the variables and the child decodes it, so
no path is left out for holding the separator.

## Goal

A drive pass tells its `claim`, `launch` and `capacity` children every checkout
it could not read, a path holding `:` included. A child then names the same
checkout as the `drive` line and does not wait on a hung read again.

## Non-goals

- Windows: `join_paths` already quotes its separator `;`, and refuses only `"`,
  which no Windows file name can hold. Its branch is unchanged.
- The wording of any refusal, and which checkouts count as unread.

## Code review

- greenlift: backend, lang:rust, unix (tui left out: no output format change)

## Stock option

none, because the change adds no script or service: two variables that
already exist get an escape for their separator, with no new dependency.

## Behaviour

- On Unix the two variables hold the paths joined by `:`, each with `%` written
  `%25` and `:` written `%3A`, over the path's raw bytes, so a path that is not
  UTF-8 is still carried. A path holding neither byte is written as before.
- `handed_down` reverses it, and still returns nothing outside a pass.
- The variables are private to greenlift: the children run the pass's
  executable path. An upgrade during a pass can put another version there; a
  path holding `%` or `:` may then not match and be read once more, or a
  literal `%3A` be decoded onto a sibling named with `:`, which that one child
  then does not read. Both need an upgrade mid-pass, the second also two such
  siblings, and it ends with the pass, so no compatibility code is added.

The encode and decode helpers are a `cfg(unix)` / `cfg(not(unix))` pair, so
`std::os::unix::ffi` is never imported on Windows; `make lint-windows` passes.

## Phases

- [x] Phase 1 — encode and decode the lists, with tests:
  `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/tests/programme_drive.rs`,
  `changes/unread-lists-carry-colon-paths.md`

## Verification

- Phase 1, red first: a drive pass whose hung checkouts resolve under a
  directory named with `:` → on the unchanged code a child asks a hung checkout
  again; after the change each is asked once, by the pass. Only the symlink
  targets of the hung checkouts sit under the `:` directory (the world's `bin`
  goes on `PATH`). The fake `git` logs the two variables as separate fields, and
  `capacity_was_told_the_hung_checkouts` decodes each entry before comparing.
- Phase 1: a `claim` of the held `t1`, run with exactly the two logged values
  and the mark of a pass → its
  refusal names the checkout under the `:` directory and starts no read there.
- Phase 1: unit round trip of paths holding `:`, `%`, `%3A` and a non-UTF-8 byte
  through `unread_env` and `handed_down` → the same lists.
  `a_child_is_told_each_list_and_an_empty_one_is_removed` is rewritten: on Unix
  `/r/a:b` is now carried encoded; on Windows `"` is still left out.

## Outcome

Shipped as planned; both `a_passs_children_…` variants kept a sibling's
nine-directory cases after a rebase conflict.

Observed (rebased tree unless said):

- Red first, `drive.rs` of the base with the new test:
  `a_passs_children_ask_no_checkout_whose_origin_it_could_not_read` failed with
  `capacity not told` (empty lists), earlier than the predicted second read.
  Green: `programme_drive -- hung origin`, 9 passed, that test and
  `a_drive_asks_each_hung_plain_checkout_once` among them.
- The `claim` of `t1`, inside the first of those tests: non-zero exit, stderr
  named `…/st:ore/h1`, no new read of a hung checkout.
- `a_child_reads_back_every_path_the_pass_listed` and
  `a_child_is_told_each_list_and_an_empty_one_is_removed` passed, among 102
  `cli::programme::drive` unit tests.
- `make lint-windows`: exit 0.
- relais `run-663ddf26e3a14-4ee9` ended `budget_exhausted` while queued in
  verification; its candidate was applied and checked here, and the commit gate
  passed on it.

## Implementation review

- implementation-review: approve-with-changes, three rounds; `%25` literal fixed, results recorded here; 92k/35 s, 46k/24 s, 36k/33 s.
- backend: approve, then approve after rebase; 55k/37 s, 27k/19 s.
- lang:rust: slice match fixed; approve, approve; 49k/21 s, 13k/7 s, 19k/13 s.
- unix: approve, then approve after rebase; 49k/14 s, 23k/19 s.

## Full reviews (reference)

Round 1: backend, lang:rust, tui and unix each approve-with-changes (49k/121 s,
44k/55 s, 22k/19 s, 25k/25 s): the test helper compares encoded values, the
old unit test asserts the old behaviour, the two variables need separate log
fields, the upgrade bound, `cfg(unix)`. All applied.

Round 2: backend approve (78k/88 s), lang:rust approve-with-changes (27k/36 s),
tui approve (19k/13 s), unix approve (28k/15 s). Carried into implementation:
the round-trip test is `#[cfg(unix)]`, and `make lint-windows` is a check.

Codex: approve-with-changes, one high: the upgrade bound was understated. The
sentence is corrected; versioned variables not adopted. Backend re-run:
approve (20k/17 s), carried: `%25` behaves as `%3A` does, and joins the round
trip's inputs.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=2f86849b1f0b -->
