// holds-until: 2027-03-31 — directory package kept whole until relais-modularise splits it
//! Execution backends (SPEC §8, §15, §20).
//!
//! greenlift never launches Claude Code itself: every dispatch is a native
//! agent the greenlift plugin spawns ([`native`]), and the Claude Code
//! adapter ([`claude`]) only probes the installed harness with `--version`
//! and `--help`. The contract those backends implement — launch,
//! cancellation, effective profile, permission capability and usage
//! completeness — is `greenlift_policy::backend`, which a second provider can
//! implement without touching anything here. No adapter may advertise
//! guarantees its backend cannot enforce.

pub mod claude;
pub mod loopguard;
pub mod mock;
pub mod native;

pub use mock::{MockBackend, MockOutcome};
