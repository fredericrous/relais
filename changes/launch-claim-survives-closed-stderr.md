`greenlift programme launch` with a closed stderr no longer panics while it hands
over or releases the ticket's claim: the claim is released where it would be with
stderr open, and the exit code is the same.
