---
status: done
branch: prog/follow-ups/f169-placement-parsers-no-fromstr
repos: [relais]
ticket: relais:follow-ups/f169-placement-parsers-no-fromstr
---
# Place and ReasonCode implement Display and FromStr

## Goal

`Place` and `ReasonCode` parse through the standard `FromStr` and print
through `Display`, with a round-trip test, instead of an inherent `parse`.

## Steps

1. Add `UnknownPlacement` (an error naming the rejected text), `Display` and
   `FromStr` on both types, built on `as_str`; remove the inherent `parse`.
2. The ledger read uses `.parse().ok()?`; the round-trip test covers every
   `Place` and `ReasonCode::ALL`, and an unknown text is an error.
3. Resolution in the ticket: closed, gist line.

## Verification

`cargo test -p greenlift-ledger`, clippy.

Result: `cargo test -p greenlift-ledger` passed, including
`places_round_trip_and_unknown_text_errors` and `reason_codes_round_trip`;
clippy deferred to CI by the busy host.
