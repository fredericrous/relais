---
status: open
branch: prog/follow-ups/map-merge-driver
repos: [relais]
adrs: []
---
# A merge driver for programme maps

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

0. **The heading guard**, used in steps 1, 2 and 5. Any result that has a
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
6. To refuse: write the `git merge-file` output with markers to `%A`, using
   `%L`, `%S`, `%X` and `%Y`. Exit 1, with one stderr line per reason.

### Conflict shapes

`A` is `%A` and `B` is `%B`. In a rebase, `A` is main and `B` is the
branch.

| # | Shape (where seen) | Result |
|---|---|---|
| 1 | A and B each append different Decisions entries at the same gap (relais f133 r1: main adds f142…f160, branch adds f133; greenrack f421: main f411, branch f421) | Merged. A's run, then B's run, each in its own order. Matches `341db2783` and `37c8dc8f` byte for byte. |
| 2 | A and B add Decisions entries with the same key and the same text | Merged, kept once. |
| 3 | A and B add Decisions entries with the same key and different text (an id taken twice) | Refused: `key <id> added twice with different text; renumber one (programme check --with-ref)`. |
| 4 | One side edits a Decisions entry; the other side leaves it alone and adds entries | Merged: the edit, plus the additions. |
| 5 | Both sides edit the same Decisions entry differently, or one edits it and the other deletes it | Refused: `entry <key> changed on both sides`. |
| 6 | A and B each add new Handoff entries at the same gap in a newest-first log (greenrack f421: two `2026-12-17` paragraphs at the top) | Merged, newest first. On a date tie, B goes above A. Matches `37c8dc8f`. |
| 7 | Same as 6 in an oldest-first log (greengate follow-ups) | Merged, oldest first. On a date tie, A goes above B. |
| 8 | Same as 6 in a log of unknown direction | Merged only when the gap is the start of the section (read as newest-first) or the end (read as oldest-first). Otherwise refused: `handoff order unknown`. |
| 9 | One side rewrites a Handoff paragraph `P`; the other adds a dated line directly above `P`, with no blank line (greenrack f40: main rewrites `P` into four paragraphs, the branch adds `2026-12-14, filed f40 …` above it) | Merged. The rewrite is taken, and `X` becomes its own paragraph, placed by date in the log's direction: here after the `2026-12-15` paragraph, at the end. The `filed f35 …` text appears once, where the person's `2d224150` has it twice. |
| 10 | Both sides edit the same Handoff paragraph differently, or one deletes it and the other edits it | Refused: `handoff entry <date or first words> changed on both sides`. |
| 11 | Both sides replace the whole Handoff (relais's replace convention): each deletes the base paragraphs and writes its own | The identical deletions agree, and the two new runs merge as in row 6. Both handoffs are kept, newest first (open question 6). |
| 12 | Both sides change the same section other than these two (`Notes`, `Not yet specified`, `Out of scope`, `Destination`, `Goal anchor`), the front matter, or the text above the first heading | Refused: `section <name> changed on both sides`. |
| 13 | A heading is added, removed or renamed on both sides differently, or the result repeats a section (the `merge=union` damage) | Refused: `sections differ: <list>`. |
| 14 | A clean text merge (relais f133 second rebase `8f585ac64..341db2783` onto `320d31fc4`; greenrack f421 second rebase onto `3adfdf7c`; `fold-f421` `d88ccc4b`) | Unchanged: git's own clean result, exit 0. |
| 15 | CRLF on one side and LF on the other, or a file that is not UTF-8 | Refused: `line endings differ` or `not UTF-8`. |
| 16 | The driver panics or cannot read its inputs | Exits 2 or more without writing. The wrapper (see Install) then writes the text-merge markers. |

## How a refusal is reported

- `%A` holds the same markers git would have written, labelled with `%X`,
  `%S` and `%Y`, so a person resolves it the usual way.
- The driver exits 1. Git prints
  `CONFLICT (content): Merge conflict in <path>`, and the rebase stops as it
  does today.
- Above that, stderr names the path and each reason, one line each, for
  example:
  `relais programme merge-map: docs/programmes/follow-ups/map.md: refused: entry f142-… changed on both sides`.
- Each run appends one line to relais's events journal:
  `map_merge {path, result: merged|refused|text, reasons}`. That journal
  is the After-release measure.

## Install

- **Exit contract.**
  - Exit 0 means merged; `%A` holds the result.
  - Exit 1 means refused; `%A` holds the markers.
  - Any other exit means the driver failed. The configured command then
    runs git's text merge, so no exit leaves `%A` without markers. This
    covers a missing binary (127), a relais too old to have the subcommand
    (clap exits 2) and a panic (101).
- **The configured command.** It was probed with a missing binary, which
  produced markers:

  ```
  merge.programme-map.name = relais programme map
  merge.programme-map.driver = '<relais> programme merge-map %O %A %B %P %L %S %X %Y || { rc=$?; [ $rc -ne 1 ] && git merge-file --marker-size=%L -L %X -L %S -L %Y %A %O %B; exit 1; }'
  merge.programme-map.recursive = text
  ```

  - `recursive = text`: in a criss-cross merge the virtual ancestor is
    built by git's text merge, so the driver only ever sees real files.
  - `<relais>` is the absolute path of the installing binary, as greengate
    bakes its hook shims (open question 2).
- **Where it is written.** greengate writes its keys into the clone's
  common `.git/config` (`greengate.*`) and its hooks under `.git/hooks`,
  and `amont setup` offers repo or global scope. relais's
  `install --claude` already has a plan/apply shape (`--write`, `--user`).
  This plan reuses both:
  - `relais install --git` prints the three keys and the `.gitattributes`
    line it would add. `--write` applies them to the clone's common config;
    `--user` writes them to the user's global config instead. It is
    idempotent and rewrites a key whose value differs.
  - **Self-healing.** `relais programme claim`, and the drive pass before
    it launches a ticket, run the same project-scope write when the
    repository's `.gitattributes` names `merge=programme-map` and the
    driver key is missing or stale. Every ticket session therefore has the
    driver before its first rebase, on any host relais runs on. The write
    prints nothing when nothing changed, and one stderr line when it
    writes.
  - `relais doctor` reports the driver line for the current repository:
    present, stale (another path) or missing.
  - `relais programme check` notes a repository with maps whose
    `.gitattributes` lacks the line. It is a note, not a problem, so the
    exit code is unchanged.
- **The attributes line.** The line
  `docs/programmes/*/map.md merge=programme-map` lands in relais's
  `.gitattributes` in this change. The other 15 repositories with maps get
  it in Phase 4.

## Phases

- [ ] **Phase 1: the merge as a library.**
  - A pure `map_merge::merge(base, a, b) -> Merged | Refused(reasons)` in
    `greenlift-programme` (`programme/map_merge.rs`), with the shared
    section and fence cutter.
  - A `## Handoff appears twice` problem in `parse_map`.
  - Unit tests for every row of the table, plus the fixtures below.
- [ ] **Phase 2: the CLI.**
  - `relais programme merge-map <O> <A> <B> <P> [<L> <S> <X> <Y>]`. It runs
    `git merge-file -p` first, writes `%A` atomically, follows the exit
    contract and journals `map_merge`.
  - Its `--help` names the exit codes.
  - An integration test drives a real `git rebase` in a scratch repository
    with the configured command, for a merged case, a refused case and a
    missing binary.
- [ ] **Phase 3: the install.**
  - `relais install --git [--user] [--write]`, the self-healing write in
    `claim` and the drive pass, the `doctor` line and the `programme check`
    note.
  - The `.gitattributes` line in relais.
  - A release note fragment (`amont changelog new`).
- [ ] **Phase 4: the fleet.**
  - Add the attributes line to each repository with maps.
  - File one follow-up ticket per repository, or use one sweep (open
    question 3).
  - Re-run the three replays from each repository's own history.

## Verification

The fixtures are already extracted, with `git show` from the shas below
(path `docs/programmes/follow-ups/map.md` in each repository), into
[`2026-12-18-programme-map-merge-driver.fixtures/`](2026-12-18-programme-map-merge-driver.fixtures/).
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
| `f421-union` | greenrack | as `f421-r1` | | | `merge-file --union` output, fed back as `a`: it must refuse (two `## Handoff`) | 13 |

Plus synthetic cases for rows 2–5, 7, 8, 10–13, 15 and 16. Done when:

- `cargo test -p greenlift-programme map_merge` passes.
- The rebase integration test shows the three outcomes: merged and exit 0;
  refused with markers in the file and exit 1; missing binary with markers
  and the rebase stopped.
- A piloted run in a throwaway clone of greenrack, at `0af238a1`, with
  `relais install --git --write` and the attributes line:
  `git rebase 05159bbe` completes with no stop, and the map equals
  `f40-r1/expected.md`.

## After release

- Measure from the `map_merge` journal over 14 days: merged, refused and
  text counts, and the refusal reasons. If refusals of row 10 or 12 make up
  most of the stops, the next change is in how sessions write the map, not
  in the driver.
- Rollback: delete the `.gitattributes` line. Git falls back to the text
  merge.

## Open questions for the person

1. **Install scope.** The proposal is per clone, self-healed by relais
   (`claim` and the drive pass) and covering remote hosts. The alternative
   is one machine-wide line in the chezmoi `shared_config.toml`: simpler,
   but only on this Mac, and it needs your dotfiles. Or both.
2. **The relais path in the driver.** The proposal bakes the absolute path,
   as greengate's shims do, and `doctor` reports a stale one. The
   alternative is a PATH lookup of `relais`, which fails in a GUI git
   client without your PATH; the wrapper then falls back to text.
3. **The other 15 repositories.** The options are one follow-up ticket per
   repository, one greengate-fleet sweep, or having `relais programme`
   (chart or fold) add the line when it writes a map.
4. **Text merge first.** The proposal keeps git's clean result whenever
   there is one (row 14), and the driver acts only where git would stop.
   The alternative is to always use the structured merge.
5. **`git merge` instead of rebase.** That swaps A and B, so the branch's
   Decisions entries come first. The proposal accepts that, because rebase
   is the workflow. The alternative is to detect a rebase
   (`.git/rebase-merge`) and swap.
6. **Two replaced Handoffs (row 11).** The proposal keeps both, newest
   first, as asked ("keeping both sides"). This conflicts with
   worktree-task's "replace the map's `## Handoff` section". The
   alternative is to refuse when both sides delete base Handoff paragraphs.
7. **Format change in row 9.** An entry written without a blank line gets
   one when the paragraph it was attached to has been rewritten.
8. **greenrack text in relais.** The fixture sidecar copies greenrack map
   text into relais, and Phase 1 commits it under `crates/`. Before Phase 1
   pushes, compare the two repositories' visibility
   (`gh repo view <repo> --json visibility`). If relais is more public
   than greenrack, keep only trimmed or synthetic copies.

## Not verified yet

- Rows 1 and 6 match the person's resolutions byte for byte only in a
  Python replay of these rules. No driver has been written or run.
- `merge.programme-map.recursive = text` (the criss-cross case) was not
  probed. Of the wrapper line, only the missing-binary path was probed.
- The entry grammar was not run over the 47 maps; only an awk census
  was. That includes the adjacent dated lines and the wrapped dates it
  claims to handle.
- The self-healing config write from `claim` and the drive pass was not
  probed, including parallel launches racing on `.git/config.lock`.
