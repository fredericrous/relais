---
id: confirm-holdouts
code:
  - crates/relais/src/holdout/confirmation.rs
  - crates/relais/src/holdout/fingerprint.rs
  - crates/relais/src/cli/trust.rs:trust_holdouts
---
# Confirm a holdout at the commit and fingerprint shown

## Scenarios

### cli:relais trust holdouts

**Trigger.** A person reviews the holdouts the store declares, or confirms one at the sha and fingerprint printed.
**Outcome.** The holdouts are listed, or the named one is confirmed at the printed commit and fingerprint.

### tool:trust_holdouts

**Trigger.** The model calls the tool after a run reported an unconfirmed holdout, and the person is asked.
**Outcome.** The person is asked and the holdout is confirmed only on their answer.

## Rules

- Only a person confirms a holdout; a run cannot confirm one.
- A holdout is confirmed at the exact commit and fingerprint printed to the person.
- A holdout that changed since its confirmation is shown again as changed and is not attached until the person confirms it again.
- Listing the holdouts a store declares changes nothing.

## Notes

The person reviews the new or changed holdouts a store declares and confirms each at the exact commit and fingerprint shown.

After, per Scenario (the source of `depends_on`):

- `cli:relais trust holdouts`: -
- `tool:trust_holdouts`: -
