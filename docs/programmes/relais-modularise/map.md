+++
status = "approved"
approved = "2026-11-26"
pause = { reason = "t34, t35 and t36 ended on a network error and their event runs cannot relaunch them (follow-ups f210); held until f210 lands", until = "relais:follow-ups/f210-event-run-cannot-relaunch" }
+++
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
- **The tool rename ships alone.** `epic-vocabulary`'s t01 closed on
  2026-12-16 with no vocabulary rename, so t04's one window holds the tool
  rename only.
- **Governing decisions:** resolve before deciding a ticket:
  `harness.bundle-names` (ADR-0076), `harness.tool-boundaries` (head: decisions ADR-0075),
  `work.programme-map` (ADR-0084).
- **Neighbouring programmes:** relais `docs/programmes/epic-vocabulary`
  (the activity-vision projection; no word renames), `homelab-offload` and `phase8-learner`
  touch the same crate.
- **Cost:** t01 and t03 are read-only research, through relais `inspect` or
  an Explore agent.

## Decisions so far

- Git is the source of truth and activity-vision projects it (decided in
  `epic-vocabulary`).
- "Programme" and "ticket" stay: `epic-vocabulary`'s t01 withdrew "epic" and
  "story" (the person, 2026-12-16). The `programme` crate is
  `greenlift-programme` ([t33](t33-crate-programme.md)), and the tool rename
  window is charted alone ([t34](t34-chart-tool-rename-window.md)).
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
  ([t02](t02-seams.md)). The rebuild target moved to ≤ 12 s on 2026-12-13,
  the person's call after `debug = 0` measured 10.6 s and 11.8 s
  ([t25](t25-dev-profile-no-debuginfo.md)).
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

- Size check (decisions ADR-0089, `code.size-signals`): the fleet already
  has a warn-only count ratchet at 1000 non-blank production lines, read by
  greenspotter's `size` check with `holds-until:` waivers. No relais-only
  700-line check is added; 700 stays this programme's own target, checked
  by each split ticket.
- cli/programme split (t36, PR #1253, 2026-12-20): every production file
  under `cli/programme` is at most 700 non-blank lines (`launch.rs` exactly
  700), by move-only cuts into 23 new children with visibility widened only
  as far as sibling calls need; help and runtime output byte-identical. Filed
  from its answer: lint findings on the moved code (follow-ups
  [f289](../follow-ups/f289-lint-moved-programme-code.md)) and the stale
  detached live checkout (follow-ups
  [f291](../follow-ups/f291-live-checkout-detached-behind-main.md))
  ([t36](t36-split-cli-programme-files.md)).

## Handoff

2026-12-19, drained: nothing runs and nothing is ready. The four open tickets
are t34 to t37; each launched session on 2026-12-17 ended with an error and no
DONE or HELD line, so none did any work.

- Since this handoff (fold, 2026-12-20): t36 closed by PR #1253, so the t36
  entries below (open, re-arm, next) no longer apply.
- Done since the last handoff: t38 closed: PR #1128 (clap mirror in the CLI)
  merged on 2026-12-19, so `greenlift-programme` no longer depends on `clap`.
  Its Windows failure came from `reclaim.rs` on main, fixed by 87bccd2f2
  (`fix(programme): reclaim builds off unix`). t37's code landed in #1139
  (b8ff39003, the four cycles broken and the gate script wired into the
  Makefile and CI); its plan is `done`.
- Open, not ready: [t34](t34-chart-tool-rename-window.md) (chart the tool
  rename window), [t35](t35-split-programme-crate-files.md) and
  [t36](t36-split-cli-programme-files.md) (files over 700 lines). All are
  blocked by t33, which is closed. [t37](t37-programme-children-cycles.md)
  stays open until its Resolution: `child-cycles-programme` is not yet in
  `greengate.conf`, and that waits for the person's `greengate trust`.
- Held, with reasons: `status` stays "approved" (approved 2026-11-26), since
  t34 to t37 are open. The `pause` in the front matter names f210, which is
  closed now; nothing here clears it.
- The person's steps:
  - Check that main's CI is green after 87bccd2f2 and b8ff39003 (main's runs
    for 0050e6174 were still in progress when this handoff was written).
  - Re-arm t34 to t36 with `relais programme rearm`.
  - Run `greengate trust` for t37's `child-cycles-programme` gate, then let its
    Resolution land.
  - Decide whether the front-matter `pause` (f210) still holds or is cleared.
- Next, in order: [t34](t34-chart-tool-rename-window.md), with t35 and t36
  ready beside it, and t37 once its gate is trusted; then chart the next file splits
  from a fresh count of production files over 700 non-blank lines (45 on
  2026-12-11, before t31; `cli/mod.rs` at 1438 is the largest free to
  split).
- Decided by the person, 2026-12-10: test time is not a target of this
  programme.
- Lessons: a slot-quiet host is not a quiet host; read the load, not only the
  slots. relais read fmt/clippy verdicts as absent on split runs; read the
  run's logs before deciding.

## Not yet specified

- The tool rename itself: the binary, plugin, `relais.toml` key and
  `mcp__relais__*` ids move once, in the window t34 charts. Its tickets are
  written from t34's Resolution.
- File splits past t26 and t27: 45 files were over 700 production lines
  (2026-12-11). t31 (the seats split, `coordinator/seats.rs`, 909, filed from
  t23) has since split it, so it is no longer one of them. Chart
  the rest a few at a time, from a fresh count. The `programme` crate files
  are charted ([t35](t35-split-programme-crate-files.md)); `cli/programme`
  is done ([t36](t36-split-cli-programme-files.md)).

## Out of scope

- Splitting relais into separate repositories before the workspace split
  proves the seams.
- Moving any state out of git.
- Putting admission's shared `dispatches`, `queue` and `runs` behind a store
  type. t30 left them in `admission/mod.rs`; this is past the crate split, so
  it is filed as [f102](../follow-ups/f102-dispatch-store-owns-dispatch-queue-runs.md).
