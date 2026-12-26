+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Reuse checkout_of in fleet_claim test setup

## Question

`crates/greenlift/tests/fleet_claim.rs` repeats its three setup steps for the
`check out` directory (the one added by dandy-coyote, #1498) instead of calling
`checkout_of` with a name parameter. Low finding from the implementation review,
left unfixed.

## Look at

- `crates/greenlift/tests/fleet_claim.rs`, the directory setup of
  `a_shared_state_with_no_shared_key_is_refused_with_the_next_command`.
- `checkout_of` in the same test file.

## Answer looks like

`checkout_of` takes the directory name, the repeated setup is replaced by a call
to it, and the test still asserts the quoted `next:` form.
</content>
