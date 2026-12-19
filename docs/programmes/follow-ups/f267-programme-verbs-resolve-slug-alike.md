+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Every `relais programme` verb resolves a slug the same way

## Question

On 2026-12-19, from inside the relais repository: `relais programme claim follow-ups <id>` and `launches follow-ups` accepted the bare slug; `relais programme rearm follow-ups` exited 2 with "slug names several programmes" and a list of thirteen names such as `0a380a6b1639-follow-ups`; `relais programme check follow-ups` exited 2 with "not a programme directory" and wanted `docs/programmes/follow-ups`.

Should every verb take the same forms: a bare slug resolved in the current repository first, `<repo>:<slug>` from anywhere, and a path? What does the ambiguity message print in place of hashed state names?

## Look at

- `crates/relais/src/cli/programme.rs` and `crates/relais/src/cli/programme/`: how `claim`, `launches`, `rearm`, `check`, `drive` and `relaunch` each turn their argument into a map.

## Answer looks like

One resolver used by every verb, with a test per form (bare slug inside a repository, `<repo>:<slug>` outside, a path), and an ambiguity message that names repositories. Or a Resolution listing the verbs that must differ and why.
