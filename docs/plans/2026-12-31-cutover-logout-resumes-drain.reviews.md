## Full reviews (reference)

Round 1 (body ef17eda7c8ab), all approve-with-changes:

- backend (40k tokens, 42 s): unbounded repeats; thaw can end the job;
  `doctor` uncovered; retry spans `clear`/`migrate`; weak checks; tui reason.
- lang:python (55k, 43 s): unbounded repeats and `KeyError`; `doctor`;
  handler unstated; stubbed tests prove nothing.
- tui (32k, 50 s): `doctor`; no wall in `stop`; log lines unstated.
- unix (28k, 47 s): wall and `cancel` in the retry; `doctor`.

Round 2 (body 4ecb5ecb574c): all round-1 findings resolved. Carried into
implementation:

- backend#1, lang:python#2: test that a kill in `clear`/`migrate` reverts and
  `cancel` is honoured in the retry.
- backend#2, lang:python#1: Phase 1 includes the earlier deadline,
  `heed_cancel`/`check_wall` and a guarded thaw, also at each drain poll.
- tui#1: log `interrupted: <error>` only.
- unix: approve (29k, 21 s).

Codex, approve-with-changes, both carried: keep ordinary exit statuses
(`doctor` non-zero, `dry_run` 3, exit 143 stays `Failed`); test the order
"command dies first, job signal during the retry wait".
