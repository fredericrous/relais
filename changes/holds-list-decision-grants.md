`greenlift programme holders` can show live decision grants, as rows of kind `decision`. Upgrade every node before a primary reports one: an older greenlift cannot decode the kind.
A primary that does not yet list decision grants shows none even with `complete: true`, so an absent `decision` row does not prove that no grant is held.
For implementers of the shared state: the new `ResourceId::Decision` and `HoldKind::Decision` variants break exhaustive matches, and `conformance::a_primary_lists_decision_grants` checks the listing.
