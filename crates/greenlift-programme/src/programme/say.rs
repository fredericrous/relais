//! One stderr line that survives a closed stderr.

use std::io::Write as _;

/// One stderr line. Not `eprintln!`: it panics when stderr is closed, and a
/// line nobody can be told of is dropped while the work goes on.
pub(crate) fn say(line: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
}
