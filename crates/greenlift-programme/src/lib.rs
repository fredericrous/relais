//! Programme maps for greenlift: `docs/programmes/<slug>/map.md` and its
//! tickets, read, claimed, driven, launched and watched (`programme`).
//!
//! It sits on `greenlift-core` alone and names nothing above it.

pub mod programme;

/// Crate version, which is the workspace's.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
