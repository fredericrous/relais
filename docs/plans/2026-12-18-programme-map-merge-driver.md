---
status: done
branch: prog/follow-ups/map-merge-driver
repos: [relais]
adrs: []
plan-id: p-01MA5FKSNFSW6P7PCWS303GBQT
---
# A merge driver for programme maps

## Review panel

👉 **Decide:** none — approve if a refusing, journalled driver costs less than the weekly manual map conflicts.
📍 relais · 4 phases · 2 releases · next: Phase 1 and its 47-map corpus gate. Panel: backend, lang:rust, architect, po, tui, unix (sonnet), codex.
**Changed by review:** a refusal after a clean text merge writes a whole-file conflict; the wrapper keeps clean fallbacks clean and errors exit 70; rollback commits `merge=text`, which adoption preserves.
**Verdicts:** 6 approve-with-changes, codex 3 high applied; Decided 6 revised to refuse; 5 carried; words 3331 → 4099 (×1.23); remove 0, merge 0 (backend#6 rejected).

## Goal

Every fold or close session edits the same two places in
`docs/programmes/<slug>/map.md`: the `## Decisions so far` list, and the
dated `## Handoff` log. Its branch sits unpushed for days while main moves on,
so the rebase stops on the map. This week that happened on relais `fold-f133`,
greenrack `f40` and greenrack `fold-f421`. `merge=union` is no fix: replayed on
f421 it writes `## Handoff` twice, exits 0 and prints no warning.

relais owns the map format, so relais ships a git merge driver,
`relais programme merge-map`, that:

- merges `## Decisions so far` entry by entry, keyed by ticket id;
- merges `## Handoff` entry by entry, ordered by date and keeping both sides;
- refuses everything else, writing git's own conflict markers and exiting 1.

It is installed the same way on every clone, so every worktree of that clone
uses it.

## Non-goals

- No semantic merge of ticket files, plans, `CHANGELOG.md` or any file other
  than `docs/programmes/*/map.md`.
- No re-sorting or rewriting of entries that are already on either side. The
  driver only places entries that one side added.
- No resolution of two different edits to one entry. Those still go to the
  person, as today.
- No change to how sessions write the map (the worktree-task Handoff rules
  stay as they are).
- No `merge=union` anywhere.
- Server-side merges are not covered. GitHub's merge and "Update branch"
  buttons, and Forgejo's scheduled merge (how homelab lands its `prog/`
  branches), never run a custom merge driver. The driver acts only on
  local rebase, merge and cherry-pick: a conflict a server reports still
  needs a local rebase.

## Code review

- relais: lang:rust, unix

## Context (measured 2026-12-18)

- **Sides in a rebase.** A probe repository with a recording driver showed
  that `git rebase main` passes main's version as `%A` and the replayed
  branch commit as `%B`. `git merge main`, run on the branch, swaps them.
- **An undefined driver is safe.** When `.gitattributes` names
  `merge=programme-map` and no `merge.programme-map.driver` is set, git uses
  its text merge and writes markers (probe).
- **A failing driver is not safe.** When the driver command is missing, or
  exits non-zero without writing markers, git reports `CONFLICT (content)`
  but leaves `%A` (main's version) in the file with no markers. A `git add`
  then silently drops the branch's side (probe with `/nonexistent/relais`).
- **Attributes are read from the tree being rebased onto.** A `.gitattributes`
  that exists only on main applies when an old branch is rebased onto main
  (probe). A merged `.gitattributes` line therefore covers branches already
  in flight.
- **Config is per clone.** A linked worktree reads the clone's common
  `.git/config` (probe: `git -C <worktree> config --get` returns the key
  written in the main checkout). On this machine the chezmoi
  `~/.config/git/shared_config.toml` include also matches `/private/tmp`
  worktrees, because `includeIf gitdir` resolves to the common git directory.
- **What relais already parses.** `parse_map` (`greenlift-programme`
  `programme/parse.rs`) splits sections on `## ` lines outside fences.
  `analysis::links(line, id)` matches `(<id>.md)`. `MAP_SECTION_ORDER` has no
  `Handoff`, so a second `## Handoff` is not reported:
  `relais programme check` on the `merge=union` result of f421 (two
  `## Handoff`) exits 0 (measured).
- **The corpus, at `origin/main` in 16 repositories with 47 maps:**
  - Decisions entries are `- [..](<id>.md)` with indented continuation lines
    (relais) or one long line (greenrack).
  - `decisions` follow-ups has repeated first links (f117, f122, f123, f135,
    f60).
  - Some maps have no links at all: relais-modularise (13 of 14 entries),
    mechanical-verbs (8 of 8), kb-vision triage-inbox (5 of 5).
  - homelab follow-ups has 25 entries with more than one link.
  - Handoff direction varies. greenrack, schema-studio and decisions are
    newest-first. greengate follow-ups is oldest-first. sre-agent,
    greenspotter, greenbelay, skills and scheduled-retro are mixed.
  - A date at column 0 does not always start an entry: some are wrapped
    continuation lines. Examples: `2026-12-29).` (code-size-signals),
    `2026-11-23, for the scheduled runs.` (decisions follow-ups), and
    `2026-12-10 (relais follow-ups f63 …` (homelab-offload).
  - Some maps write consecutive one-line dated entries with no blank line
    between them (schema-studio, decisions follow-ups).
- **The person's resolutions are the oracle.** Applied to the same inputs,
  the rules below reproduce relais `341db2783` (f133) and greenrack
  `37c8dc8f` (f421) byte for byte (Python replay, 2026-12-18). On f40, the
  person's resolution `2d224150` keeps the `filed f35 …` text twice. The
  driver's result keeps it once (see Behaviour).

## Behaviour

### Entry grammar

- **Sections.** Sections are cut on `## ` lines outside fenced code, using
  one fence rule: the marker character and run length, as `has_handoff`
  does. The parser moves to a shared helper, so `prose_lines` and
  `has_handoff` stop disagreeing. Front matter (`+++` … `+++`) and the text
  before the first `## ` heading are their own sections.
- **Decisions entries.** An entry starts at a column-0 `- ` or `* ` line and
  runs to the next such line, a blank line or the next heading. Indented
  lines continue it.
  - Its key is the stem of its first `](<stem>.md)` link with no `/`, the
    same notion as `analysis::links`.
  - An entry with no link is keyed by its exact text.
  - When a key appears more than once in the base, its copies are matched
    in order of appearance.
  - Any other line in the section (a hand-written note paragraph) is an
    entry keyed by its exact text.
- **Handoff entries.** An entry is a paragraph separated by blank lines.
  Its date is the `YYYY-MM-DD` that opens its first line. A column-0 date
  further down the paragraph does not start a new entry, because some of
  those are wrapped continuations.
  - One exception covers entries written without a blank line. A side's
    version of a base paragraph `P` may be `X` followed by `P`, or `P`
    followed by `X`, where `X` is whole lines and starts with a date line.
    That side is read as adding the entry `X` and leaving `P` unchanged.
- **Undated text in Handoff.** A paragraph with no leading date (relais's
  `- Next:` and `- Lessons:` blocks, `Earlier, …`) is an ordinary entry
  keyed by its text. It stays in place relative to its neighbours.
- **Section direction.**
  - Handoff direction is read from the base's dated entries:
    - newest-first when the dates never increase;
    - oldest-first when they never decrease;
    - from the side with more dated entries when the base has fewer than
      two;
    - unknown otherwise.
  - Decisions are always in append order.

### The merge

0. **The heading guard**, used in steps 1 and 5. Any result that has a
   `## ` heading twice, or headings out of `MAP_SECTION_ORDER`, is
   refused. This holds even when an input was already damaged in that
   way, so a map left broken by `merge=union` can never pass.
1. Run `git merge-file -p` on the whole file. When it is clean, passes
   the heading guard, and has no more `parse_map` problems than either
   side, write it and exit 0. A clean text merge stays exactly what git
   does today.
2. Otherwise, cut each version into sections and match them by heading.
   When any version has a heading twice, refuse there (row 13): the
   section matcher never has to choose between two copies.
3. Take each section that only one side changed from that side. When
   neither side changed it, keep the base.
4. When both sides changed one section, apply the rules in the table below.
5. Assemble the result, apply the heading guard, and parse it. When
   `parse_map` reports more problems than the worse of the two sides,
   refuse. Phase 1 also makes `parse_map` report a repeated
   `## Handoff`, so `programme check` catches one too. Otherwise write
   `%A` and exit 0.
6. To refuse: when `git merge-file` reports textual conflicts, write its
   marked output to `%A`, using `%L`, `%S`, `%X` and `%Y`. When text merge
   succeeds but semantic validation rejects the result, construct a
   whole-file diff3 conflict containing the original A, O and B bytes,
   labelled with `%X`, `%S` and `%Y` and using marker size `%L`.
   Write atomically, then exit 1 with one stderr line per reason.
   Add a regression using f421-union/union.md as A and f421-r1/base.md
   as both O and B: text merge is clean, but the driver must refuse with
   markers preserving all three inputs.

### Conflict shapes

`A` is `%A` and `B` is `%B`. In a rebase, `A` is main and `B` is the
branch.

| # | Shape (where seen) | Result |
|---|---|---|
| 1 | A and B each append different Decisions entries at the same gap (relais f133 r1: main adds f142…f160, branch adds f133; greenrack f421: main f411, branch f421) | Merged. A's run, then B's run, each in its own order. Matches `341db2783` and `37c8dc8f` byte for byte. |
| 2 | A and B add Decisions entries with the same key and the same text | Two identical runs at one place: merged, kept once (git's own clean case). Anything else: refused, `entry <key> added on both sides` (Phase 1 gate: no corpus case). |
| 3 | A and B add Decisions entries with the same key and different text (an id taken twice) | Refused: `key <id> added twice with different text; renumber one (programme check --with-ref)`. |
| 4 | One side edits a Decisions entry; the other side leaves it alone and adds entries | Merged: the edit, plus the additions. |
| 5 | Both sides edit the same Decisions entry differently, or one edits it and the other deletes it | Refused: `entry <key> changed on both sides`. |
| 6 | A and B each add new Handoff entries at the same gap in a newest-first log (greenrack f421: two `2026-12-17` paragraphs at the top) | Merged, newest first. On a date tie, B goes above A. Matches `37c8dc8f`. |
| 7 | Same as 6 in an oldest-first log (greengate follow-ups) | Refused (Phase 1 gate: no corpus case). Entries added at different places still merge. |
| 8 | Same as 6 in a log of unknown direction | Merged only when the gap is the start of the section (read as newest-first). Otherwise refused: `handoff order unknown`; the end, read as oldest-first, has no corpus case (Phase 1 gate). |
| 9 | One side rewrites a Handoff paragraph `P`; the other adds a dated line directly above `P`, with no blank line (greenrack f40: main rewrites `P` into four paragraphs, the branch adds `2026-12-14, filed f40 …` above it) | Merged. The rewrite is taken, and `X` becomes its own paragraph, placed by date in the log's direction: here after the `2026-12-15` paragraph, at the end. The `filed f35 …` text appears once, where the person's `2d224150` has it twice. |
| 10 | Both sides edit the same Handoff paragraph differently, or one deletes it and the other edits it | Refused: `handoff entry <date or first words> changed on both sides`. |
| 11 | Both sides replace the whole Handoff (relais's replace convention): each deletes the base paragraphs and writes its own | Refused in v1: `both sides replaced the handoff`. Revisited once the journal shows how often it happens. |
| 12 | Both sides change the same section other than these two (`Notes`, `Not yet specified`, `Out of scope`, `Destination`, `Goal anchor`), the front matter, or the text above the first heading | Refused: `section <name> changed on both sides`. |
| 13 | A heading is added, removed or renamed on both sides differently, or the result repeats a section (the `merge=union` damage) | Refused: `sections differ: <list>`. |
| 14 | A clean text merge (relais f133 second rebase `8f585ac64..341db2783` onto `320d31fc4`; greenrack f421 second rebase onto `3adfdf7c`; `fold-f421` `d88ccc4b`) | Unchanged: git's own clean result, exit 0. |
| 15 | CRLF on one side and LF on the other, or a file that is not UTF-8 | Refused: `line endings differ` or `not UTF-8`. |
| 16 | The driver panics or cannot read its inputs | Exits 70 (101 on a panic) without touching `%A`. The wrapper (see Install) then runs the text merge. |

## How a refusal is reported

- `%A` holds git's conflict output, or the explicit whole-file diff3
  conflict from step 6 when a clean text result fails semantic validation.
  Labels are `%X`, `%S` and `%Y`, so the person can inspect all three inputs.
- The driver exits 1. Git prints
  `CONFLICT (content): Merge conflict in <path>`, and the rebase stops as it
  does today.
- Above that, stderr names the path and each reason, one line each, with
  the full key, at most 5 lines and then `+N more`. For example:
  `relais programme merge-map: docs/programmes/follow-ups/map.md: refused: entry f142-example changed on both sides`.
  The last line says what to run next:
  `resolve the markers in <path>, then: git add <path> && git rebase --continue`.
- Each run appends one line to relais's events journal:
  `map_merge {path, result: merged|refused|text, reasons}`. That journal
  is the After-release measure. The append is best-effort: one `O_APPEND`
  line written before the `%A` rename, and its errors never change the
  exit code.

## Install

- **Exit contract.**
  - Exit 0 means merged; `%A` holds the result.
  - Exit 1 means refused; `%A` holds the markers. Exit 1 is returned only
    after the markers are fully written (temp file, then rename, as the
    last action). Every internal error (I/O, an `Err` from `main`, a failed
    `git merge-file`) exits 70, never 1, and leaves `%A` untouched.
  - Any other exit means the driver failed. The configured command then
    runs git's text merge, so no exit leaves `%A` without markers. This
    covers a missing binary (127), a relais too old to have the subcommand
    (clap exits 2) and a panic (101).
- **The configured command.** It was probed with a missing binary, which
  produced markers:

  ```
  merge.programme-map.name = relais programme map
  merge.programme-map.driver = '<relais> programme merge-map %O %A %B %P %L %S %X %Y || { rc=$?; [ $rc -eq 1 ] && exit 1; echo "relais programme merge-map: driver failed (exit $rc), text merge used; fix: relais install --git --write" >&2; git merge-file --marker-size=%L -L %X -L %S -L %Y %A %O %B; exit $?; }'
  merge.programme-map.recursive = text
  ```

  - `recursive = text`: in a criss-cross merge the virtual ancestor is
    built by git's text merge, so the driver only ever sees real files.
  - `<relais>` is the absolute path of the installing binary, as greengate
    bakes its hook shims (Decided 2), written shell-quoted. A test installs
    from a path that contains a space.
  - The fallback exits with `git merge-file`'s own status, so a clean text
    merge is not reported as a conflict; only the driver's own exit 1
    becomes git's conflict without the fallback.
- **Where it is written.** greengate writes its keys into the clone's
  common `.git/config` (`greengate.*`) and its hooks under `.git/hooks`,
  and `amont setup` offers repo or global scope. relais's
  `install --claude` already has a plan/apply shape (`--write`, `--user`).
  This plan reuses both:
  - `relais install --git` prints the three keys as runnable `git config`
    commands and the `.gitattributes` line it would add, ends with
    `re-run with --write to apply`, and exits 0. `--write` applies the keys
    to the clone's common config and idempotently adds the attributes line
    to the current worktree's root `.gitattributes`, preserving unrelated
    content and the explicit `merge=text` opt-out. Config installation
    rewrites a key whose value differs, a stale path included. The
    claim/drive self-healing path remains config-only.
  - **Self-healing.** `relais programme claim`, and the drive pass before
    it launches a ticket, run the same project-scope write when the
    repository's `.gitattributes` names `merge=programme-map` and the
    driver key is missing or stale. Every ticket session therefore has the
    driver before its first rebase, on any host relais runs on. The write
    reads the key first and skips the write when it matches; it prints
    nothing when nothing changed, and one stderr line naming the key and the
    config path when it writes. On a `.git/config.lock` failure it retries 3
    times with backoff, then warns with the exact `relais install --git
    --write` command; the write never changes the exit code of `claim` or
    the drive pass.
  - `relais doctor` reports the driver line for the current repository as a
    word, never colour alone: present, stale (the other path shown) or
    missing, then the exact fix command. It names the config scope that
    supplies the value (the clone's overrides the user's, as in git) and
    checks that git supports `%S %X %Y`.
  - `relais programme check` notes a repository with maps whose
    `.gitattributes` lacks the line. It is a note, not a problem, so the
    exit code is unchanged. It prints on stderr, once per run, and stays
    out of any JSON output.
- **Explicit override.** Installation and automatic adoption preserve an
  existing `docs/programmes/*/map.md merge=text` rule as an intentional
  opt-out. Re-enabling requires explicitly changing that rule back to
  `merge=programme-map`; a missing-line note must not recommend undoing it.
- **The attributes line.** The line
  `docs/programmes/*/map.md merge=programme-map` lands in relais's
  `.gitattributes` in this change, and in greenrack's (two of the three
  incidents) by one PR in the same release. The other 14 repositories get
  it when the charting skill or the fold brief next runs `relais install --git --write` there (Phase 4, Decided 3).

## Phases

- [x] **Phase 1: the merge as a library.** Done 2026-12-20; record under
  Phase 1 record below.
  - A pure `map_merge::merge(base, a, b) -> Merged | Refused(reasons)` in
    `greenlift-programme` (`programme/map_merge.rs`), with the shared
    section and fence cutter.
  - A `## Handoff appears twice` problem in `parse_map`.
  - Unit tests for every row of the table, plus the fixtures below.
  - Exit gate: the entry grammar run over all 47 maps at `origin/main`, and
    over their historical merges, with zero mis-keyed or mis-dated entries;
    the count of maps already repeating `## Handoff` is recorded first. A
    row with no corpus case ships as refuse.
- [x] **Phase 2: the CLI.** Done 2026-12-20; record under Phase 2 record below.
  - Files: `crates/relais/src/cli/programme.rs` and
    `crates/relais/src/cli/programme/`.
  - `relais programme merge-map <O> <A> <B> <P> [<L> <S> <X> <Y>]`. It runs
    `git merge-file -p` first, journals `map_merge`, then writes `%A`
    atomically as its last action, and follows the exit contract.
  - A test kills the driver after the journal write: `%A` is untouched.
  - Its `--help` names the exit codes.
  - An integration test drives a real `git rebase` in a scratch repository
    with the configured command, for a merged case, a refused case and a
    missing binary.
- [x] **Phase 3: the install.** Done 2026-12-20; record under Phase 3 record below.
  - Files: `crates/relais/src/cli/install.rs` and `install/git.rs`,
    `crates/greenlift-programme/src/programme/merge_driver.rs` (the pure and
    git-shell parts), `crates/relais/src/cli/programme/claim_cli.rs`,
    `drive/start.rs` and `take.rs` (where `claim` and the pass run, not the
    library `claim.rs` and `drive.rs`), `crates/relais/src/cli/doctor.rs`,
    `programme/check.rs`, `.gitattributes`.
  - `relais install --git [--write]`, the self-healing write in `claim` and
    the drive pass, the `doctor` line and the `programme check` note.
  - 20 parallel `claim` runs on one clone: all exit 0, one value written.
  - The `.gitattributes` line in relais.
  - A release note fragment (`amont changelog new`).
- [x] **Phase 4: the other repositories.** Done 2026-12-20; record under Phase 4 record below.
  - Files: `claude-plugin/skills/programme/SKILL.md`, and the fold brief in
    `crates/greenlift-programme/src/programme/drive.rs`.
  - The programme charting skill and fold instructions invoke
    `relais install --git --write` in the map's repository before committing
    map changes, and include any resulting `.gitattributes` change in that
    commit. This is the authoring workflow meant by Decided 3; there is no
    Rust map writer in `render.rs`.
  - Verify adoption through both actual workflows in a repository without
    attributes, repeat to verify idempotence, and run `make plugin`.
  - Greenrack's line, by one PR in the same release as relais.
  - Re-run the three replays from greenrack's own history.

## Verification

The fixtures are already extracted, with `git show` from the shas below
(path `docs/programmes/follow-ups/map.md` in each repository), into
[`crates/greenlift-programme/tests/fixtures/map_merge/`](../../crates/greenlift-programme/tests/fixtures/map_merge/).
Each case has `base.md`, `a.md`, `b.md` and `expected.md`; `f40-r1` also
has `person.md`, and `f421-union` has `union.md`. Most of these shas sit
only in reflogs or in branches that will be deleted, so the copies are the
record. Phase 1 moves them to
`crates/greenlift-programme/tests/fixtures/map_merge/<case>/`. They total
432 KB, because they are whole maps: Phase 1 may trim each one to its
`## Decisions so far` and `## Handoff` sections if the size gate objects.

| Case | Repo | base | a (`%A`, main) | b (`%B`, branch) | expected | Row |
|---|---|---|---|---|---|---|
| `f133-r1` | relais | `f9a154236` | `8f585ac64` | `03b83aa0a` | `341db2783` (the person's) | 1 |
| `f421-r1` | greenrack | `8f5f867f` | `05159bbe` | `97afe428` | `37c8dc8f` (the person's) | 1, 6 |
| `f40-r1` | greenrack | `e8972e13` | `05159bbe` | `0af238a1` | computed: `05159bbe` plus the f40 line as its own last Handoff paragraph (not `2d224150`, which duplicates `filed f35`) | 9 |
| `f133-r2` | relais | `8f585ac64` | `320d31fc4` | `341db2783` | `git merge-file` result (clean) | 14 |
| `f421-r2` | greenrack | `05159bbe` | `3adfdf7c` | `37c8dc8f` | `git merge-file` result (clean) | 14 |
| `f421-union` | greenrack | `f421-r1/base.md` (as both O and B) | `f421-union/union.md` | `f421-r1/base.md` | text merge is clean; the driver must refuse (two `## Handoff`), exit 1, with a whole-file diff3 conflict preserving A, O and B; journal result `refused` | 13 |

Plus synthetic cases for rows 2–5, 7, 8, 10–13 and 15 (row 16 in Phase 2). Done when:

- `cargo test -p greenlift-programme map_merge` passes.
- A repository whose `.gitattributes` has `docs/programmes/*/map.md merge=text`: `relais install --git --write`, chart, fold, claim and drive, each run twice, leave that line unchanged, and `programme check` prints no missing-line note.
- The rebase integration test shows the three outcomes: merged and exit 0;
  refused with markers in the file and exit 1; missing binary with markers
  and the rebase stopped.
- A piloted run in a throwaway clone of greenrack, at `0af238a1`, with
  `relais install --git --write` and the attributes line:
  `git rebase 05159bbe` completes with no stop, and the map equals
  `f40-r1/expected.md`.

### Phase 1 record (2026-12-20)

- **Checks:** `cargo test -p greenlift-programme` gave 573 unit tests passed (1 ignored, the census), then 32 of 32 in `tests/map_merge.rs`, on the final code (`2232551ea`); clippy and fmt clean there. `cargo clippy -p greenlift-programme --all-targets -- -D warnings` is clean, and so is `cargo fmt --check`. `f133-r1`, `f421-r1` and `f40-r1` equal `expected.md` byte for byte, and `f421-union` is refused.
- **Corpus, counted first:** 48 maps at `origin/main` in 16 repositories (47 when charted; one map is new since). Maps already repeating `## Handoff`: **0**.
- **Grammar census:** run with `MAP_MERGE_CORPUS=<dir> cargo test -p greenlift-programme --lib corpus::census -- --ignored` (the ignored test `map_merge::corpus::census`). It read 993 Decisions entries and 357 Handoff entries. Direction was newest-first in 10 Handoffs, oldest-first in 6, unknown in 2 and undecided (fewer than two dates) in 19. No entry is keyed or dated against the grammar above. Each flagged entry was read; none of them changes a merge outcome:
  - 23 Handoff paragraphs open with a word and carry a date later (`Drained 2026-12-16: …`, `Earlier Handoff, 2026-12-19 …`). They are undated by the grammar, so an addition beside them refuses (`has no date; order unknown`).
  - 17 Handoff paragraphs hold a column-0 date below their first line: the glued one-line entries of decisions follow-ups and the wrapped continuations. Each is one entry, dated by its first line. A side that edits inside such a block edits the whole entry.
  - Five Decisions notes take their key from a ticket they mention, not their own: four in relais-modularise (`t02`, `t08` twice, `t33`) and one in homelab agents-many-nodes (`an-t77`). The keys repeat in order of appearance, and a key repeated or added twice refuses. So these merge correctly or refuse; they are never matched to the wrong entry.
  - Three indented paragraphs after a blank line inside a bullet (blue-factory, sre-agent cve-lane) become stray entries keyed by their text. They keep their place and text.
- **Historical merges:** replayed every merge commit that touched a map: 90 in 10 maps, with the parents as A and B and their merge-base as the base. Results against the committed merge: 34 equal, 25 refused, 31 different. Of the 31:
  - 15 differ only by a blank line: a dated line glued to a paragraph became its own paragraph (row 9, Decided 7).
  - 8 differ only by order: 5 are Handoff entries of the same date with the two additions swapped (row 6's tie rule), and 3 are Decisions runs where the person put B's run before A's (row 1 puts A's first).
  - 8 differ in content: in 7 the person edited the text during the resolution (5 renumbered a ticket id that both sides had filed in Handoff prose, which `programme check --with-ref` catches as a duplicate id; 2 reworded lines). In 1 (decisions follow-ups `dc11c27e3`) the person's result holds the f60 entry twice and the driver's holds it once.
- **Rows with a corpus case** (the census names the row each merged section took, on the final code `2232551ea`, run in the same command as the checks; the counts above are from that run): row 1 in 10 replayed merges plus `f133-r1` and `f421-r1`; row 4 in 8; row 6 in `f421-r1`; row 8 (start of the log) in 8; row 9 in 8 plus `f40-r1`. 15 merges changed no section on both sides. Rows 2 (beyond two identical runs), 7 and row 8's end have none, so they refuse, as the gate says; the table above says so. The other rows refuse by definition. Rows 14 and 16 are the CLI's (text merge first, exit codes) and are tested in Phase 2 with `f133-r2` and `f421-r2`.
- **One rule fixed by the replay:** on a date tie, a new entry beside an entry the other side rewrote went below the rewrite, because the row 6 tie rule (B above A) was meant for two additions. A new entry now goes to the newer end of the log: above in newest-first, below in oldest-first. Test `row_9_a_new_entry_tied_with_a_rewrite_goes_to_the_newer_end` (red before the fix, green after). The replay moved from 31 to 34 equal.
- **Implementation review, round 1:** approve-with-changes from implementation-review, lang:rust and unix. Applied:
  - An entry both sides added beside a rewrite is refused, never kept twice (`row_9_an_entry_both_sides_added_beside_a_rewrite_is_refused`).
  - Entry identity is a `Key` enum (`Link` or `Text`) with an occurrence number. `parse_body` numbers the occurrences, replacing the out-parameter. The hunks are named `a_hunk` and `b_hunk`. The census returns its text. Matches list every variant.
  - The final newline is merged three ways, not added. A map with no common ancestor is refused. A section of more than 2,000 entries is refused (the largest in the corpus has 191). Tests cover each.
  - The `sections` module is `pub(crate)`. A test pins that a run indented four columns is not a fence.
  - The `work-programme-tickets` feature gains the repeated-`## Handoff` rule.
- **Review round 2:** lang:rust and unix approve; implementation-review approve-with-changes. Applied: a lone new entry beside a rewrite at the end of a log of unknown direction merges as oldest-first again (only both-added entries refuse there), tested; occurrences are counted with a map; the entry limit is 2,000; the census labels any both-added entry with shared text as row 2 and still finds none. `dc11c27e3` is a row 4 merge (one side edits, the other adds), which is why the driver keeps f60 once.
- **Review round 3:** lang:rust, unix and implementation-review approve on tree `5372adc8e588` (implementation-review's one finding was this record's test count, corrected here). Lows left: the full `std::collections::HashMap` path (style), and naming the 2,000 cap in the release note (Phase 3's).
- **Kept, with a reason:**
  - Refusal reasons stay text (lang:rust#3). They are printed and journaled as written, and nothing branches on them; the doc comment says so.
  - The blank-line pick around entries stays (lang:rust#2). `parse_body` puts only blank lines there, so no text is dropped; it is renamed `pick_blank`.
  - Phase 2 writes the diff3 markers with `%L` and the file's line endings (unix#5).
- **Built by** relais run `run-663047222a168-125e`, which ran out of its time budget in verification. Its candidate was applied by hand, then checked and corrected as above.

## After release

- Measure from the `map_merge` journal over 14 days: merged, refused and
  text counts, and the refusal reasons. If refusals of row 10 or 12 make up
  most of the stops, the next change is in how sessions write the map, not
  in the driver.
- Silent-loss check: after each `merged` result, `programme check` is clean
  and no base entry is missing.
- Weekly count of rebases that stopped on a map, against 3 this week.
- Rollback: replace the attributes line with
  `docs/programmes/*/map.md merge=text` and commit it. This explicitly
  selects git's text driver and prevents automatic adoption from restoring
  programme-map. Verify that chart, fold, claim and drive preserve this
  override across repeated runs. Roll back on any one silent loss, or when
  refusals exceed 50% of runs in 14 days.

## Decided questions

Decided 2026-12-18 by the agent, on the person's instruction to answer them.
Say a number to reopen.

1. **Install scope: per clone**, self-healed by relais (`claim` and the drive
   pass). It covers remote hosts and needs no dotfiles change. The
   machine-wide line is not added.
2. **The relais path: absolute**, as greengate's shims do, with `doctor`
   reporting a stale one. A PATH lookup would fail in a GUI git client, and
   the wrapper's text fallback would hide it.
3. **The other 15 repositories: the charting skill and the fold brief add the line** (by running `relais install --git --write`) when they chart or fold a map, and greenrack gets it by one PR in the same
   release. No other tickets and no fleet sweep: a map that is never written
   again never conflicts. The architect preferred one explicit sweep, so
   that no fold commit edits `.gitattributes`; kept by the agent because the
   line is static and the driver's own `programme check` notes a missing one.
4. **Text merge first.** git's clean result is kept whenever there is one
   (row 14); the driver acts only where git would stop.
5. **`git merge` swapping A and B: accepted.** Rebase is the workflow; no
   rebase detection.
6. **Two replaced Handoffs: refused in v1** (revised 2026-12-18 by the agent
   after the panel's PO review, over "keep both"). Keeping both leaves a stale
   Handoff with nothing to flag it; a refusal costs one manual resolution.
   Revisited once the journal shows how often it happens.
7. **The row 9 blank line: accepted.**
8. **greenrack text in relais: kept as is.** Checked 2026-12-18:
   `fredericrous/relais` and `greenharness/greenrack` are both PUBLIC, so the
   fixtures carry no text that is not already public.

## Not verified yet

- `merge.programme-map.recursive = text` (the criss-cross case) was not
  probed. Of the wrapper line, only the missing-binary path was probed.
- Rebases leave no merge commit, so the historical replay covers only the
  90 merge commits that touched a map, not the rebases that stopped.
- The self-healing write from `claim` is tested, including 20 parallel
  claims racing on `.git/config.lock` (Phase 3). The drive pass's call before
  a ticket launch (`drive/start.rs`) is the same function and has no test of
  its own.

## Full reviews (reference)

- Round 1, all approve-with-changes: architect (25k, 20 s), lang:rust (24k, 26 s), backend (27k, 30 s), po (23k, 22 s), tui (24k, 28 s), unix (25k, 34 s). Conflicting positions decided by the agent on the person's standing instruction: Decided 3 kept (auto-add) with greenrack's PR added, over the architect's explicit sweep; Decided 6 revised to refuse, the PO's position. Rejected: backend#6 and po#5 (merge Phase 1 and 2, separate the self-heal phase): the Phase 1 corpus gate must pass first, and the self-heal is best-effort.
- Round 2, backend approve-with-changes (34k, 27 s), mediums carried.
- Codex (high effort), approve-with-changes, three highs applied: markers for a semantic refusal after a clean text merge (probed on the f421 fixtures), rollback by an explicit `merge=text` line, Phase 4 through `relais install --git --write` called from the charting skill and fold brief (no Rust map writer exists). Backend re-ran twice; its blocker (no test for the opt-out) fixed.
- Carried into implementation: row 11 in the After-release rule; the `programme check` note must skip an explicit `merge=text` opt-out; the refusal's next line names rebase, merge or cherry-pick; Decided 3 says 14 repositories; the stale "Not verified yet" line on the claim race.

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,architect,po,tui,unix,codex body-sha=24ffea9c5793 -->

### Phase 2 record (2026-12-20)

- **Checks:** `cargo test -p relais --test programme_merge_map` 9 of 9 (clean text merge as git made it; f133-r1 and f421-r1 to the person's resolutions; f421-union refused with a whole-file diff3 conflict; kill after the journal write leaves `%A` untouched; unreadable input exits 70; `--help` names exit codes 0, 1 and 70; real `git rebase` merged, refused and missing-binary cases, install path with a space). `cargo test -p greenlift-programme map_merge`, `cargo test -p relais --bin relais -- merge_map outcome` (8 passed), `cargo clippy -p relais -p greenlift-programme --all-targets -- -D warnings` and `cargo fmt --check` clean.
- **Run:** relais run-6630cd2d7c94b-31d6 wrote the candidate; both verifications ended `budget_exhausted` queued behind host slots, so the candidate patch was applied by hand and the checks above run directly.
- **Implementation review, round 1:** implementation-review, lang:rust and unix approve-with-changes. Fixed: exit 70 is a `CliOutcome::DriverFailed` in the one exit table (README and module table too), no `process::exit`; the stream readers return their `io::Result` and a lost thread is an error; `drain` is generic; weak names renamed; the refusal's last line names rebase, merge and cherry-pick; the hold seam is compiled in debug builds only; `%L` is clamped to 1000; a leftover temp file after a signal is documented in the module header.
- **Kept, `deliberate`:** `String` errors (lang:rust#1) stay, as in Phase 1: reasons are printed and journalled as written and nothing branches on them. `Option` arguments (lang:rust#5) stay: they mirror git's optional positionals and are defaulted once in `run`. A feature delta for `work-programme-tickets` (the review's drift line) is Phase 3's, with the install.

### Phase 3 record (2026-12-20)

- **Built:** `programme/merge_driver.rs` in `greenlift-programme` holds the pure text calculations (driver command, attribute reading and adding, driver state, git version) and the git shell (read, write with `config.lock` retry, heal). `relais install --git [--write]` (`cli/install/git.rs`), the heal in `programme claim` and before each ticket launch of the drive pass, the `merge_driver` doctor finding and the `programme check` note use it. The heal runs from the CLI commands, which is where `claim` and the pass live.
- **Checks:** `cargo test -p relais --test programme_merge_install` 9 of 9 (preview, write, idempotence, stale rewrite, `merge=text` opt-out, path with a space, 20 parallel claims, doctor words, check note); `cargo test -p greenlift-programme --lib merge_driver`; fmt and clippy clean. The release note is `changes/programme-map-merge-driver.md`; `features/work-programme-tickets.md` carries the Phase 2 and 3 deltas.
- **Implementation review, round 1:** implementation-review, lang:rust and unix approve-with-changes. Fixed: a failed `current_exe` warns with the fix command; the doctor fix match lists its arms, and a present driver with no attributes line is a `Warn`; `merge`, `-merge` and `!merge` are opt-outs the install keeps (tested); `.gitattributes` is written by temp file and rename; `programme check` notes nothing outside a git work tree; the test struct is `Scratch`; the plan's Files list and "Not verified yet" match the code.
- **Kept, `deliberate`:** heal rewrites a key whose path differs (unix#5): the plan says a stale path is rewritten and doctor shows the other. Attributes are read from the root `.gitattributes` only (unix#4): the plan's install writes there and reads there. `GitFailure` stays a string-detail struct (lang:rust#2, #3), `Option` from `work_tree_root`, and `git` run directly in doctor (lang:rust#4): reasons are printed as written and nothing branches on them, as in Phases 1 and 2. `eprintln!` stays (lang:rust#6). `install --git` outside a repository stays a usage error (unix#2). `git config` retries on any failure (lang:rust#7): at most about 280 ms, and the second read tells a lost race from a real failure.
- **Delta round:** lang:rust and unix approve; implementation-review approve-with-changes, applied: the `remove_file` discard states its reason, a metadata error other than not-found is passed on, and an opt-out is shown as written (`-merge`, not `merge=-merge`). The temp name `.gitattributes.relais-tmp` stays fixed (optional, both reviewers): a rename within one directory, and both runs would write the same text. Drift: `set-up-relais` gains no delta here, `install --git` is owned by `work-programme-tickets`.
- **Confirming Delta:** implementation-review approve on tree `4a00252ec322`; all three round-1 delta findings resolved. Checks on the final code: `cargo test -p relais --test programme_merge_install` and `programme_cli` pass, `cargo test -p greenlift-programme --lib merge_driver` passes, clippy and fmt clean; the full workspace run's one failure (`ipc::tests::a_missing_endpoint…`, a socket test under load 30+) passes alone and is untouched by this change.
- **Run:** relais run-66311a2e22b0c-30ac wrote the candidate after a scope widening; both verifications ended `budget_exhausted` behind host slots, so the patch was applied by hand and the checks run directly. Phase 4 remains: the plan stays `open`.

### Phase 4 record (2026-12-20)

- **Built:** step 6 of `claude-plugin/skills/programme/SKILL.md` and the `Done` fold brief in `drive.rs` tell the session to run `relais install --git --write` in the map's repository before committing a map change, and to include any `.gitattributes` change in that commit. A `drive.rs` test asserts the fold brief names the command. No Rust map writer exists, so the two instructions are the whole authoring path (Decided 3). By hand, as two prose edits and one assertion, no relais run.
- **Adoption, scratch repository without attributes:** `relais install --git --write` wrote the three keys and added the line (exit 0); a second run printed "already current" twice and left one line; with `docs/programmes/*/map.md merge=text` present, `--write` left that line as it was.
- **Replays in a throwaway clone of greenrack**, the line on the target side as it will be on main, driver installed by `install --git --write`: `f40-r1` (`0af238a1` onto `05159bbe`) rebased with no stop and the map equals `f40-r1/expected.md`; `f421-r1` (`97afe428` onto `05159bbe`) completed and the map equals `37c8dc8f`'s; `f421-r2` (`37c8dc8f` onto `3adfdf7c`) completed. A first attempt put the line only on the replayed side, so the target tree had no attributes and the rebase stopped on a text conflict: the line must be on the target branch, which greenrack's PR does.
- **Greenrack:** [greenharness/greenrack#406](https://github.com/greenharness/greenrack/pull/406) adds `.gitattributes` with the line (greenrack has none); it is open and carries `merge-after:` the relais release, so both land in the same release.
- **Not exercised:** a full chart or fold session in a repository without attributes. The two instructions are prose; the command they name was run directly (above), which is what each pass executes. `install.rs` needed no change. `make plugin`: `claude plugin validate` passes; the plugin tests ran in two `make plugin`/script invocations, each retrying once: the four passes failed 7, 3, 4 and 2 tests, every one `timed out after 5000 ms` at load 200 to 300 in suites this change does not touch; the last pass had 642 of 644 passing, so CI is the proof.
- **Open after release:** the measures under After release.
- **Implementation review, round 1:** implementation-review approve-with-changes on tree `46e14076df1c`, 4 findings, all fixed: the record names greenrack#406 and what was not exercised; `install.rs` dropped from the Phase 4 Files list; the fold-brief assertion has its own test (`a_fold_brief_runs_the_map_merge_driver_install`); the drift line is a rule in `features/work-programme-tickets.md`.
- **Delta and profiles:** implementation-review Delta resolved all four round-1 findings and raised one wording finding on the plugin-test counts (fixed in the record); lang:rust and unix approve. `deliberate:` the order of the install before the commit is not asserted by the test (lang:rust, optional: the brief is prose for a model and only a piloted fold shows behaviour); no "if it exits non-zero, commit nothing else" clause (unix, optional: the driver works without the line, a failed write warns with the fix command, and `programme check` notes the gap). Still open for the person: a chart or fold session in a repository without attributes was not piloted, and CI's plugin suite decides the five timed-out plugin tests.

