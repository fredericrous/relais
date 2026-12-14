---
status: done
branch: prog/phase8-learner/t15-bash-written-files
repos: [relais]
adrs: []
programme: docs/programmes/phase8-learner
ticket: relais:phase8-learner/t15-bash-written-files
plan-id: p-01M9S72P6DG3PF1Z8BFBRHVAPG
---
# A task's files include the paths its Bash commands plainly write

## Review panel

👉 **Decide:** none — approve if a Bash command's plainly stated write targets should count as the task's files.
📍 relais · 1 phase · 1 step for you · next: Phase 1. Panel: backend, lang:typescript, unix, tui (sonnet).
**Changed by review:** heredoc pre-pass, redirection and operand rules, the success guard, a 64-path cap, Verification.
**Verdicts:** round 2: 3 approve-with-changes (medium or low, 9 carried), 1 approve; words 438 → 743 (×1.70, from correctness fixes); remove 0, merge 1.

## Picture

```
 Bash: (cd /w/wt && sed -i s/a/b/ x.ts > out.txt)   session cwd: /w
            |
   bashWrittenPaths(command, cwd)
            |
   dir /w -> cd -> /w/wt
   x.ts    -> /w/wt/x.ts      (sed -i operand)
   out.txt -> /w/wt/out.txt   (redirection)
            |
   task.files += absolute paths   (as an Edit's file_path is)
   python3 -c ... -> nothing recorded; task stays maybeWrote (unknown)
```

A succeeded Bash command's stated write targets join the task's files.

## Goal

`files_json` holds only what Edit and Write touch, so a revert of a file the
task wrote with `sed -i`, `tee` or a redirection finds no overlap (t13: 7 of
14 new `revert` rows name files the task never recorded). Gate 4's miss bound
reads `files_json`; it must see these files. What it cannot see keeps the
task `unknown`; counting that is the live-count follow-up.

## Decision (the one rule)

Record Bash-written paths where the command states them:

- an output redirection target: `>`, `>>`, `>|`, `&>`, `N>`, `N>>`; not
  `<`, `>&N`, `>&-`, `>(…)`, and not `/dev/*`;
- `tee [-a] <files>` and `touch <files>`;
- `sed -i … <files>`: the script operand is skipped (the first non-option
  unless `-e`/`-f`); a `-i.bak` backup is not recorded;
- `cp`/`mv`: the last operand; a destination ending in `/`, or `-t DIR`,
  records nothing. A `mv` source is not recorded.

Heredocs are cut by a pre-pass before `shellItems` (which returns undefined
on `<<` and a lone `&`): `<<`, `<<-`, quoted or bare delimiter, the
command's own tail kept; an unterminated heredoc or a `<<<` records nothing.
Paths are made absolute against the command's own directory (`cd`, subshell
restored on `)`; a `cd` it cannot resolve makes the directory unknown and
relative paths are skipped; a `cd` in a pipeline is ignored), so they hash as
an Edit's file does. A word with `$`, a backtick, `~` or a glob is skipped.

Everything else `mayWrite` flags (`python3 -c`, formatters, `perl -i`,
`git apply`, scripts) stays unknown. Extraction never clears `maybeWrote`:
the task keeps it, so its label stays `unknown`, never `answered`.

Only a call that succeeded records, by `noteRevert`'s guard (not
`run_in_background`, not `deny`, not `isError`), for the main task and for a
subagent's alike, and after `noteRevert` has read `task.files`. A segment
after `&&`/`||` may not have run; that over-record is accepted and pinned by
a test. Paths are deduped (an Edit and a Bash write to one file are one
entry) and capped at 64 per task. A Bash write adds to `task.files` and to
open correction windows; it sets neither `hasEdit` nor `editedSinceCheck` and
triggers no scope growth.

## Changes

- `claude-plugin/hooks/router.ts`: `shellItems` keeps output-redirection
  targets on its `words` items (`writes`); `bashWrittenPaths(command, cwd)`;
  `withBashFiles`.
- `claude-plugin/hooks/routing.ts`: `onToolResult` folds them in.
- `claude-plugin/tests/router.test.ts`: the cases below.
- t15 Resolution; a dated follow-up ticket for the live count.

## Verification

- `(cd /w/wt && sed -i s/a/b/ x.ts > out.txt)`, cwd `/w` -> `/w/wt/x.ts`,
  `/w/wt/out.txt`.
- `cat > f <<'EOF' … EOF`, `cat <<EOF > f`, `<<-EOF`, an unterminated
  heredoc (nothing), `2>&1`, `>&2`, `2> e.log` (`/w/e.log`), `> /dev/null`.
- `sed -i -e s/a/b/ x`, `sed -i.bak s/a/b/ x`, `tee -a f`, `touch -r ref f`,
  `cp a b`, `cp a dir/`, `mv a b`.
- `echo > "$F"`, `> ~/x`, `> *.txt`, an unresolvable `cd` then a relative
  path -> nothing; `cd /a && … ; (cd /b && > y) ; > z` -> `/b/y`, `/a/z`.
- `python3 -c 'open("f","w")'` -> no file, `maybeWrote` true.
- A call with `isError`, `deny` or `run_in_background` -> `task.files`
  unchanged; a subagent call lands on its own task; a command that writes
  and reverts one file is not self-matched; an Edit and a Bash write to one
  file dedupe; 70 `touch` paths stop at 64.
- Existing `revertedPaths` tests still pass after the `shellItems` change.

## Phases

- [x] Phase 1 — extractor, fold, tests, the ticket Resolution and the dated
  live-count follow-up: `claude-plugin/hooks/router.ts`,
  `claude-plugin/hooks/routing.ts`, `claude-plugin/tests/router.test.ts`,
  `docs/programmes/phase8-learner/t15-bash-written-files.md`

### 🧑 Your steps
- `/plugin` reinstall of relais after the next release, so the hooks carry
  the rule; the live count measures only rows written after it.

## Non-goals

No Rust, ledger or wire change. No parsing of interpreter code. The live
count after install is a follow-up: the plugin carrying the rule is not
installed yet, so t15's Resolution cannot hold it.

## Code review

- relais: backend, lang:typescript, unix (tui left out: no output a person reads)

## Full reviews (reference)

- backend: approve-with-changes; carried: quote-blind heredoc pre-pass test
  (`echo '<<EOF' > f`), a cwd-walk parity test, the past-cap rule.
- lang:typescript: approve-with-changes; carried: a 9-file Bash write leaves
  scope unchanged, `cp a dir` records noise, the cap counts Bash paths only,
  the cap applies to correction windows.
- unix: approve; carried: `&>>` listed, `touch -r/-t/-d` values skipped, the
  `mv` source is a known miss for the follow-up, a `sed -i` then `git
  checkout` across calls test.
- tui: approve; no person-facing output.
- codex: not installed.

## Implementation review

- implementation-review: approve (rounds 1-3); fixed: the fold lost on check evidence, the `run_in_background` guard, `>(…)`, weak tests.
- backend, lang:typescript, unix (tree 9a7723c9): approve-with-changes, lows only, all `deliberate`.
- deliberate: warmRoot on the first written directory only; `bashFiles` beside `files` (t16 may derive it); `>&file`, `touch -- -f`, `$((1<<3))`, `sed -i -e p p` are safe under-records or noise; prettier/ternary style.
- Verification: the plugin tests for every row pass (`claude plugin test`); the other 25 failures there are 5000 ms timeouts under host load, none in the changed code.

<!-- panel: repos=relais reviewers=backend,lang:typescript,unix,tui body-sha=35b5628e8474 -->
