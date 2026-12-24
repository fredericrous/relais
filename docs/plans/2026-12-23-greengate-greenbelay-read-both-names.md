---
status: done
branch: prog/relais-modularise/pale-glen-greengate-and-greenbelay-read-both-names
repos: [greengate, greenbelay, chezmoi, relais]
ticket: relais:relais-modularise/pale-glen-greengate-and-greenbelay-read-both-names
adrs: [decisions:ADR-0073]
plan-id: p-01MAJF2N1JE56AZV7PCQJ9MGW8
---

# greengate and greenbelay read both names

## Review panel

👉 **Decide:** none — approve if matching both spellings in code, with no shared alias table, is enough.
📍 greengate, greenbelay, chezmoi · 2 releases · next: Phase 1. Panel: backend, lang:rust, unix, tui (sonnet); ⚠ codex: usage limit.
**Changed by review:** chezmoi matcher block added; toml fallback only when absent; precedence and export tests.
**Verdicts:** 4 approve-with-changes, twice; 7 carried; words 832 → 1067 (×1.28, fixes of wrong or unverifiable statements).
📄 Full reviews: [2026-12-23-greengate-greenbelay-read-both-names.reviews.md](2026-12-23-greengate-greenbelay-read-both-names.reviews.md)

## Goal

Before relais is renamed (step 1 of t34's order of the cut), greengate and
greenbelay read both the `relais` and the `greenlift` spelling of every name
in t34's table that they read, and both are released and installed. Skipped,
greenbelay's relais rules stop firing with no error when the ids change.

## Picture

```
 name a program reads          today            after this ticket
 ----------------------        -------------    ----------------------------
 relais / greenlift  ----+
   env, MCP ids, agents, |     greengate  ---->  reads either spelling
   plugin messages,      +---> greenbelay ---->  reads either spelling
   CLI verbs, toml,      |
   repo name in keys ----+     relais     ---->  unchanged (writes `relais`)
```

greengate and greenbelay learn the new spelling first, so relais can change
what it writes later without a rule going quiet.

## Behaviour

The new spelling is the old one with `relais` replaced by `greenlift` (and
`RELAIS_` by `GREENLIFT_`). Where both are present, `greenlift` wins. Nothing
greengate or greenbelay reads today stops being read.
These two tools are outside readers of relais's names (ADR-0073, the
hard-rename branch t34 took): the old spelling is what is written today, so
reading it prints no warning.

Census of names each tool reads in production code (comments and test
modules excluded):

| Tool | Name read | Where |
|---|---|---|
| greengate | `RELAIS_SESSION_ID` | `greenharness-slots` `SESSION_ENVS` |
| greenbelay | `mcp__relais__run`, `__decide`, `mcp__relais__*` | hook matcher and payload, `clear_boundary`, its export, `plan_time` |
| greenbelay | plugin message frame, `Started relais run`, `relais run <id> finished:`, `relais exited` | `clear_boundary` and its export |
| greenbelay | agents `relais-reviewer-*`, `relais-review` | `read_unbounded_large` |
| greenbelay | commands `relais programme …`, `status`, `events`, own-tool name | `foreground_poll`, `survey_trimmed`, `output_audit` |
| greenbelay | `relais.toml` | `greenbelay worktree` bootstrap |
| greenbelay | repo name `relais` in `ticket:` keys and `repos` | programme push pass |

Read by neither, so no change: `relais.toml` in greengate; state and config
directories; `.relais/`; `refs/relais/*`; the markers. greengate's slot
marker `held:<lease>` does not name its writer, so t34's "greengate reads
both" for the marker writer holds already; the hint `relais 0.96` names a
release that is out and stays.

## Phases

### Phase 1 — greengate (one PR) ✔

- `crates/greenharness-slots/src/lib.rs`: `SESSION_ENVS` gains
  `GREENLIFT_SESSION_ID` before `RELAIS_SESSION_ID` (array length 3 → 4; the
  only consumers of the constant are in greengate). Update the `session_id` doc
  comment, which states the order. Test: each of the two
  names alone yields the session; both set yields the greenlift one.
- `crates/greengate-runtime/src/slot_cmd.rs`: the hint test expects the new
  list. `crates/greengate/tests/it/slot_run.rs`: also remove
  `GREENLIFT_SESSION_ID` where it removes the others.
- A `changes/` fragment.

### Phase 2 — greenbelay (one PR) ✔

- `crates/greenbelay-guard/src/rules/relais_run_forks.rs`, `payload.rs`,
  `settings.rs`: both run tools; `install` adds a second matcher block for
  `mcp__greenlift__run` and leaves the relais block as it is.
  `tests/settings_merge.rs` follows.
- `crates/greenbelay-process/src/clear_boundary.rs`,
  `clear_boundary_export.rs`: tool names and the four message phrases in both
  spellings; the export keeps the spelling it saw. Test: exporting a
  `greenlift` transcript keeps its phrases and tool names, and replays to the
  same verdict and pending-run count as the original.
- `crates/greenbelay-process/src/plan_time.rs`: both MCP prefixes.
- `crates/greenbelay-guard/src/rules/read_unbounded_large.rs`: both reviewer
  agent names.
- `crates/greenbelay-guard/src/rules/foreground_poll.rs`: both spellings; the
  remedy names the one the command used, in the run and the programme wait.
  The `relais 0.115 or newer` floor is printed for `relais` only. Test each
  printed remedy.
- `rules/survey_trimmed.rs`, `output_audit.rs`: greenlift entries.
- `crates/greenbelay-process/src/worktree.rs`: `greenlift.toml`, and
  `relais.toml` only when `greenlift.toml` is absent (one that exists but
  cannot be read is "declared but unreadable"); the diagnostic names the file
  that was read.
- `crates/greenbelay-process/src/programme.rs`: in the push pass, `relais`
  and `greenlift` are one repository name, both for `<map-repo>` (name match
  and sibling directory) and for the ticket's `repos`.
- Precedence tests with both present: `greenlift.toml` over `relais.toml`, and
  the `greenlift` sibling checkout over the `relais` one (`greenlift` is tried
  in both parent directories before `relais`).
- A test per name read, in both spellings; `CHANGELOG.md` entry per the
  repository's convention.

### Phase 3 — release and install ✔

- Version files of each repository (`Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`). Release greengate and greenbelay with the `tag-release` skill, upgrade the
  installed binaries from the tap, run `greenbelay install`, and check the
  versions and the new matcher block in `~/.claude/settings.json`.
- chezmoi (one PR): `dot_claude/settings.json.tmpl`, which renders `.claude/settings.json`, gains the same `mcp__greenlift__run` block beside the relais one, so
  `chezmoi apply` does not remove it. Check: `chezmoi cat ~/.claude/settings.json`
  renders both. No `chezmoi apply` here: the live files already differ from the
  source for reasons outside this ticket, and apply would overwrite them.

### Phase 4 — close the ticket (relais PR) ✔

- `docs/programmes/relais-modularise/pale-glen-greengate-and-greenbelay-read-both-names.md`: Resolution, `status = "closed"`, `gist:`; this plan `done`.

## Verification

| Check | Expected | Actual |
|---|---|---|
| `session_from` given `GREENLIFT_SESSION_ID=g`, then `RELAIS_SESSION_ID=r`, then both | `g`, `r`, `g` | `cargo test -p greenharness-slots session_`: 4 passed |
| each census row's input (tool name, message, agent, command, toml file, repo key) in the greenlift spelling | the same verdict as the relais spelling | one test per row, each asserting the relais verdict for the greenlift input: tool names `relais_run_forks_advises_the_same_on_the_greenlift_tool`, `a_relais_or_greenlift_tool_call_is_waited_on`; messages `a_greenlift_transcript_reads_as_the_relais_one`, `a_greenlift_transcript_exports_with_its_names_and_replays_the_same`; agents `reviewer_kinds_are_named_and_near_misses_are_not`; commands `each_run_and_programme_wait_names_the_spelling_the_command_used`, the greenlift cases of `survey-trimmed.cases` and the `output_audit` tests; toml `greenlift_toml_is_read_as_relais_toml_and_wins_over_it`; repo key `relais_and_greenlift_are_one_repository_in_a_tickets_repos`, `the_greenlift_sibling_wins_over_the_relais_one`. Green in greenbelay #649's CI, which runs the whole suite, the signal tests included |
| released binaries: a `mcp__greenlift__run` PreToolUse payload on `greenbelay hook` in a primary checkout | same advice as `mcp__relais__run` | greenbelay 6.38.0: both payloads got the same `relais-run-forks` advice |
| with every host slot held, `GREENLIFT_SESSION_ID=x greengate slot run -- true` with the other session variables unset | the wait row names session `x` | greengate 6.25.1: given `GREENLIFT_SESSION_ID=pale-glen-x`, the wait row reads `"session":"pale-glen-x"`, `"reason":"full"` |
| `greengate --version`, `greenbelay --version` | the new releases | greengate 6.25.1, greenbelay 6.38.0; `~/.claude/settings.json` holds the `mcp__greenlift__run` block |

## Non-goals

- No change to relais, skills, grh or homelab, and none to chezmoi beyond the
  matcher block in Phase 3 (patchy-bridge and later tickets).
- No removal of an old spelling (acid-garden).
- greenbelay's own ticket-owner records and `denyAgents` globs: runtime state
  and user config that `greenlift migrate` must move. t34's table has no row for
  the owner records, so the closing report lists it as a leftover to file.
- Messages greenbelay prints that advise a `relais …` command stay until the
  cut: the `relais` copy still runs. So does prose naming relais, also when
  shown for a greenlift call.

## Code review

- greengate: backend, lang:rust (unix, tui left out: no output change but one hint list; architect: no new module)
- greenbelay: backend, lang:rust (unix, tui left out: advice text echoes the command's own spelling; architect: no new module)
- chezmoi: none — no change was needed (see the Decision log)
- relais: none — markdown only

## Decision log

- decided-by: agent (ADR-0080): both spellings are matched in code, with no
  configuration and no shared alias table, because acid-garden deletes them.
- The chezmoi phase needed no change: patchy-bridge had already made the
  matcher `mcp__(relais|greenlift)__run` (dotfiles #84). `greenbelay install
  --write` added the two exact blocks to the live settings; Claude Code runs an
  identical handler once. Checked: `chezmoi cat ~/.claude/settings.json` from
  dotfiles `origin/main` renders `"matcher": "mcp__(relais|greenlift)__run"`.
- greengate v6.25.0 was tagged and never published: main's CI signed nothing
  for macOS, because a lone `attest-result-*` artifact unpacks with no
  directory and the signing plan ignored it. decided-by: agent (ADR-0080): fix
  the signer (greengate #865) and release 6.25.1, rather than move the tag.
  `CI_PR_PROOF_REUSE=off` was set to try a plain rerun, which could not work,
  and removed again.
- A post-merge platform review found that fix let a lone artifact name another
  gate; greengate #868 downloads each gate's result by exact name.

<!-- panel: repos=greengate,greenbelay,relais reviewers=backend,lang:rust,unix,tui body-sha=8eaca8c067eb -->
