# Full reviews: Cut the greenlift-core crate

Round 1 (body bbc5c8870830, 546 words): all seven seats `approve-with-changes`, every finding accepted.
- architect: commit shape deviates from the ticket; rebuild target unmet and measured under load; `testing` feature surface; widened `pub` items unlisted; ADRs missing from front matter.
- backend: test rerun unrecorded; no release proof that `testing` is off; no rebuild verdict; `publish = false`; python reason weak; fold Phase 2 into Phase 1.
- po: quiet-host re-measure and "structural, not expected to reach 10 s"; rollback signal; deviation visible in the PR; release proof.
- lang:rust: release proof; rebuild verdict; test rerun pending; `test_support` gating; widened items.
- unix: Windows check; `testing` proof; `git diff -M` of moved files; proptest listed.
- tui: panic path now names greenlift-core; old-path grep; output diff; `build.rs` embeds.
- lang:python: gate silently ignores a missing root; no mutation check; crate not named in failures; docstring; (carried) `cfg(any(test, feature))` items counted as production.

Round 2 (body 1cde8f984921, 823 words):
- architect approve-with-changes: all five resolved; carried: a 10 to 19 s result closes t08 as structural and hands the 10 s target to t16; ticket and map written after Outcome is filled; name the CI job.
- backend approve-with-changes: all six resolved; carried: re-measure before the PR is ready, keep the cut on a regression; merge waits for the Windows leg.
- lang:python approve: all four resolved; carried: layout messages use `shown(path)`, same-named modules in both crates would share a graph node.
- lang:rust approve-with-changes: all five resolved; carried: a release-profile binary check and `cargo tree --workspace`; median of 3 samples.
- po approve-with-changes: all five resolved; carried: tolerance (median of 3, 21 s) and the benefit named for later cuts.
- tui approve-with-changes: findings 1, 2 and 4 resolved; the output diff done as a per-file diff of every moved file (62 changed lines, all `pub`, cfg, path repoint or the moved doctor test); carried: add the command that lists the widened items.
- unix approve-with-changes: findings 2 to 4 resolved. Finding 1 (high: no PR job builds Windows) rejected: `ci.yaml`'s `test` job runs a Windows leg on a PR touching platform code or labelled `full-ci`, and on every push to main; the PR carries `full-ci`. Carried: `! strings ... | grep -q failpoint` form.
