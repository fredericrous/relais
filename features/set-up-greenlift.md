---
id: set-up-greenlift
code:
  - crates/greenlift/src/doctor/
  - crates/greenlift/src/install/
  - crates/greenlift/src/cli/install.rs
  - crates/greenlift/src/cli/doctor.rs
  - crates/greenlift-verify/src/repo/detect.rs
  - crates/greenlift/src/adapter/claude.rs
  - claude-plugin/hooks/consent.ts
---
# Set greenlift up in a repository and on a machine

## Scenarios

### cli:greenlift doctor

**Trigger.** A person asks for a diagnosis of the environment, integrations, coordinator, ledger and registry.
**Outcome.** Each component is reported healthy or failing with the step that fixes it. A tick stale because relais state is not migrated names `greenlift migrate --dry-run`, not a restart.

### cli:greenlift init

**Trigger.** A person asks for a greenlift.toml policy for this repository, written or proposed from its own files.
**Outcome.** A greenlift.toml is proposed, or written when asked, from the repository's own files.

### cli:greenlift install

**Trigger.** A person asks to install the Claude Code integration, previewed first.
**Outcome.** The integration is previewed, then installed when confirmed.

### cli:greenlift uninstall

**Trigger.** A person asks to remove the owned, unchanged integration artifacts.
**Outcome.** Only the artifacts greenlift owns and that are unchanged are removed.

### tool:onboard

**Trigger.** The model calls the onboard tool after a run reported no policy.
**Outcome.** The person is offered a policy for the repository, or in a bypass session its proposed checks are taken without a dialog, and the run can be retried.

### plugin:classic.UserPromptSubmit

**Trigger.** A person submits a prompt and the session's permission mode is read again.
**Outcome.** The next onboard call asks the person, or in a bypass session takes the proposed checks without a dialog, by the mode now in force.

## Rules

- An existing policy file is never overwritten, and a proposed policy is previewed and written only with --write.
- An integration artifact is removed only when greenlift owns it and it is unchanged.
- The diagnosis names every failing component and the step that fixes it.
- The install is previewed before it changes any machine setting.
- A repository with no policy is offered a proposal drawn from its own files.
- In a bypass session the proposed checks are taken without a dialog and the policy is committed, but no trust grant is written; a repository with no proposed check is still asked for a command.

## Notes

Set greenlift up in a repository and on a machine: propose and write the policy, install or remove the Claude Code integration, and diagnose the installation.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift doctor`: -
- `cli:greenlift init`: -
- `cli:greenlift install`: -
- `cli:greenlift uninstall`: -
- `tool:onboard`: run-a-task-verified
- `plugin:classic.UserPromptSubmit`: -
