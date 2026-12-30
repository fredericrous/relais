# Reviews: Feature files own the lease fence

Round 1 (body 3c970868fadf), all on sonnet:

- **backend** approve-with-changes (66k, 115 s). High: the guard runs no earlier than main, and the cargo-test scope lacks the feature files. Medium: a renamed file passes; fence Rules broader than the code. Low: merge the phases. Accepted, except the scope edit.
- **lang:rust** approve-with-changes (36k, 50 s). High: a stripped symbol lets another feature own a row. Medium: the stale-symbol failure is not exercised. Both accepted. Medium: the cargo-test scope. Rejected: the full-id stamp runs the suite on any tree, and the edit needs a trust grant per machine.
- **tui** approve-with-changes (19k, 20 s). Low: one failure with one line per problem. Accepted.
- **unix** approve-with-changes (37k, 37 s). Low: the same. Accepted.

Round 2 (body 944095874c1a), all on sonnet:

- **backend** approve (32k, 38 s): all four resolved.
- **lang:rust** approve-with-changes (28k, 37 s): all resolved. Low, new: the parser must accept CRLF, as `features/` may have on a Windows checkout. Carried into implementation.
- **tui** approve (13k, 5 s). **unix** approve (15k, 10 s).

Final review, **codex** approve-with-changes. Low: the two new Scenarios need their `After` entries. Carried into implementation.
