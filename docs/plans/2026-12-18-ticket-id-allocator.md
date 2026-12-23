---
status: done
plan-id: p-01MA54D2KF12BSY4PBBCY53Q9W
branch: feat/ticket-id-allocator
repos: [relais, decisions, skills]
adrs: []
---
# Ticket ids that cannot collide: word-pair ids held by a forge ref

## Review panel

📄 Full reviews: [2026-12-18-ticket-id-allocator.reviews.md](2026-12-18-ticket-id-allocator.reviews.md)
👉 **Decide:** none. Approve if a forge ref per word pair is an acceptable dependency: offline filing goes to the inbox.
📍 relais, decisions, skills · 6 phases · 4 PRs · next: Phase 0 probe (GitHub and Forgejo). Panel: backend, rust, architect, po, tui, unix, platform (sonnet-5-5), codex (gpt).
**Changed by review:** enforcement is a last PR after the release, plugin refresh and skills text; race-loser redraw, non-interactive push; Codex: unknown stems rejected, PR-safe rename, plan `ticket:` keys rewritten.
**Verdicts:** 8 approve-with-changes; 15 carried (Phase 1 gains the Behaviour tests: unknown pair exits 24, `custom-ticket.md`, `branch_plan`; two-nonce probe); remove 0 of 2 (expiry kept: brief).

## Picture

One create-only push per id; CI matches each new ticket to its ref.

```
 session (any node)                 forge (origin)
 ──────────────────                 ──────────────
 relais programme new-ticket follow-ups --name "…"
   draw amber-otter ─create-only─▶  refs/programmes/ids/
        ▲  lease reject ◀─────────    follow-ups/amber-otter
        └─ redraw                     (one per id, never deleted)
        (other reject → exit 1; no connection → exit 23)
   write docs/programmes/follow-ups/amber-otter-<name>.md
   print amber-otter <path>
                                    PR ─ CI fetches refs/programmes/ids/*
                                    check: new ticket ⇔ its ref's stem
 relais programme claim follow-ups amber-otter  → the one stem
```

The session draws two words and asks the forge to create their ref.
The forge accepts one create per id, so a clash redraws. CI then refuses
any new ticket whose stem is not the one its ref records.

## Context

Sessions file a ticket by looking at `docs/programmes/<slug>/` on their own checkout
and taking the next free number. Parallel sessions see the same tree and pick the same id.

Evidence, re-read 2026-12-18:
- #1177 and #1168 both filed f217 to f220. #1177 merged. #1168 is still open and collides
  with main and with #1127.
- The merge race is real. #1181's `programmes (ticket ids are unique)` check passed at 17:27.
  #1177 merged at 17:49, and #1181 merged at 17:53 on that stale result. Main then held
  two f221 tickets until #1186 renumbered one.
  f161's Resolution ("a PR's checkout is its merge with main, so the second fold goes red")
  is true only when the second PR's CI runs after the first merges. `main` has no branch
  protection and no "up to date" requirement, so nothing re-runs it.
- Main is clean today: `relais programme check` on every map of `origin/main` reports no
  duplicate. #1179, #1180, #1182, #1183 and #1184 were red only on the f221 that #1186
  removed. A re-run of their checks clears them, and their own tickets do not collide.
- #894 (f95) still collides with main's f95.

The number is not part of the corpus. `work.programme-map-layout` says only that a ticket
file is "named by its id" (the stem), and that "human-facing text names a ticket by its
name, not its id". Every key in relais and greenbelay (claims, bumps, owner records, the
board, `prog/<slug>/<id>`) already treats the stem as an opaque string. The one parser of
the `<letters><digits>` shape is `id_prefix` / `duplicate_ids`
(`crates/greenlift-programme/src/programme/analysis.rs:338-465`). The one text that tells a
session to "take the highest number + 1" is worktree-task's filing step
(`skills/parts/workflow/skills/worktree-task/SKILL.md`, around line 852). The fold brief
(`drive.rs:869-891` `LEFTOVERS_RULE`) and the programme skill give no numbering rule, so
each fold makes one up.

Intended outcome: one verb hands out every new ticket id. The id is two short words, such
as `amber-otter`, and every ticket command accepts those two words alone (the person asked
for ids they can type). The id cannot be handed out twice, on one machine or on several. A
duplicate cannot reach main even when two PRs each pass alone.

## Corpus check

- `work.programme-map` (ADR-0105): active. It says nothing about how ids are formed.
- `work.programme-map-layout`: a rule (ADR-0051, marked partially superseded), not a
  decision key; `greentopo resolve` gives `unknown`. It is compatible with a word-pair id.
- No `contradiction` verdict. One stale text to raise, not a contradiction: the rule still
  lists front matter as `status`, `approved` only and says no ticket carries `due`. ADR-0105
  has since added `pause` and `due`. The decisions refresh below fixes that text as well.
- **Where it is decided (the person chose, 2026-12-18): a fleet ADR in `decisions`.** It
  amends `work.programme-map`: a ticket id comes only from `relais programme new-ticket`, as
  a forge-held word pair. relais records no key of its own. A relais-only record would decide
  a slot that the fleet decision owns, which relais's `.adr.yaml` calls a contradiction.

## Mechanism (decided, with the comparison)

| | Unique across nodes | Unique vs unmerged work | Offline | Closes merge race | Cost |
|---|---|---|---|---|---|
| a. lock in relais state dir | no (one machine) | only local | works | no | agents-many-nodes breaks it |
| b. forge-held reservation (ref) | yes, atomic create | yes | fails | yes, if CI checks the ref | needs the forge |
| c. ids that cannot collide (random words) | probabilistic | probabilistic | works | probabilistic | cannot *prove* free; no record to check "never allocated" |
| d. provisional id, final at merge | yes | yes | works | yes | every `blocked_by`, branch and claim is rewritten at merge; the tick, claims and the board key on the stem, so a moving id breaks them all |

**Chosen: c + b.** The id is a random word pair, `<adjective>-<noun>`. Its reservation is an
atomic forge ref, `refs/programmes/ids/<slug>/<id>`.
- The words give the person a short id they can type and say. They also make a clash rare,
  so the create almost never retries.
- **The create.** The verb runs
  `git push --porcelain --force-with-lease=refs/programmes/ids/<slug>/<id>: origin <commit>:refs/programmes/ids/<slug>/<id>`.
  The empty expected value means "create only".
  - The verb parses the porcelain per-ref status line, with `LC_ALL=C`. Only "stale info", "already exists", "failed to update ref" or "cannot lock ref" (the server-side race loser) mean the id is taken, and only then does it redraw.
  - Any other reject (a hook refusal, auth, a protected namespace) exits 1 with git's reason
    and is never redrawn. The push runs with `GIT_TERMINAL_PROMPT=0`, ssh `BatchMode=yes`, `LC_ALL=C` and a connect timeout, so it never prompts or hangs when stdin is not a TTY. A nonzero exit with no per-ref status line is a connection failure and exits 23.
  - Two sessions on any nodes cannot both win: the forge applies one create and rejects the
    other. No lock and no host-specific API is needed.
- **The record.** The ref points to a parentless commit with an empty tree. Its message
  records the map slug, the full ticket stem, the name, the session id, the date and a random
  nonce. Without the nonce, two identical commits would make the second push "up to date",
  which git reports as success.
- **Unreachable forge: fails closed.** The verb exits 23 (a new `ForgeUnreachable`
  outcome; 6 is Interrupted) and prints no id. Its stderr gives the cause (git's reason or "cannot reach origin") and the literal inbox command with the name filled in, so the person can paste it. The inbox is already the durable queue that the next boundary files from, so nothing
  is lost and no id is ever unproven.

**Expiry and no reuse (behaviour 3):** a ref is never deleted.
- A reservation counts as **expired** when it is 7 days old and its stem is on neither
  `origin/main` nor any remote branch. `relais programme ids <slug>` lists it as expired.
- Its id is never handed out again, because the ref still exists and the create is refused.
  Then the verb draws new words.
- A ref is a few hundred bytes. With 500 x 500 = 250,000 pairs per slug, a draw collides with probability n/250,000 (0.4% at n=1,000). CI fetches only the `refs/programmes/ids/&lt;slug&gt;/*` of the slugs the PR touches, so the ref advertisement does not grow with every map.

**Merge race (behaviour 4): made unreachable, not re-checked at merge.**
- `relais programme check --with-ref origin/main` (CI) requires each ticket added since the
  merge-base to be either word-shaped with a ref whose recorded stem equals the file's stem,
  or (legacy) already on `origin/main`.
- Exactly one ref exists per id, and it names exactly one stem. So two different ticket files
  can never both pass with the same id, each alone or together. Any PR that carries the
  second file fails on its own.
- The ref binds the whole stem, not only the pair, so even a hand-copied pair cannot reach main.
  A name change goes through `rename-ticket`. A file renamed by hand fails the check.
- This holds while every merge waits for a green `programmes` job. merge-when-green and
  `greengate ship` wait for all checks today, but `main` has no required checks. Making
  the job required is in the CI follow-up ticket.
- A new numbered ticket (`f224-…`) added after the cutover fails too: "never allocated; file
  it with `relais programme new-ticket`" (behaviour 6). There is no grace window keyed on a
  branch's date, because one would reopen the race.
- Legacy numbered tickets already on main stay valid and keep the existing duplicate check.
  The two kinds cannot clash: a word id never matches `<letters><digits>`.

**Renaming:** a ticket is never re-pointed. `rename-ticket` allocates a fresh id with its own
ref, and the old ref stays as an expired tombstone. No force push exists anywhere.

**Fleet scope.**
- The verbs work in any repository with a remote: `--remote`, then `RELAIS_REMOTE`, then `origin`.
- The CI check that closes the merge race lands in relais only. Other repositories'
  `follow-ups` maps (decisions, homelab on Forgejo, duro-app and others) get the allocator but
  keep their merge race until their CI runs the same check.
- Phase 0 probes the create-only push on Forgejo through mTLS as well. If it fails, the
  filing text is scoped to GitHub repositories, and the other repositories' CI goes in a
  follow-up ticket.

## Behaviour

1. **`relais programme new-ticket <slug> --name "<name>" [--type task|…] [--mode afk|…] [--due YYYY-MM-DD] [--blocked-by <id>…] [--dir <repo>]`**
   - It draws a pair and makes the create, redrawing only on a taken id (at most 20 tries,
     then exit 1).
   - It writes `docs/programmes/<slug>/<id>-<name-slug>.md`, with the front matter, the `# `
     name and an empty `## Question` for the caller to fill.
   - It writes the file by temp file plus rename right after the push. On SIGINT or SIGTERM
     it finishes the file, then exits 130 or 143 (`Sigint`, `Sigterm`) and prints
     `relais: interrupted; reserved <pair>: <path>` on stderr, so no reservation is silent.
   - Its stdout carries only `<id>\t<path>`. Redraw notices and diagnostics go to stderr,
     ending with one line `new-ticket slug=<slug> tries=<n> outcome=<ok|refused|unreachable>`
     (this is where the exit-23 rate is counted).
   - Exit codes: 0; 1 a push refused for another reason; 2 usage; 8 (`NeedsDecision`, as
     `claim` uses it) the map is `proposed`, `abandoned` or `done`; 23 forge unreachable
     (nothing written). 23 is a new `ForgeUnreachable` variant in `outcome.rs`.
2. **Two-word resolution.** Every programme verb that takes a ticket id (`claim`, `release`,
   `launch`, `wait`, `follow`, `session`, `rename-ticket`, `--blocked-by`) accepts either the
   full stem or the bare `<adjective>-<noun>`.
   - The bare pair resolves to the one ticket file whose stem starts with `<pair>-`, or equals
     it. The ref makes that file unique on main.
   - Zero matches exits with a new `NoSuchTicket` outcome (24, not usage 2):
     "no ticket <pair> in <slug>; list them with: relais programme ids <slug>". More than one
     match (only possible from a hand-made file) exits 24 too and prints each stem on its
     own line.
   - `blocked_by` written by `new-ticket` stores the full stem, so readers are unchanged.
   - One resolver function in `load.rs` is used by every verb.
3. **`relais programme rename-ticket <slug> <stem|pair> [--name "<new name>"]`** (repair).
   - It allocates a new id and `git mv`s the file.
   - It rewrites every `blocked_by` entry naming the old stem in the map's tickets, the
     old stem's mentions in `map.md`, and exact matching `ticket:` keys in `docs/plans`
     in the current checkout. The branch migration recipe requires the rewritten plan
     to be committed on the new programme branch; plans in other checkouts are reported
     for explicit migration. Add a regression test that commits the repaired plan on
     `prog/<slug>/<new-stem>` and verifies `branch_plan` returns `Named` for the new key.
   - It prints the old and the new stem and a migration recipe when a
     `prog/<slug>/<old-stem>` branch exists. GitHub closes an open PR when its head branch
     is renamed; do not describe the rename API as preserving that PR. For an open PR,
     the recipe creates the new branch and a replacement PR, links the two PRs, and only
     then closes the old PR and removes its branch. Fill in the remote and branch names
     and state the effects explicitly. The verb itself never changes remote branches or
     PRs. Verify this migration in the follow-up that repairs existing PRs.
4. **`relais programme ids <slug>`**: every reserved id, with its stem, date, session and state
   (`on main`, `on branch <b>`, `reserved`, `expired`). It is read-only. It prints one TSV line
   per id with no colour (the state is always a word), a header only on a TTY, `-z` for NUL
   records and `--json` for the full record. EPIPE exits quietly. Exit 23 when the forge
   cannot be read.
5. **`relais programme check`** (behaviour 6):
   - It still reports a duplicate among legacy ids, with both paths.
   - It adds `id <id> was never allocated` for a word id with no ref, or a ref naming another
     stem. When a ref exists, the message carries both stems. With `--with-ref`, every new
     ticket not already on the comparison ref must have a matching reservation: stems that
     match neither the numbered format nor the word lists fail with the same diagnostic.
     Recognition must never silently exempt an addition. Add a fixture containing a valid
     ticket named `custom-ticket.md` whose words are outside the lists; after enforcement,
     both the checker and `scripts/check-programmes.sh` must reject it.
   - With `--with-ref`, it adds `numbered id <id> added after the allocator; rename it with
     relais programme rename-ticket` for a numbered ticket added since the merge-base.
   - Its default fetch also fetches `+refs/programmes/ids/*:refs/programmes/ids/*`, so the local check
     that worktree-task runs sees the refs.
   - Without the refs fetched (`--no-fetch`, offline), the ref checks print `unverified: id refs not fetched; run git fetch origin '+refs/programmes/ids/*:refs/programmes/ids/*'` once on stderr. They are never reported as passing. Locally this exits 0 with that warning. With `--with-ref` it exits 23 only once PR 4 turns enforcement on; before that it warns and exits 0.
   - Every check message names the file path and the exact command, with slug and stem filled in.
6. **CI** (its own last PR, merged only after the relais release, the plugin refresh and the worktree-task text are live; until then the ref checks warn as `unverified`): the `programmes` job checks out with `fetch-depth: 0` (it uses depth 1 today, so
   no merge-base exists), fetches the refs and runs `scripts/check-programmes.sh` with
   `--with-ref origin/main`. The script also fails on the two new messages.
7. **Words**: about 500 adjectives and 500 nouns, 3 to 6 letters, lowercase a–z.
   - The lists leave out homophones, near-duplicates (`colour`/`color`) and offensive words.
   - They are embedded in `crates/greenlift-programme/src/programme/words.rs`. The lists only
     grow, so a recorded id always stays parseable.
   - A word id is recognised when the stem's first two segments are in the lists, in that
     order.
8. **Filing text**:
   - The programme skill (`claude-plugin/skills/programme/SKILL.md`: ticket format,
     leftovers), the fold brief (`drive.rs` `LEFTOVERS_RULE`) and worktree-task's filing step
     all say "run `relais programme new-ticket`". Each says that an exit 23 sends the line back
     to the inbox.
   - The "highest number + 1" text is removed.
   - greenbelay's `WHERE_TO_FILE` hint should also name `relais programme new-ticket`. That is
     done in greenbelay as a follow-up ticket, not in this work.

**Cutover cost (the person chose, 2026-12-18).** When this lands, every open PR that adds a
numbered ticket fails the `programmes` job. That is about 25 PRs, the listed ones plus #1043
and #948. This work renames none of them. One follow-up ticket renames the live ones with
`rename-ticket`, and closes the stale folds whose tickets are already on main.

Unchanged: legacy numbered tickets, claims, bumps, the board, `prog/<slug>/<stem>` branches,
and `blocked_by` by stem. Frontier tie order stays lexicographic by stem, so word ids lose
creation order among same-date ties; that is accepted (dates still lead).

## Features

`features/` in relais: the programme-check feature gains the new Rules. A new
`programme-ticket-ids` feature holds the Scenarios new-ticket, two-word resolution,
rename-ticket, ids and forge-unreachable. The exact files are named in Phase 1 after
`greencrag for` on the paths.

## Phases

- [x] Phase 0: probe. Also run the same create-only push twice against a Forgejo remote behind mTLS (homelab); if it fails, scope the filing text to GitHub repos. In the task worktree, run the create-only push of a throwaway
  `refs/programmes/ids/_probe/<random>` to origin twice. The first must be `*` (new) and the second
  a lease reject. Leave the `_probe` ref in place (the one exception to "never deleted"; a delete may be refused). Confirm that greengate's pre-push neither runs the gate
  suite on a push without a branch nor refuses it. If it refuses, stop and file a greengate
  ticket (a push carrying only `refs/relais/` refs skips the gates), and hold this plan.
- [x] Phase 1: failing tests first (`crates/relais/tests/it/programme_ids.rs`, bare-repo
  origin; the draw is seeded through an env seam such as `RELAIS_ID_SEED`, and randomness comes from a crate already in `Cargo.lock`):
  - a ref-only push from a session worktree passes the real greengate pre-push hook;
  - a hand-renamed ticket file whose stem differs from its ref's stem is reported;
  - two concurrent `new-ticket` runs on one map, with a seeded RNG forcing the same first draw,
    return different ids;
  - an id reserved by an unpushed or unmerged branch is not handed out again;
  - an expired reservation is not reused (a seed forces the same draw, which is refused and
    redrawn);
  - an unreachable origin exits 23 with nothing written;
  - an origin whose `pre-receive` hook refuses everything exits 1 after one try, with no
    redraw;
  - two PR trees each pass `check --with-ref` alone, but a second file reusing another
    ticket's id fails, before and after the first merges;
  - a numbered ticket added after the merge-base is reported;
  - `claim follow-ups amber-otter` resolves to the stem, and an unknown pair exits 2;
  - a legacy `f###-…` stem is never classed as a word id.
- [x] Phase 2: `words.rs`, `ids.rs` (draw, create, list, expiry), the id resolver in `load.rs`,
  and the verbs in `crates/relais/src/cli/programme.rs` / `cli/mod.rs` / `cli/outcome.rs`.
- [x] Phase 3: `analysis.rs` check rules, `load.rs` ref reading and fetch,
  and the `--with-ref` flag, which ships report-only (warning). `scripts/check-programmes.sh` and the `.github/workflows/ci.yaml` job change only in Phase 4 PR 4.
- [x] Phase 4: text and cutover, in four PRs that land in this order.
  1. (merged: decisions #935, ADR-0116, 2026-12-18) decisions: the ADR amending `work.programme-map` (and the stale layout-rule text). Then
     `greentopo add` refreshes relais's pack in the relais PR.
  2. relais: the programme skill, the `drive.rs` `LEFTOVERS_RULE`, `docs/SPEC.md` (the
     programme verbs), `changes/ticket-id-allocator.md` and the `features/` files.
  3. skills: worktree-task's filing step. It lands after the relais release that ships the
     verb and after the Forgejo probe in Phase 0 passes.
  4. relais: the enforcement PR (`scripts/check-programmes.sh`), once the release, the plugin
     refresh and PR 3 are live. This work ends with it merged.
- [x] Phase 5: file these follow-ups with the new verb, as tickets under `docs/programmes/follow-ups/` in relais unless named (CI one touches `scripts/check-programmes.sh` and `.github/workflows/ci.yaml` in each repository; greenbelay's under its own `docs/programmes/follow-ups/`):
  - rename or close every open PR that adds a numbered ticket (the list below, plus #1043 and
    #948);
  - the CI check in the other repositories that hold maps (and Forgejo support, if the
    Phase 0 probe failed there);
  - greenbelay's `WHERE_TO_FILE` hint (filed in greenbelay's `follow-ups`).

## Collisions open today (2026-12-18, re-read; not renamed in this work)

#1177 merged. #1179, #1180, #1182, #1183 and #1184 no longer collide: re-run their checks.

| PR | ticket | clashes with |
|---|---|---|
| #1168 | f217–f220 (bump queue) | main f217–f220; #1127 f217, f218 |
| #1153 | f216-entry-point-files-feature-owner | main f216; #1127 f216 |
| #1136 | f213-reclaim-unix-only… | main f213; #1126; #1127 |
| #1135, #1129 | two f211s | main f211; each other |
| #1127 | f213–f218 (six) | main; #1126; #1153; #1168 |
| #1126 | f213, f214 | main; #1127; #1136 |
| #1117 | f210 | main |
| #1108, #1107 | two f200s | main; each other |
| #1085 | f190 | main |
| #1070, #1064, #1063 | f182–f184 | main; each other |
| #1029 | f174 | main |
| #969, #968 | f133, f134 | main; each other |
| #941 | f110 | main |
| #920 | t45, f104–f108 | main |
| #894 | f95 | main |

Many of these are stale folds whose tickets may already be on main under another number.
The follow-up ticket decides which to rename and which to close.

## Verification

- `cargo test -p relais --test it programme_ids` and `cargo test -p greenlift-programme`
  must pass, after the Phase 1 tests have failed first.
- Before PR 4, `relais programme check --with-ref origin/main` on a fixture with a hand-numbered
  ticket prints the warning and exits 0. After PR 4, `scripts/check-programmes.sh` on the branch
  exits 0 and on that fixture exits 2.
- Live check on origin:
  - `relais programme new-ticket follow-ups --name "…"` for each Phase 5 follow-up, then
    `relais programme ids follow-ups` lists them as `reserved`;
  - `relais programme claim follow-ups <pair>` resolves to one of them, then `release` frees it;
  - after PR 4, the PR's `programmes` job is green with the refs fetched.
- Offline check: `GIT_SSH_COMMAND=false relais programme new-ticket …` exits 23, writes
  nothing, and prints an inbox line that can be pasted.
- Done when the person can see it: two sessions that file at the same moment get two
  different pairs, `relais programme claim follow-ups <pair>` takes the right ticket, and an
  offline filing ends up in the inbox with no id printed.

## Measure and roll back

- Weekly: duplicate stems on main (target 0); `new-ticket` exit 1 or 23 share.
- Roll back enforcement if more than 3 non-collision `programmes` failures occur in 7 days.

## Non-goals

- Renaming or closing the colliding open PRs (a follow-up ticket does it).
- The CI check in repositories other than relais, and greenbelay's hint text.
- Changing legacy numbered tickets already on main.

## Probe record (Phase 0, 2026-12-19)

- GitHub (relais origin): create-only push of `refs/programmes/ids/_probe/bb5de940` returned `[new reference]`; a second push with a distinct nonce commit returned `[rejected] (stale info)`.
- Forgejo (homelab, mTLS): the same sequence returned `[new reference]`, then `[rejected] (stale info)`. The first attempt was stopped by `pre-push-pull-rebase`, which fast-forwarded the homelab checkout; the retry succeeded.
- greengate 6.22.0 (#769 reservation push gates) accepted the ref-only pushes.
- The `_probe` refs stay in place by design.

## Decision log

- 2026-12-19, implementation review: the signal exit codes are 130 and 143 (`Sigint`, `Sigterm`), not 6 (Interrupted). The file still gets written after a signal, so the reserved id is never silent. Behaviour 1 is amended to match. Phase 1, 2 and 3 are ticked; Phase 4 and 5 stay open.
- 2026-12-22, Phase 4 PR 2: #1227 merged as 609c27f (main had moved by docs-only #1277/#1279; the person chose to merge without a fourth re-merge round). It ships in v0.117.0, cut by another session (#1280, rebased onto 609c27f to include it).
- 2026-12-22, live check: `relais programme new-ticket follow-ups` (built from 609c27f) reserved nine follow-ups on origin, each `tries=1 outcome=ok`: shaggy-wigwam, rapid-fudge, linen-willow, beige-pear, murky-guava, shy-orchid, salty-eagle, crafty-crown, blue-thorn.
- 2026-12-22, read-back: `relais programme ids follow-ups` listed the nine as `reserved` (stem, date, session). `programme check docs/programmes/follow-ups --with-ref origin/main` reported no id finding.
- 2026-12-22, claim check: `claim follow-ups <full stem>` resolved and was refused only because the tick drives follow-ups (exit 8); `release` exited 0. `claim follow-ups blue-thorn` exited 24, because claim reads the map from origin/main and the ticket was not merged yet. That source is intended; the message naming the ref it read is in rustic-stork. The bare-pair claim on a merged ticket is not observed live yet (the integration test covers it).
- 2026-12-22, Phase 5: the plan's three items are shaggy-wigwam (numbered PRs), rapid-fudge (CI in other repositories) and pliant-crow (greenbelay's `WHERE_TO_FILE`, in greenbelay's follow-ups). The other relais tickets are review leftovers filed with them: linen-willow, beige-pear, murky-guava, shy-orchid, salty-eagle, crafty-crown, blue-thorn, rustic-stork. Phase 5 is done; Phase 4 PR 3 (skills) and PR 4 (enforcement) remain.
- 2026-12-23, Phase 4 PR 2 follow-ups: #1282 merged as 512faf6 (the ten tickets). The release run for v0.117.0 failed (its platforms gate found no main CI on the tagged release-branch commit 01a8b3b); the release session re-tags the same content as v0.117.1 on main's merge commit.
- 2026-12-23, Phase 4 PR 3: skills #141 (worktree-task files with `new-ticket`, names exits 0/23/8/1, an `unverified` check is not a pass); implementation review approve, then merged after v0.117.1 is published.
- 2026-12-23, Phase 4 PR 4: `scripts/check-programmes.sh` runs `check --with-ref origin/main` and fails on a duplicate, a never-allocated id or a numbered id added after the allocator (exit 2), and on unfetched id refs (exit 23); the `programmes` job checks out with `fetch-depth: 0` and fetches `refs/programmes/ids/*`. Observed locally: this branch with the refs fetched → 0; a fixture commit adding `f999-hand-numbered.md` and `custom-ticket.md` → 2, both named; a clone without the id refs → 23. The CLI stays report-only (warnings); the script is the gate. The carried code-review findings went into the ten tickets on the same branch.
- 2026-12-23, PR 4 code review: Behaviour 5's "with `--with-ref` it exits 23 once PR 4 turns enforcement on" is met by the script, not the CLI. `relais programme check` stays report-only, so a local check never fails on the id rules, and only the CI gate does. The script greps the check's message text; the test `the_ci_gate_exits_2_on_unallocated_ids_0_when_clean_and_23_without_the_refs` pins it (exit 2, then 0, then 23). A typed signal is deferred to mental-scroll, with the ceiling "decided before rapid-fudge copies the gate into another repository". The never-allocated message now names `rename-ticket`, not `new-ticket`, which would have written a second file.
- 2026-12-18, Phase 0: greenbelay's push guard refuses a session `git push` to a ref that is neither a branch nor a tag (`greenbelay-guard/src/push_target.rs:300-308`), so the probe could not run; nothing was pushed. The person chose:
  - the namespace is `refs/programmes/ids/<slug>/<pair>`, not `refs/relais/ids/`: it names the concept and survives the relais → greenlift rename. The decisions ADR records this as an exception to ADR-0076's tool-named rule. Every `refs/relais/ids` the review saw now reads `refs/programmes/ids`;
  - greenbelay first: one greenbelay PR and release, in which a push whose every destination is under `refs/programmes/ids/` and whose source is a parentless empty-tree commit is judged a reservation and needs no implementation review. The relais code and its tests (local bare repos) go ahead meanwhile. The live probe, the skills PR and the enforcement PR wait for that release. greengate's pre-push behaviour on such a push is checked in the same probe.
- 2026-12-19, Phase 0: greenbelay 6.34.0 (#560, #562) passes a reservation push; the probe on GitHub was then refused by greengate's pre-push ("2 push gates have not run on 15de5467": pre-push-audit-rust, pre-push-greenspotter-cli-probe). The plan said file a ticket and hold; the person chose **greengate first** instead: pre-push drops reservation refs (parentless empty tree under `refs/programmes/ids/`) before judging, then a greengate release, then the probe again.
- 2026-12-19: the planned `programme-ticket-ids` feature file is folded into `features/work-programme-tickets.md`, which already owns the programme code directories (a separate feature's `code:` overlapped them).

## Code review

- relais: backend, lang:rust, unix, tui, architect
- decisions: none — markdown only (one ADR)
- skills: none — markdown only (worktree-task text)

<!-- panel: repos=relais,decisions,skills adds=contract reviewers=backend,lang:rust,architect,po,tui,unix,platform,codex body-sha=083675131456 -->
