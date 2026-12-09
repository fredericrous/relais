# relais becomes a workspace of smaller crates, then is renamed once

## Destination

relais (today a workspace with one member, `crates/relais`) is a workspace
of several member crates with enforced boundaries. Each piece that is a
separate tool has its own name, chosen once, and the rename to the family
name happens once. Done when two targets, set at t01 from its baseline, are
met: the build time after a one-line edit, and the size of the largest file.

## Notes

- **Origin:** session of 2026-11-26. The rename to greenlift has been on hold
  since 2026-11-17 ("let's wait for relais"). The person asked whether relais
  does too many things before it is renamed, so each piece is named once.
- **Size:** 229,504 lines in one crate (`crates/relais`). The `mod.rs` files
  of `verify` (7.2k), `admission` (6.4k), `coordinator` (5.3k) and `report`
  (5.1k) are the largest, and include inline tests until t01 counts them
  apart.
- **Module groups seen from the layout:** routing and learning (`route`,
  `router`, `learn`, `money`, `native_pricing`); execution (`runner`,
  `workspace`, `adapter`, `backend`, `native`); verification (`verify`,
  `holdout`, `acceptance`, `contract`); host scheduling (`admission`,
  `coordinator`, `procs`, which overlaps greengate's slot queue, ADR-0014);
  the programme module (`programme`, `cli/programme.rs`); the plugin side
  (`hook`, `install`, `doctor`); state (`ledger`, `storage_full`, `report`).
- **Baseline to record when charting t01:** the build time after a one-line
  edit, and the largest file's line count.
- **Name:** the family name is greenlift (ADR-0076, `harness.bundle-names`).
  A memory note that says greenguide is wrong: decisions#174 rejected it.
- **Whether the tool rename and the vocabulary migration of
  `epic-vocabulary` ship in one window is open.** t04 asks it. `blocked_by`
  cannot name another programme, so t04 reads that programme's t01 answer by
  hand.
- **Governing decisions:** resolve before deciding a ticket:
  `harness.bundle-names` (ADR-0076), `harness.tool-boundaries` (head: decisions ADR-0075),
  `work.programme-map` (ADR-0084).
- **Neighbouring programmes:** relais `docs/programmes/epic-vocabulary`
  (the word programme becomes epic), `homelab-offload` and `phase8-learner`
  touch the same crate.
- **Cost:** t01 and t03 are read-only research, through relais `inspect` or
  an Explore agent.

## Decisions so far

- Git is the source of truth and activity-vision projects it (decided in
  `epic-vocabulary`).
- "Epic" and "story" are the new words for programme and ticket (decided in
  `epic-vocabulary`).
- Baseline and coupling map: a one-line edit rebuilds in 23–29 s, the largest
  production file is `verify/mod.rs`, and `ids`, `lifecycle`, `policy` and
  `money` are the lowest layer ([t01](t01-coupling-map.md)).
- Host scheduling is not a deletion: relais already uses greengate's slot
  queue, and only about 105 lines overlap (a wait loop that needs a cancel
  seam in `wait_in_line`, and `load_average`), so `admission`, `coordinator`
  and `procs` stay relais's own and t02 weighs them as a crate
  ([t03](t03-slot-overlap.md)).
- Crates and order: the production module graph has no cycle (only rustdoc
  links close one), so eight crates are cut bottom-up (`core`, `policy`,
  `admission`, `ledger`, `routing`, `verify`, `report`, then `programme`
  after the epic-vocabulary rename), the rest staying in the binary. No crate
  becomes its own tool; the stories wait for t04's names. Targets: a one-line
  edit in `verify/` or `runner/` rebuilds in ≤ 10 s, and no production file
  exceeds 700 non-blank lines (56 files do today)
  ([t02](t02-seams.md)).
- Wait loop: relais waits for a host slot through greengate's one loop,
  `greenharness-slots` 5.5's `wait_in_line_paced`, where the caller owns the
  pause between polls. `load_average` gives way to `load1`. About 12
  production lines net came out: one loop, little code saved
  ([t05](t05-wait-loop-cancel-seam.md)).
- Split stories charted 2026-11-30: [t08](t08-crate-core.md) `core`,
  [t09](t09-crate-policy.md) `policy`, [t10](t10-adr-0014-cap-amendment.md)
  and [t11](t11-heavy-local-cap-removed.md) then [t12](t12-unsafe-slot-dir-loud.md)
  for the cap, then `admission` [t13](t13-crate-admission.md), `ledger`
  [t14](t14-crate-ledger.md), `routing` [t15](t15-crate-routing.md),
  `verify` [t16](t16-crate-verify.md), `report` [t17](t17-crate-report.md).
  The `programme` crate (row 8) and the file splits are not yet tickets.
- Names and window (t04): crates are `greenlift-*`, named once at their cut;
  the tool rename ships in one window with epic-vocabulary's migration, after
  its t01. `greenguide` stays rejected (brand clash)
  ([t04](t04-names.md)).
- Slots off (t06): the `HeavyLocal` count cap is removed and slots off means
  no queue, as in greengate; this amends ADR-0014 lines 77-78 and lands
  before the `admission` cut. The unsafe-slot-directory case needs a loud
  failure ([t06](t06-slots-off-meaning.md)).
- Pre-cut cleanup done (t02 row 0, #664): `git_command` lives in `git`, and
  the upward rustdoc links are plain code spans. Quiet-host rebuild baseline:
  about 19 s for a one-line edit (17.8-21.1 s), against the 10 s target.
- Core cut (t08): `greenlift-core` holds 19 modules and `test_support`; it
  adds the second workspace member, a `testing` feature for cross-crate test
  helpers, and a gate that scans both crates. One commit for the move and the
  repoint (deviation, recorded). Rebuild not re-measured on a quiet host yet
  ([t08](t08-crate-core.md), [t18](t18-quiet-rebuild-remeasure.md)).
- Policy cut (t09): `greenlift-policy` holds `policy`, `catalog`, `outcome`,
  `tooling` and `backend` on top of core, with four items widened to `pub`
  and no shim; the gate scans three roots and parses every member manifest.
  The rebuild was measured on a saturated host only ([t09](t09-crate-policy.md)).
- Slot-wait week (t07): keep t05's loop. Over the 7 days before and after
  v0.94.0, stalled waits went from 23 runs to 9 and unreadable waits stayed
  at 0. "A host slot could not be locked" also stayed at 0, over 112 and 127
  runs. These counts come from the run events, because the `/tmp`
  `waits.jsonl` journal for those weeks was lost
  ([t07](t07-slot-wait-week-count.md)).

## Handoff

2026-11-30, boundary: t11 and t12 merged; t13 is next.

- Done: t11 (relais#678, merge 564e94fa). The `HeavyLocal` count cap is gone;
  the request stays. The candidate changed `Cargo.lock` only for the
  greenlift-policy 0.98.0 refresh, which needed the person's sign-off because
  it is a verification input. The coordinator test kept `HeavyLocal`; the
  host-slots-off heavy test now asserts both runs start with no wait. ADR-0021's
  two history lines were updated in greengate (greenharness/greengate#587,
  merge 5933a3d2).
- Done: t12 (relais#679, merge 07d8591eb). An involuntary slot off is loud: a
  stderr line and a `host_slots_off` event on the run, and a doctor finding. A
  deliberate `0` stays silent. The ticket's Resolution records report-not-refuse.
- Live state: none in flight. Relais's plugin test suite times out at 5000 ms
  under host load (1-minute load above about 12); two verify runs of t12 failed
  for that reason, not on the candidate's code. The timeout decision belongs to
  the plugin test owner.
- Next, in order: t13 (`greenlift-admission` cut, blocked_by t09 and t11, both
  now done), then t14 to t17 in t02's order.
- Lessons: a green-check poll must treat an empty `gh pr checks` as "not yet",
  and its grep must match `pending` as a word, not `\t`. `amont land` runs
  alone in its command, or after one `cd <dir> &&`; a foreground land that a
  tool timeout cuts off is left half-done, so use `--detach` and `--wait`.
- Accepted gaps: t12's feedback record is not filed with relais; no
  `mcp__relais__feedback` yet.

## Not yet specified

- The `programme` crate (t02 row 8): after epic-vocabulary's rename lands,
  named for the new word (t04), one story then.
- The tool rename window (t04): the binary, plugin, `relais.toml` key and
  `mcp__relais__*` ids move once, with epic-vocabulary's migration, after
  its t01. The baseline re-measure and the pre-cut cleanup
  (rustdoc links, `git_command`) are done.
- File-split stories for the 56 production files over 700 lines, each after
  the crate it sits in is cut; t01's job sections for `verify`, `admission`,
  `coordinator` and `report` are where the four largest start. Whether a
  check enforces the 700-line ceiling (a ratchet over the files still above
  it) is open.

## Out of scope

- Splitting relais into separate repositories before the workspace split
  proves the seams.
- Moving any state out of git.
