A run refused because the task grant's budget on the shared primary does not cover
its reservation now says so, and tells you to ask the primary's operator to
register the grant again with a larger budget, or to wait for open reservations to
settle. A run-budget refusal now gives one remedy: raise `per_run_micros` and
start a new run, or wait for outstanding reservations to settle.
After upgrading, run `greenlift coordinator stop`: a coordinator started by the
older version keeps sending the old texts.
