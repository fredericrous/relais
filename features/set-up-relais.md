---
id: set-up-relais
code:
  - crates/relais/src/doctor/
  - crates/relais/src/install/
  - crates/relais/src/cli/install.rs
  - crates/relais/src/cli/doctor.rs
  - crates/greenlift-verify/src/repo/detect.rs
  - crates/relais/src/adapter/claude.rs
  - claude-plugin/hooks/consent.ts
---
# Set relais up in a repository and on a machine

## Scenarios

### cli:relais doctor

**Trigger.** A person asks for a diagnosis of the environment, integrations, coordinator, ledger and registry.
**Outcome.** Each component is reported healthy or failing with the step that fixes it.

### cli:relais init

**Trigger.** A person asks for a relais.toml policy for this repository, written or proposed from its own files.
**Outcome.** A relais.toml is proposed, or written when asked, from the repository's own files.

### cli:relais install

**Trigger.** A person asks to install the Claude Code integration, previewed first.
**Outcome.** The integration is previewed, then installed when confirmed.

### cli:relais uninstall

**Trigger.** A person asks to remove the owned, unchanged integration artifacts.
**Outcome.** Only the artifacts relais owns and that are unchanged are removed.

### tool:onboard

**Trigger.** The model calls the onboard tool after a run reported no policy.
**Outcome.** The person is offered a policy for the repository, or in a bypass session its proposed checks are taken without a dialog, and the run can be retried.

### plugin:classic.UserPromptSubmit

**Trigger.** A person submits a prompt and the session's permission mode is read again.
**Outcome.** The next onboard call asks the person, or in a bypass session takes the proposed checks without a dialog, by the mode now in force.

## Rules

- An existing policy file is never overwritten, and a proposed policy is previewed and written only with --write.
- An integration artifact is removed only when relais owns it and it is unchanged.
- The diagnosis names every failing component and the step that fixes it.
- The install is previewed before it changes any machine setting.
- A repository with no policy is offered a proposal drawn from its own files.
- In a bypass session the proposed checks are taken without a dialog and the policy is committed, but no trust grant is written; a repository with no proposed check is still asked for a command.

## Notes

Set relais up in a repository and on a machine: propose and write the policy, install or remove the Claude Code integration, and diagnose the installation.

After, per Scenario (the source of `depends_on`):

- `cli:relais doctor`: -
- `cli:relais init`: -
- `cli:relais install`: -
- `cli:relais uninstall`: -
- `tool:onboard`: run-a-task-verified
- `plugin:classic.UserPromptSubmit`: -
