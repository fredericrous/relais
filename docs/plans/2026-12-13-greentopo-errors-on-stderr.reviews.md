# Full reviews: relais reads greentopo's --json error on stderr

## Round 1 (body 7ab449b05b2a)

- backend (sonnet, 17k, 16 s): approve-with-changes. 1 medium Verification
  not observable; 2 medium whole-stream stderr parse is brittle; 3 medium
  release ordering has no gate; 4 low doc `exit` vs process exit; 5 low
  rollback after the tag. All accepted.
- lang:rust (sonnet, 21k, 23 s): approve-with-changes. 1 high real caller
  test exists (`resolve_with_path`), a swap compiles; 2 high existing call
  sites to update; 3 medium line scan; 4 medium exit 1–3 with a verdict
  stdout; 5 low cap the detail; 6 low doc comment. All accepted.
- tui (sonnet, 17k, 18 s): approve-with-changes. 1 medium line scan;
  2 medium escape and cap the detail; 3 low first line only, state it;
  4 low hedged pilot. All accepted.
- unix (sonnet, 16k, 17 s): approve-with-changes. 1 high line scan, last
  line first; 2 medium strip control characters, cap; 3 medium exits
  outside 0/4–7 are failures; 4 low hedged pilot. All accepted.

Growth ×1.39 past ×1.25: the additions answer high findings or fix an
unverifiable Verification statement, so they stay edits.

## Round 2 (body afcf63dd4dd5)

- backend (sonnet, 23k, 9 s): approve-with-changes; all resolved. Lows
  carried into implementation: Picture says "exit 1-3"; escape the
  document's `error` too; "verdict's detail" wording.
- lang:rust (sonnet, 25k, 10 s): approve; all resolved. Low carried: cap
  the raw line by `chars()` before escaping.
- tui (sonnet, 20k, 6 s): approve-with-changes; all resolved. Lows
  carried: cap the stdout fallback too; a malformed one-line document
  falls to the plain-text path.
- unix (sonnet, 19k, 9 s): approve; all resolved. Lows carried: cap
  before escaping, no Debug quotes; test a document `exit` that differs
  from the process exit.

## Codex (high effort)

- approve-with-changes. 1 medium, carried into implementation: the
  stderr-only caller test cannot detect swapped streams (the stdout
  fallback still finds `boom`); add a caller case with distinct documents
  on both streams, asserting the stderr message.
