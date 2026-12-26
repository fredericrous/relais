# Reviews: migrate moves greenbelay owner records

## Round 1 (body 341daba1b17e), all approve-with-changes

- architect (65k, 74 s): globs behind `includeIf` missed (high); key case against the chezmoi render.
- backend (55k, 97 s): `move_dir` succeeds without its symlink (high); scratch `HOME` does not isolate git (high); `includeIf`; a rerun must keep the first record; a doctor row; drop the system-scope refusal; the picture lacks the template.
- lang:rust (50k, 107 s): `Layout` must isolate tests (blocking); `--get-regexp` exits 1 on no match (high); values, not bytes; a doctor test; the link check.
- po (34k, 47 s): check the chezmoi render after migrate. Two edits to raw-fabric's and acid-garden's tickets were rejected: a ticket session edits no other ticket, so they are leftovers for the fold.
- tui (46k, 29 s): the "directory is back" fix loops without `ln -s` (high); `chezmoi update`; a line per value; the pasted fix; doctor wording.
- unix (42k, 40 s): exit 1 and `-z` (high); check the result of move and unmove (high); bytes; a revert under another `CLAUDE_CONFIG_DIR`.

## Round 2 (body 26a4179dd4d7)

- architect, lang:rust, po, tui, unix: approve, every finding resolved.
- backend (42k, 27 s): approve-with-changes: an interrupted state with both directories had no way out (high). Applied.
- codex (high effort): approve on body aa5ac63cfb5d.
- backend on body aa5ac63cfb5d (22k, 9 s): approve.

## Carried into implementation

- Include paths: expand `~`, resolve a relative one from the including file, skip a missing file, visit each once; test each.
- A revert reads the file first: `--replace-all` appends when nothing matches.
- The both-directories refusal covers `config-dir` and `state-dir` too, since the shared move now checks its result.
- The picture says six existing steps; there are five kinds.

## Implementation review, round 1 (tree f93e03344917): open findings

- implementation-review (opus, 163k, 131 s): blocking: Verification has no Actuals and the hook check is not proved; `plan_dir` (`mod.rs:582`) and `replace` (`globs.rs:256`) answer through output parameters; `_ => None` on `Step` in `intend` (`mod.rs:862`). Low: a done step whose old directory is back while the new one is missing prints "nothing to move".
- backend (sonnet, 105k, 116 s): on a machine that never had relais, a leftover glob or `ticket/relais` is checked as relais's and the fix names `relais orchestrator stop` (`mod.rs:553`); a revert with the git config missing drops the journal entry; two failure paths untested (a failing git write, a revert on an unreadable config).
- lang:rust (sonnet, 63k, 73 s): the same `_ => None`; `Journal::load` should reject a recorded value that `renamed` does not know; a non-UTF-8 path in a step name parses back as another one.
- unix (sonnet, 81k, 58 s): the same done-step gap: refuse it with doctor's command.
- tui (sonnet, 64k, 42 s): the refusal for an existing `ticket/greenlift` blames greenlift and offers removal, though greenbelay wrote it; doctor's "unfinished" line comes before the real fix; step lines too long, "moved" for a rewrite; the unreadable-config message.
