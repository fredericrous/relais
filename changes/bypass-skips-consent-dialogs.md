In a `--dangerously-skip-permissions` session (permission mode `bypassPermissions`), relais opens no setup dialog and writes no grant (ADR-0016).
- **Admission:** the plugin starts `relais run` with `RELAIS_PERMISSION_MODE=bypassPermissions`. A repository with no grant is admitted for that run only, recorded as `trust_status = bypass_session`, and nothing is written to `machine.toml`.
- **`mcp__relais__onboard`:** takes "Use these checks" and commits `relais.toml`, but asks no trust question.
- **`mcp__relais__trust`:** asks nothing and grants nothing.
- **`mcp__relais__trust_holdouts`:** confirms nothing. Attached holdouts are skipped, and named ones block.

A later normal session in the same repository is asked as before. A repository with no detected check still asks for a command.
