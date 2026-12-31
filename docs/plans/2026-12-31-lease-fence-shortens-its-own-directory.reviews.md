# Reviews

## Full reviews (reference)

Round 1: backend approve-with-changes (54k, 123 s): existing test pins the literal
cwd; old-hook claim; input not repeatable; child example. lang:typescript
approve-with-changes (36k, 50 s): untested rules; docs scope. tui
approve-with-changes (29k, 29 s): short causes keep the path; safe.directory
command stays pasteable. unix approve-with-changes (32k, 38 s): boundary too
loose.

Round 2: all four approve-with-changes (23k, 22k, 16k, 15k; under 30 s each).
Codex approve-with-changes.

Carried into implementation:
- the negative cases use causes over 160 characters, so the matcher runs
  (backend); guard cases pass on both hooks (backend); D is 58 characters (backend);
- the path after `safe.directory ` stays literal, bare or quoted, with a test
  (lang:typescript, tui, unix); a long path can still shorten that command (tui);
- a `cwd` no longer than `<cwd>` is left alone, so a substitution never makes the
  cause longer (codex).
