# Reviews: an unchanged inspect run skips checks nobody reads

## Round 1 (sonnet)

- backend, approve-with-changes (65k tokens, 90 s): keep the acceptance gaps on the skip and derive no amont gap; state the changed verdict on a proven base; three more test rows. All applied.
- lang:rust, approve-with-changes (65k, 104 s): keep a tree for amont's inventory (rejected: no gate ran, so it qualifies nothing); the host-slot test proved nothing (row dropped); read the effective acceptance (applied); two points moot after the redesign.
- tui, approve-with-changes (42k, 48 s): a stderr note on acceptance (rejected: the run view shows the decision, the receipt the note); a timeline case (not needed: the existing `decision` event); a ledger read error (moot).
- unix, approve-with-changes (52k, 63 s): blocking, the report must be in the `done` line's `detail`. Applied.

## Round 2 (sonnet)

- backend approve (55k, 54 s), lang:rust approve (54k, 65 s), tui approve (30k, 30 s), unix approve (28k, 28 s).
- Carried: assert that a `change` out of budget names no report (lang:rust); an inspection's last line should not speak of a patch (tui).

Codex was tried and refused: usage limit until 2026-12-26 23:38.
