//! The terminal shell the full-screen viewers share (`programme graph`,
//! `slots`): the key parser, rows as terminal bytes, the environment's say on
//! size and glyphs, and on unix the raw-mode shell itself. A viewer owns what
//! it shows and loads; nothing here knows a programme or a slot.

mod env;
pub mod rows;
#[cfg(unix)]
pub mod shell;

pub use env::{dimension, glyph_set, interactive_terminal, measured_terminal_size};
#[cfg(unix)]
pub use rows::{Key, Palette};
