//! One stderr line that survives a closed stderr, and the path that stays on it.

use std::io::Write as _;
use std::path::Path;

/// One stderr line. Not `eprintln!`: it panics when stderr is closed, and a
/// line nobody can be told of is dropped while the work goes on.
pub(crate) fn say(line: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
}

/// `path` for a message of one line: each control character is escaped, and
/// every other character is printed as it is.
pub fn shown_path(path: &Path) -> String {
    shown(&path.display().to_string())
}

/// `text` for a message of one line: each control character is escaped, and
/// every other character is printed as it is.
pub(crate) fn shown(text: &str) -> String {
    let mut shown = String::new();
    for c in text.chars() {
        if c.is_control() {
            shown.extend(c.escape_default());
        } else {
            shown.push(c);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_control_characters_are_escaped_in_a_shown_path() {
        assert_eq!(shown_path(Path::new("/r/a\nb\u{1b}c")), r"/r/a\nb\u{1b}c");
        assert_eq!(shown_path(Path::new(r"/r/é '\")), r"/r/é '\");
    }
}
