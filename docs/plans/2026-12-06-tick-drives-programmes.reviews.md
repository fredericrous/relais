# Full reviews: the tick drives programmes

Round 1 and 2: backend, lang:rust, tui, unix, all approve-with-changes (sonnet). Final backend re-run: approve-with-changes.

Carried into implementation (not edited into the body after round 2): a rolling 24 h run count stored in `events.json`; at-least-once `ticket_held` with the event key in the line; fetch cost of N maps a minute measured in the live proof; a last-pass liveness check from `pass.log`; phases 1 and 2 may ship as one PR; the picture names `launch --detach`.
