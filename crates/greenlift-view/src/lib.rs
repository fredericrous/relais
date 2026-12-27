//! What the programme views share: the cells a frame is made of, the ticket
//! model and the loader that fills it, the terminal shell and the loop a
//! view runs in. A view owns what it draws and how a key moves it
//! ([`run::Pane`]); nothing here knows which view it is running.

pub mod cells;
pub mod load;
pub mod model;
pub mod run;
pub mod tui;

pub use greenlift_programme::programme::frontier::format_age;
