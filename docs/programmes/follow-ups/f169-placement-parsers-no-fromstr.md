+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The placement types have an inherent parse, not FromStr

## Question

Filed from t40's final answer (PR #1003). `Place::parse` and `ReasonCode::parse` (`crates/greenlift-ledger/src/placement.rs:34` and `:87`) are inherent functions, so the text form is parsed through one shared entry point per type but not through the standard `FromStr` trait. Rated low and left as is.

Should both implement `FromStr` (with `Display` round-trip), or does the inherent `parse` suffice?

## Look at

- `greenlift-ledger` `placement`: `Place::parse`, `ReasonCode::parse`, and their display text (t08's nine codes).
- Every caller of those `parse` functions.

## Answer looks like

Either `FromStr` on both with a round-trip test, or a Resolution that says the inherent `parse` stays and why.

## Resolution

gist: `Place` and `ReasonCode` implement `Display` and `FromStr` (error `UnknownPlacement`); the inherent `parse` is gone.

Both types now print through `Display` and parse through `FromStr`, built on
`as_str`, with a round-trip test over every place and every reason code and a
test that unknown text errors. The only callers were the ledger read in
`placement.rs`, which uses `.parse().ok()?`. Added `Place::ALL`.
