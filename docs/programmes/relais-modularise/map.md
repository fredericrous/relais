+++
status = "approved"
approved = "2026-11-26"
lane = "factory"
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
- Rename window (t34): one window in seven steps, with `greenlift migrate` and
  hard-renamed data names; the outside readers accept both spellings first. The
  tickets are [pale-glen](pale-glen-greengate-and-greenbelay-read-both-names.md), [patchy-bridge](patchy-bridge-outside-tools-read-both-names.md), [super-bolt](super-bolt-relais-is-greenlift-in-the-tree.md),
  [urban-timber](urban-timber-repository-and-formula-move-to-greenlift.md), [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (hitl), [yellow-sail](yellow-sail-fleet-committed-names-follow-greenlift.md),
  [genial-violin](genial-violin-homelab-and-fabric-names-follow-greenlift.md) and [acid-garden](acid-garden-census-at-zero-and-old-reads-removed.md)
  ([t34](t34-chart-tool-rename-window.md)).
- Repository move (urban-timber, PR #1494, 2026-12-26): the repository is
  `greenharness/greenlift`, v0.126.2 was built from it, and the tap carries
  `Formula/greenlift.rb` (`greenlift` plus a copied `relais`). Filed from its
  answer: [sharp-hazel](sharp-hazel-consumers-repoint-uses-lines-to-greenharness-gre.md)
  (consumers' `uses:` lines) and [jazzy-copper](jazzy-copper-fabric-bump-script-follows-the-greenlift-crate-p.md)
  (fabric's bump script)
  ([urban-timber](urban-timber-repository-and-formula-move-to-greenlift.md)).

## Handoff

2026-12-29, drained again: nothing runs and nothing is ready.

- Done since the last drain: every ticket in raw-fabric's `blocked_by` is
  closed (direct-ibis, dotted-hare, deep-prism, humid-kite, nifty-inlet,
  urban-timber, hasty-alder, windy-kelp, solid-amulet), as are sharp-hazel,
  super-bolt, giant-apron, pale-glen and patchy-bridge. greenlift v0.129.0
  carries the migrate set-aside that raw-fabric's runbook relies on.
- Held, with reasons:
  - [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (hitl):
    the machine switch runs from a plain shell with every Claude Code session
    closed, and the trust grant is the person's to give. Its commands are in
    the ticket ("Checked on this machine, 2026-12-27"). First, two machine
    steps it waits on are already filed as open `afk` tickets in follow-ups:
    [weary-stork](../follow-ups/weary-stork-bring-live-chezmoi-checkout-to-main.md)
    and [nutmeg-vessel](../follow-ups/nutmeg-vessel-reconcile-dotfiles-source-with-live-machine-conf.md).
  - [yellow-sail](yellow-sail-fleet-committed-names-follow-greenlift.md),
    [genial-violin](genial-violin-homelab-and-fabric-names-follow-greenlift.md)
    and [jazzy-copper](jazzy-copper-fabric-bump-script-follows-the-greenlift-crate-p.md)
    wait on raw-fabric.
  - [acid-garden](acid-garden-census-at-zero-and-old-reads-removed.md) waits on
    yellow-sail and genial-violin.
- The merged raw-fabric worktree (`relais-raw-fabric`, clean) was removed.
- `status` stays "approved" (approved 2026-11-26) while those five tickets
  are open.

2026-12-20, drained: nothing runs and nothing is ready.

- Done: t33 (crate `greenlift-programme`), t36 (cli/programme split, PR #1253),
  t38 (clap mirror, PR #1128). t37's code landed in #1139 (four cycles broken;
  the check runs in the Makefile and CI).
- Closed 2026-12-24: [pale-glen](pale-glen-greengate-and-greenbelay-read-both-names.md)
  (PR #1351). Its leftover, greenbelay's owner records and `denyAgents` globs,
  is filed as [giant-apron](giant-apron-greenbelay-owner-records-and-denyagents-globs-mo.md),
  blocked by super-bolt.
- Held, with reasons:
  - [t37](t37-programme-children-cycles.md) is closed (2026-12-23): its
    `child-cycles-programme` line is in `greengate.conf`, trusted by
    [t39](t39-trust-child-cycles-programme-gate.md) (PR #1317).
  - [t35](t35-split-programme-crate-files.md) is closed (PR #1302): ten
    `greenlift-programme` files split, each at most 700 non-blank lines.
  - `status` stays "approved" (approved 2026-11-26) while the rename
    tickets are open.
- t34 is closed (2026-12-23); its eight rename tickets are filed.
- Next: the rename window starts (t37 is closed); chart the next file splits
  from a fresh count of production files over 700 non-blank lines.
- Held for the person:
  [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (hitl), the
  machine switch.
- Filed from t36: lint findings on the moved code (follow-ups
  [f289](../follow-ups/f289-lint-moved-programme-code.md)) and the stale
  detached live checkout (follow-ups
  [f291](../follow-ups/f291-live-checkout-detached-behind-main.md)).
- Decided by the person, 2026-12-10: test time is not a target of this
  programme.
- Outside tools read both names ([patchy-bridge](patchy-bridge-outside-tools-read-both-names.md)):
  the retro skill's `relais:` cause query stays relais-only (it reads
  `~/.local/state/relais` only); the Dockerfile pin and the `relais-actor-*`
  names stay for tickets E and G (decided-by: agent (ADR-0080)). The grh release, the skills release and pin
  bump, and `chezmoi apply` for the sweep tool are filed as
  [hasty-alder](hasty-alder-grh-releases-the-catalog-marker.md),
  [windy-kelp](windy-kelp-skills-release-and-grh-pin-bump.md) and
  [solid-amulet](solid-amulet-chezmoi-applies-the-sweep-tool.md), each ahead of
  [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (its `blocked_by`).
- Folded from [solid-amulet](solid-amulet-chezmoi-applies-the-sweep-tool.md)
  (PR #1349, merged 2026-12-24): the sweep tool and run-fork matcher are
  installed, and a full `chezmoi apply` was not run. Two machine-config leftovers
  are filed in follow-ups as [nutmeg-vessel](../follow-ups/nutmeg-vessel-reconcile-dotfiles-source-with-live-machine-conf.md)
  (reconcile the dotfiles source with live config) and
  [weary-stork](../follow-ups/weary-stork-bring-live-chezmoi-checkout-to-main.md)
  (bring the live chezmoi checkout to `main`). Both run before raw-fabric.
  Its `blocked_by` names only tickets on this map, so the order is held in
  those two tickets and here, not in raw-fabric's `blocked_by`.
- raw-fabric held again (2026-12-27): its runbook is checked on this machine. Filed
  from it, both in its `blocked_by`: [direct-ibis](direct-ibis-dotfiles-settings-template-picks-relais-or-green.md)
  (the dotfiles settings template still writes `relais hook`) and
  [deep-prism](deep-prism-find-what-writes-greenlift-state-before-the-migr.md)
  (something writes `~/.local/state/greenlift` before the migration).
- Folded from [direct-ibis](direct-ibis-dotfiles-settings-template-picks-relais-or-green.md)
  (PR #1591, merged 2026-12-29): fredericrous/dotfiles#87 makes the settings
  template pick relais or greenlift by the `lstat` test; `chezmoi apply` was not
  run. Filed from its answer: [dotted-hare](dotted-hare-raw-fabric-runbook-continues-past-install-exit-1.md)
  (raw-fabric's runbook must continue past `greenlift install`'s exit 13 on the
  unsorted live `settings.json`), now in raw-fabric's `blocked_by`, and follow-ups
  [sober-dish](../follow-ups/sober-dish-repair-red-main-gated-worker-budget-test-on-ubun.md)
  (red `main` since 7c497ec, a budgets test on ubuntu).
- windy-kelp is closed (PR #1355): skills 0.39.0 is released with #168, and grh
  0.16.21 pins it for both the skills tarball and `retro-weekly`.
- Folded from [fluent-coyote](fluent-coyote-this-machine-s-grh-upgrades-to-0-16-21-and-reins.md)
  (PR #1380, merged 2026-12-24): this machine runs grh 0.16.21, and its
  `sweep.py` and `retro-weekly` are the skills 0.39.0 copies, which read both
  names. raw-fabric no longer waits on it. Three locally edited files grh skips
  (`worktree-task/SKILL.md`, `tag-release/SKILL.md`, `browser-check.md`) are
  left to the skills repository's open follow-ups t37.
- Folded from [sharp-hazel](sharp-hazel-consumers-repoint-uses-lines-to-greenharness-gre.md)
  (greenharness/greenlift#1596, merged 2026-12-29): 12 consumer repositories call
  `greenharness/greenlift` at the same refs, and a census of 44 repositories finds
  no `uses:` line still naming `fredericrous/relais`. Filed from its answer:
  [bony-poppy](../follow-ups/bony-poppy-cluster-vision-t04-branch-still-names-the-old-re.md)
  (the unpushed cluster-vision branch's `main-tests` line) and
  [cedar-shore](../follow-ups/cedar-shore-greencrag-and-greentopo-first-release-runs-use-g.md)
  (the first `Release` of greencrag and greentopo runs the rerun through greenlift),
  and [tidal-mouse](../follow-ups/tidal-mouse-greenrack-and-dotfiles-live-checkouts-follow-mai.md)
  (the greenrack and dotfiles live checkouts, left on other branches).
  grh's `catalog.toml` names the old repository; it is reused under
  [yellow-sail](yellow-sail-fleet-committed-names-follow-greenlift.md) and filed nothing new.
- Folded from [deep-prism](deep-prism-find-what-writes-greenlift-state-before-the-migr.md)
  (greenharness/greenlift#1598, merged 2026-12-29): a starry-garden worktree
  build wrote the stray `~/.local/state/greenlift` (`drive --all --dry-run`,
  then `doctor`); `greenlift migrate` now sets such state aside as
  `greenlift.before-migrate[-n]` (decided-by: agent (ADR-0080)). Nothing moved
  on this machine. Filed from its answer: [humid-kite](humid-kite-a-release-carries-the-migrate-set-aside-and-raw.md)
  (a release carries #1598 and raw-fabric's runbook says so), now in
  raw-fabric's `blocked_by`, and five low follow-ups on `migrate`, listed under
  Out of scope.
- Folded from [humid-kite](humid-kite-a-release-carries-the-migrate-set-aside-and-raw.md)
  (greenharness/greenlift#1606 and #1610, merged 2026-12-29): greenlift v0.129.0
  (tag on `f1673c8`) carries #1598, its release run green with the brew job and
  the tap at 0.129.0; raw-fabric's runbook no longer moves
  `~/.local/state/greenlift` by hand and needs v0.129.0 or later. Nothing
  changed on this machine. Filed from its answer: [nifty-inlet](nifty-inlet-raw-fabric-drops-its-stale-direct-ibis-lines.md)
  (raw-fabric's point 1 and `held:` line still wait on direct-ibis, which has
  landed), now in raw-fabric's `blocked_by`.
- Folded from [nifty-inlet](nifty-inlet-raw-fabric-drops-its-stale-direct-ibis-lines.md)
  (greenharness/greenlift#1615, merged 2026-12-29): raw-fabric's runbook names
  direct-ibis only as landed, and its `held:` line waits on weary-stork and
  nutmeg-vessel alone. Nothing on this machine changed; no leftovers.
- Lessons: a slot-quiet host is not a quiet host; read the load, not only the
  slots. relais read fmt/clippy verdicts as absent on split runs; read the
  run's logs before deciding.

## Not yet specified

- File splits past t26 and t27: 45 files were over 700 production lines
  (2026-12-11). t31 (the seats split, `coordinator/seats.rs`, 909, filed from
  t23) has since split it, so it is no longer one of them. Chart
  the rest a few at a time, from a fresh count. The `programme` crate files
  are done ([t35](t35-split-programme-crate-files.md)); `cli/programme`
  is done ([t36](t36-split-cli-programme-files.md)).

## Out of scope

- Splitting relais into separate repositories before the workspace split
  proves the seams.
- Moving any state out of git.
- Putting admission's shared `dispatches`, `queue` and `runs` behind a store
  type. t30 left them in `admission/mod.rs`; this is past the crate split, so
  it is filed as [f102](../follow-ups/f102-dispatch-store-owns-dispatch-queue-runs.md).
- [Split the four waived functions t35 moved](../follow-ups/humble-pear-split-the-four-waived-functions-t35-moved.md): past the Destination, which names the largest file, not function length. The four functions carry `holds-until: 2027-03-31` waivers.
- [Add reasons to the herdr let _ = discards](../follow-ups/iron-branch-add-reasons-to-the-herdr-let-discards.md): past the Destination; ten discards moved unchanged, and reasons on them change no file size or build time.
- [Add a header to each split child file](../follow-ups/shy-desert-add-a-header-to-each-split-child-file.md): past the Destination; a low-severity documentation finding on the 22 child files.
- [Reconcile the dotfiles source with live machine config](../follow-ups/nutmeg-vessel-reconcile-dotfiles-source-with-live-machine-conf.md): past the Destination; dotfiles and this machine's live settings, not the relais crates.
- [Bring the live chezmoi checkout to main](../follow-ups/weary-stork-bring-live-chezmoi-checkout-to-main.md): past the Destination; the machine's chezmoi checkout, not the relais crates.
- [Hint for skipped marked files in grh install](../follow-ups/obtuse-cub-grh-install-hint-for-skipped-marked-files.md): past the Destination; a grh summary line, not the workspace split. grh has no follow-ups map, so the ticket sits in this one.
- Reconciling this machine's three locally edited skill files with skills 0.39.0: the skills repository's follow-ups t37 (reused, `tag-release` added); past the Destination, which names no skills content.
- retro-weekly install under a scratch `HOME` replaces the login session's launchd job: filed as `wet-gannet` in the skills repository's follow-ups map; past the Destination, which names no skills behaviour.
- [Repoint the cluster-vision t04 branch's main-tests line](../follow-ups/bony-poppy-cluster-vision-t04-branch-still-names-the-old-re.md): past the Destination; a cluster-vision CI line on another programme's unpushed branch, not the relais crates.
- [Confirm the first Release of greencrag and greentopo runs the rerun through greenlift](../follow-ups/cedar-shore-greencrag-and-greentopo-first-release-runs-use-g.md): past the Destination; the CI of two other repositories, not the relais crates.
- [Bring the greenrack and dotfiles live checkouts to main](../follow-ups/tidal-mouse-greenrack-and-dotfiles-live-checkouts-follow-mai.md): past the Destination; two other repositories' live checkouts, not the relais crates.
- [Migrate names why a stray ledger is refused](../follow-ups/pliant-cradle-migrate-names-why-a-stray-ledger-is-refused.md): past the Destination; a refusal message, not the workspace split.
- [Migrate revert prints one refusal for a held stray lock](../follow-ups/frank-mason-migrate-revert-prints-one-refusal-for-a-held-str.md): past the Destination; a refusal message, not the workspace split.
- [Migrate holds drive locks across the set-aside rename](../follow-ups/elated-bagel-migrate-holds-drive-locks-across-the-set-aside-r.md): past the Destination; a race in `migrate`, not the workspace split.
- [Tests for the migrate set-aside paths](../follow-ups/serene-statue-tests-for-the-migrate-set-aside-paths.md): past the Destination; test coverage of `migrate`, not the workspace split.
- [A feature file owns migrate and greenlift-ledger](../follow-ups/wiry-pirate-a-feature-file-owns-migrate-and-greenlift-ledger.md): past the Destination; feature-file ownership, not the workspace split.
