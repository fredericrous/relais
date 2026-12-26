//! Rows of cells as terminal bytes, and the keys read from a terminal: the
//! pure parts every full-screen viewer shares. No terminal is touched here.

#[cfg(any(unix, test))]
use greenlift_programme::programme::render::{Cell, Style, Tint};

#[cfg(any(unix, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Follow,
    Fold,
    Help,
    Quit,
    /// Ctrl-C (byte 0x03): raw mode delivers it as a byte, not as SIGINT.
    Interrupt,
}

/// The keys in a chunk of input bytes. Unknown bytes and a lone escape are
/// skipped; a sequence cut by the end of the chunk is dropped.
#[cfg(any(unix, test))]
pub(crate) fn parse_keys(bytes: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        at += 1;
        match byte {
            b'q' => keys.push(Key::Quit),
            0x03 => keys.push(Key::Interrupt),
            b'h' => keys.push(Key::Left),
            b'l' => keys.push(Key::Right),
            b'k' => keys.push(Key::Up),
            b'j' => keys.push(Key::Down),
            b'f' => keys.push(Key::Follow),
            b'c' => keys.push(Key::Fold),
            b'?' => keys.push(Key::Help),
            0x1b => {
                let introduced = matches!(bytes.get(at), Some(b'[' | b'O'));
                if !introduced {
                    continue;
                }
                at += 1;
                let start = at;
                // Every CSI parameter byte (`0-9 : ; < = > ?`), so a terminal
                // reply such as `ESC [ ? 1 ; 2 c` is one sequence, never a `c`.
                while at < bytes.len() && (0x30..=0x3f).contains(&bytes[at]) {
                    at += 1;
                }
                let Some(&last) = bytes.get(at) else { break };
                at += 1;
                let digits = &bytes[start..at - 1];
                let key = match (last, digits) {
                    (b'A', _) => Some(Key::Up),
                    (b'B', _) => Some(Key::Down),
                    (b'D', _) => Some(Key::Left),
                    (b'C', _) => Some(Key::Right),
                    (b'H', _) => Some(Key::Home),
                    (b'F', _) => Some(Key::End),
                    (b'~', b"1" | b"7") => Some(Key::Home),
                    (b'~', b"4" | b"8") => Some(Key::End),
                    _ => None,
                };
                keys.extend(key);
            }
            _ => {}
        }
    }
    keys
}

/// Whether the viewer may colour what it draws. `Mono` drops colour but keeps
/// bold and dim (what `programme graph` draws under `NO_COLOR`); `Unstyled`
/// sends no escape at all (what `greenlift slots` draws under `NO_COLOR`).
#[cfg(any(unix, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Palette {
    Colour,
    Mono,
    Unstyled,
}

#[cfg(any(unix, test))]
fn sgr(style: Style, palette: Palette) -> &'static str {
    if palette == Palette::Unstyled {
        return "";
    }
    match style {
        Style::Plain => "",
        Style::Bold => "\x1b[1m",
        Style::Green if palette == Palette::Colour => "\x1b[1;32m",
        Style::Green => "\x1b[1m",
        // Reverse video keeps the state's colour under the selection.
        Style::Selected(Tint::Green) if palette == Palette::Colour => "\x1b[1;7;32m",
        Style::Selected(Tint::Cyan) if palette == Palette::Colour => "\x1b[7;36m",
        Style::Selected(Tint::Yellow) if palette == Palette::Colour => "\x1b[7;33m",
        Style::Selected(Tint::Green) => "\x1b[1;7m",
        Style::Selected(Tint::Plain | Tint::Cyan | Tint::Yellow) => "\x1b[7m",
        Style::Dim => "\x1b[2m",
        Style::Faint if palette == Palette::Colour => "\x1b[2;90m",
        Style::Faint => "\x1b[2m",
        Style::Cyan if palette == Palette::Colour => "\x1b[36m",
        Style::Yellow if palette == Palette::Colour => "\x1b[33m",
        Style::Cyan | Style::Yellow => "",
    }
}

/// One row as text with SGR escapes, trailing plain blanks dropped.
#[cfg(any(unix, test))]
pub(crate) fn render_row(row: &[Cell], palette: Palette) -> String {
    let end = row
        .iter()
        .rposition(|cell| cell.ch != ' ')
        .map_or(0, |at| at + 1);
    let mut out = String::new();
    let mut open = false;
    let mut current = Style::Plain;
    for cell in &row[..end] {
        let wanted = if sgr(cell.style, palette).is_empty() {
            Style::Plain
        } else {
            cell.style
        };
        if wanted != current || (!open && wanted != Style::Plain) {
            if open {
                out.push_str("\x1b[0m");
                open = false;
            }
            let code = sgr(wanted, palette);
            if !code.is_empty() {
                out.push_str(code);
                open = true;
            }
            current = wanted;
        }
        out.push(cell.ch);
    }
    if open {
        out.push_str("\x1b[0m");
    }
    out
}

/// The bytes that bring a screen showing `previous` to one showing `next`:
/// every changed row is addressed, cleared and rewritten, and rows the new
/// screen no longer has are cleared. Nothing when they agree. The row is
/// cleared before it is written, never after: a row as wide as the pane
/// leaves the cursor on its last cell, and a clear to the end of the line
/// from there erases that cell.
#[cfg(any(unix, test))]
pub(crate) fn diff(previous: &[String], next: &[String]) -> String {
    let mut out = String::new();
    for row in 0..previous.len().max(next.len()) {
        let before = previous.get(row).map(String::as_str);
        let after = next.get(row).map(String::as_str);
        if before != after {
            out.push_str(&format!(
                "\x1b[{};1H\x1b[2K{}",
                row + 1,
                after.unwrap_or_default()
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_sequences_parse_to_keys() {
        assert_eq!(parse_keys(b"\x1b[D\x1b[C"), [Key::Left, Key::Right]);
        assert_eq!(parse_keys(b"\x1bOD\x1bOC"), [Key::Left, Key::Right]);
        assert_eq!(parse_keys(b"\x1b[H\x1b[F"), [Key::Home, Key::End]);
        assert_eq!(parse_keys(b"\x1b[1~\x1b[4~"), [Key::Home, Key::End]);
        assert_eq!(parse_keys(b"\x1b[1;5C"), [Key::Right]);
        assert_eq!(parse_keys(b"\x1b[A\x1b[B"), [Key::Up, Key::Down]);
        assert_eq!(parse_keys(b"\x1bOA\x1bOB"), [Key::Up, Key::Down]);
        assert_eq!(parse_keys(b"kj"), [Key::Up, Key::Down]);
        assert_eq!(
            parse_keys(b"hlf?"),
            [Key::Left, Key::Right, Key::Follow, Key::Help]
        );
        assert_eq!(parse_keys(b"\x1bx\x1b[9"), [] as [Key; 0]);
    }

    #[test]
    fn c_folds_but_the_arrow_that_ends_in_c_does_not() {
        assert_eq!(parse_keys(b"c"), [Key::Fold]);
        assert_eq!(parse_keys(b"\x1b[C"), [Key::Right]);
        assert_eq!(parse_keys(b"\x1b[D"), [Key::Left]);
        assert_eq!(parse_keys(b"\x1bOC"), [Key::Right]);
        // A sequence split across two reads: the head is dropped, and the
        // tail is a bare byte that is not a key; neither is ever Fold.
        assert_eq!(parse_keys(b"\x1b["), [] as [Key; 0]);
        assert_eq!(parse_keys(b"C"), [] as [Key; 0]);
        assert_eq!(parse_keys(b"\x1b"), [] as [Key; 0]);
        assert_eq!(parse_keys(b"D"), [] as [Key; 0]);
    }

    #[test]
    fn a_terminal_reply_with_private_parameters_is_never_fold() {
        assert_eq!(parse_keys(b"\x1b[?1;2c"), [] as [Key; 0]);
        assert_eq!(parse_keys(b"\x1b[>0;95;0c"), [] as [Key; 0]);
        assert_eq!(parse_keys(b"\x1b[?1;2cq"), [Key::Quit]);
    }

    #[test]
    fn green_and_the_selection_keep_their_colour_in_colour_only() {
        assert_eq!(sgr(Style::Green, Palette::Colour), "\x1b[1;32m");
        assert_eq!(sgr(Style::Green, Palette::Mono), "\x1b[1m");
        assert_eq!(sgr(Style::Green, Palette::Unstyled), "");
        assert_eq!(
            sgr(Style::Selected(Tint::Green), Palette::Colour),
            "\x1b[1;7;32m"
        );
        assert_eq!(
            sgr(Style::Selected(Tint::Cyan), Palette::Colour),
            "\x1b[7;36m"
        );
        assert_eq!(
            sgr(Style::Selected(Tint::Yellow), Palette::Colour),
            "\x1b[7;33m"
        );
        assert_eq!(
            sgr(Style::Selected(Tint::Plain), Palette::Colour),
            "\x1b[7m"
        );
        assert_eq!(
            sgr(Style::Selected(Tint::Green), Palette::Mono),
            "\x1b[1;7m"
        );
        assert_eq!(sgr(Style::Selected(Tint::Yellow), Palette::Mono), "\x1b[7m");
        assert_eq!(sgr(Style::Selected(Tint::Cyan), Palette::Unstyled), "");
        // A selected cell next to an unselected one resets between them.
        let row = vec![
            Cell {
                ch: 'a',
                style: Style::Selected(Tint::Green),
            },
            Cell {
                ch: 'b',
                style: Style::Green,
            },
        ];
        assert_eq!(
            render_row(&row, Palette::Colour),
            "\x1b[1;7;32ma\x1b[0m\x1b[1;32mb\x1b[0m"
        );
    }

    #[test]
    fn faint_is_dim_dark_grey_in_colour_dim_in_mono_and_nothing_unstyled() {
        assert_eq!(sgr(Style::Faint, Palette::Colour), "\x1b[2;90m");
        assert_eq!(sgr(Style::Faint, Palette::Mono), "\x1b[2m");
        assert_eq!(sgr(Style::Faint, Palette::Unstyled), "");
    }

    #[test]
    fn rows_render_with_styles_and_diff_rewrites_only_changed_rows() {
        let row = vec![
            Cell {
                ch: 'a',
                style: Style::Bold,
            },
            Cell {
                ch: 'b',
                style: Style::Cyan,
            },
            Cell {
                ch: ' ',
                style: Style::Plain,
            },
        ];
        assert_eq!(
            render_row(&row, Palette::Colour),
            "\x1b[1ma\x1b[0m\x1b[36mb\x1b[0m"
        );
        assert_eq!(render_row(&row, Palette::Mono), "\x1b[1ma\x1b[0mb");
        assert_eq!(render_row(&row, Palette::Unstyled), "ab");
        let one = vec!["x".to_string(), "y".to_string()];
        let two = vec!["x".to_string(), "z".to_string(), "w".to_string()];
        assert_eq!(diff(&one, &one), "");
        assert_eq!(diff(&one, &two), "\x1b[2;1H\x1b[2Kz\x1b[3;1H\x1b[2Kw");
        assert_eq!(diff(&two, &one), "\x1b[2;1H\x1b[2Ky\x1b[3;1H\x1b[2K");
        // Never a clear after the text: on a full-width row it erases the last cell.
        assert!(!diff(&one, &two).contains("\x1b[K"));
    }
}
