//! Programme maps for greenlift: `docs/programmes/<slug>/map.md` and its
//! tickets, read, claimed, driven, launched and watched (`programme`).
//!
//! It sits on `greenlift-core` alone and names nothing above it.

// `eprintln!` panics when stderr is closed: print through `programme::say`.
#![deny(clippy::print_stderr)]

pub mod programme;

/// Crate version, which is the workspace's.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
