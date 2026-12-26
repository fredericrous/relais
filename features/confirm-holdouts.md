---
id: confirm-holdouts
code:
  - crates/greenlift-admission/src/holdout/confirmation.rs
  - crates/greenlift-admission/src/holdout/fingerprint.rs
  - crates/greenlift/src/cli/trust.rs:trust_holdouts
---
# Confirm a holdout at the commit and fingerprint shown

## Scenarios

### cli:greenlift trust holdouts

**Trigger.** A person reviews the holdouts the store declares, or confirms one at the sha and fingerprint printed.
**Outcome.** The holdouts are listed, or the named one is confirmed at the printed commit and fingerprint.

### tool:trust_holdouts

**Trigger.** The model calls the tool after a run reported an unconfirmed holdout, and the person is asked.
**Outcome.** The person is asked and the holdout is confirmed only on their answer; in a bypass session nothing is asked and nothing is confirmed.

### plugin:classic.UserPromptSubmit

**Trigger.** A person submits a prompt and the session's permission mode is read again.
**Outcome.** The next holdout call asks the person, or in a bypass session leaves the holdouts unconfirmed, by the mode now in force.

## Rules

- Only a person confirms a holdout; a run cannot confirm one.
- A bypass session confirms no holdout: an unconfirmed one attached automatically is skipped, and one the contract names blocks the run as unconfirmed.
- A holdout is confirmed at the exact commit and fingerprint printed to the person.
- A holdout that changed since its confirmation is shown again as changed and is not attached until the person confirms it again.
- Listing the holdouts a store declares changes nothing.

## Notes

The person reviews the new or changed holdouts a store declares and confirms each at the exact commit and fingerprint shown.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift trust holdouts`: -
- `tool:trust_holdouts`: -
- `plugin:classic.UserPromptSubmit`: -
