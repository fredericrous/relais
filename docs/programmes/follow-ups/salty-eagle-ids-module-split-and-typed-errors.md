+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# ids module split and typed errors

## Question

Review leftovers from the allocator's code review (rust, architect): split `crates/greenlift-programme/src/programme/ids.rs` into a pure part (draw, classify, state) and a git/process part; give the verbs a shared `IdContext`; replace stringly errors with an `IdsError` enum; add `TicketKind` and `Mode` enums for `--type`/`--mode`, and `Display` for `IdState`. The three `.ok()` calls in `ids.rs` either get a reason or become errors. Decide too whether `RELAIS_TEST_INTERRUPT_AFTER_RESERVE` and `RELAIS_ID_SEED` belong behind a test-only seam rather than in the release binary.

## Look at

`crates/greenlift-programme/src/programme/ids.rs`, `crates/relais/src/cli/programme/{new_ticket,rename_ticket,reservations}.rs`

## Answer looks like

A refactor PR with no behaviour change; the `.ok()` calls justified or gone. The test env seams are decided too. Dependency direction: the pure draw, classify and state code lives in `greenlift-programme` with no git or process imports; the git and process part is the outer layer behind a trait the pure part owns, and `IdsError` and `IdContext` are defined on the pure side. The git and process adapter lives in `relais` (`cli/programme/`) or a crate that depends on greenlift-programme; greenlift-programme imports neither `greenlift_core::git` nor `std::process`. `IdContext` is plain data. The seed and interrupt seams are read once, at the composition root. The `--type` and `--mode` enums keep today's values, and an unknown value still exits 2.
