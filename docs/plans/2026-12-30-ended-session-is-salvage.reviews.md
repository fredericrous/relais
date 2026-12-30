# Full reviews: an ended session's ticket is salvage

Round 1 (body 1b741dd617e4), all approve-with-changes:

- backend (90k, 136 s): blockers unchecked on the released path; the count must
  include this record; journal the salvage; leftovers of a crashed second
  session; missing tests; picture. Accepted.
- lang:rust (91k, 133 s): release not persisted; `ReasonClass::of` stops at the
  first match; missing tests; "previous session" undefined; failed branch
  listing. Accepted.
- tui (41k, 46 s): outcome after free text; the skill's sentence. Accepted.
- unix (48k, 31 s): an empty result file; hold and release in one write; a
  signalled session. Accepted. An unreadable listing should wait: rejected, it
  would park the ticket for as long as the listing fails.

Round 2 (body 16414b2972ea): backend, tui and unix approve; lang:rust
approve-with-changes, 1 low (date of the release; void, no release is stored).

Codex: approve-with-changes, 1 high: a stored release outlives a later merge or
blocker. Applied: the pass decides again each time. backend on the final body
(a9ccb1086314, 55k, 88 s): approve-with-changes, 1 low (three more checks),
carried into implementation.
