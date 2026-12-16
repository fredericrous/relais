//! The interactive viewer's pure parts: key parsing, the follow/free state
//! machine, the key-list overlay, the load-failure screens and the ANSI
//! rendering of rows. No terminal and no clock are touched here: time is an
//! explicit `Duration` since the viewer started.

use std::collections::BTreeSet;
use std::time::Duration;

use greenlift_programme::programme::graph::{Cell, GlyphSet, GraphInput, NodeState, Style, Window};

/// Without a key for this long a free view follows the worked tickets again.
pub(super) const IDLE_FOLLOW: Duration = Duration::from_secs(30);
/// A change in the worked tickets does not move a view the person touched
/// this recently.
pub(super) const KEY_QUIET: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    Left,
    Right,
    Home,
    End,
    Follow,
    Help,
    Quit,
    /// Ctrl-C (byte 0x03): raw mode delivers it as a byte, not as SIGINT.
    Interrupt,
}

/// The keys in a chunk of input bytes. Unknown bytes and a lone escape are
/// skipped; a sequence cut by the end of the chunk is dropped.
pub(super) fn parse_keys(bytes: &[u8]) -> Vec<Key> {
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
            b'f' => keys.push(Key::Follow),
            b'?' => keys.push(Key::Help),
            0x1b => {
                let introduced = matches!(bytes.get(at), Some(b'[' | b'O'));
                if !introduced {
                    continue;
                }
                at += 1;
                let start = at;
                while at < bytes.len() && (bytes[at].is_ascii_digit() || bytes[at] == b';') {
                    at += 1;
                }
                let Some(&last) = bytes.get(at) else { break };
                at += 1;
                let digits = &bytes[start..at - 1];
                let key = match (last, digits) {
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

/// What a key asks of the loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Redraw,
    Quit,
    /// Ctrl-C: the viewer ends as a SIGINT would end it.
    Interrupt,
}

/// Whether the window follows the worked tickets or the person moved it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct View {
    /// The left column of a free view; `None` follows.
    free: Option<usize>,
    last_key: Option<Duration>,
    help: bool,
}

impl View {
    pub(super) fn free_left(&self) -> Option<usize> {
        self.free
    }

    pub(super) fn help(&self) -> bool {
        self.help
    }

    /// One key at `now`, over the window last drawn.
    pub(super) fn press(&mut self, key: Key, now: Duration, window: Option<Window>) -> Step {
        match key {
            Key::Quit => return Step::Quit,
            Key::Interrupt => return Step::Interrupt,
            Key::Help | Key::Follow | Key::Left | Key::Right | Key::Home | Key::End => {}
        }
        self.last_key = Some(now);
        match key {
            Key::Help => self.help = !self.help,
            Key::Follow => self.free = None,
            Key::Left | Key::Right | Key::Home | Key::End => {
                if let Some(window) = window {
                    let base = self.free.unwrap_or(window.left);
                    let target = match key {
                        Key::Left => base.saturating_sub(1),
                        Key::Right => base + 1,
                        Key::Home => 0,
                        Key::End | Key::Help | Key::Follow | Key::Quit | Key::Interrupt => {
                            window.last_left()
                        }
                    };
                    self.free = Some(target.min(window.last_left()));
                }
            }
            Key::Quit | Key::Interrupt => {}
        }
        Step::Redraw
    }

    /// Time passing: a free view that saw no key for [`IDLE_FOLLOW`] follows
    /// again. Returns whether the view changed.
    pub(super) fn tick(&mut self, now: Duration) -> bool {
        let idle = self
            .last_key
            .is_none_or(|key| now.saturating_sub(key) >= IDLE_FOLLOW);
        if self.free.is_some() && idle {
            self.free = None;
            return true;
        }
        false
    }

    /// The set of worked tickets changed: follow again, unless a key came
    /// within [`KEY_QUIET`]. Returns whether the view changed.
    pub(super) fn worked_changed(&mut self, now: Duration) -> bool {
        let quiet = self
            .last_key
            .is_none_or(|key| now.saturating_sub(key) >= KEY_QUIET);
        if self.free.is_some() && quiet {
            self.free = None;
            return true;
        }
        false
    }
}

/// The ids of the tickets a live session works.
pub(super) fn worked_ids(input: &GraphInput) -> BTreeSet<String> {
    input
        .tickets
        .iter()
        .filter(|ticket| matches!(input.state_of(ticket), NodeState::Worked { .. }))
        .map(|ticket| ticket.id.clone())
        .collect()
}

/// How long a map shows no worked ticket before it closes its own pane.
pub(super) const IDLE_CLOSE: Duration = Duration::from_secs(120);

/// What a load told the idle clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    /// A load that failed says nothing of the sessions.
    LoadFailed,
    /// A load that succeeded, and whether any ticket is worked.
    Loaded { worked: bool },
}

/// The time the programme has had no live session, as `IDLE_CLOSE` counts
/// it: it starts at the first successful load that finds none, and any
/// worked ticket or failed load puts it back.
#[derive(Debug, Default)]
pub(super) struct IdleClock {
    since: Option<Duration>,
}

impl IdleClock {
    /// Records what a load saw at `now`, a time on the viewer's own clock;
    /// true once the programme has been idle for `IDLE_CLOSE`.
    pub(super) fn observe(&mut self, now: Duration, seen: Seen) -> bool {
        match seen {
            Seen::Loaded { worked: false } => {
                let since = *self.since.get_or_insert(now);
                now.saturating_sub(since) >= IDLE_CLOSE
            }
            Seen::LoadFailed | Seen::Loaded { worked: true } => {
                self.since = None;
                false
            }
        }
    }

    /// Whether the clock has run `IDLE_CLOSE` by `now`, without a new load.
    pub(super) fn due(&self, now: Duration) -> bool {
        self.since
            .is_some_and(|since| now.saturating_sub(since) >= IDLE_CLOSE)
    }
}

fn plain_row(text: &str, width: usize, style: Style) -> Vec<Cell> {
    text.chars()
        .take(width)
        .map(|ch| Cell { ch, style })
        .collect()
}

/// The key list the `?` key shows in place of the graph.
pub(super) fn overlay(width: usize, height: usize, glyphs: GlyphSet) -> Vec<Vec<Cell>> {
    let arrows = match glyphs {
        GlyphSet::Unicode => "←/h  →/l",
        GlyphSet::Ascii => "<-/h  ->/l",
    };
    let lines = [
        ("keys".to_string(), Style::Bold),
        (format!("{arrows}   scroll one column"), Style::Plain),
        (
            "Home End      first and last column".to_string(),
            Style::Plain,
        ),
        (
            "f             follow the worked tickets".to_string(),
            Style::Plain,
        ),
        ("?             close this list".to_string(), Style::Plain),
        ("q             quit".to_string(), Style::Plain),
        (
            "Ctrl-C        quit, exit status 130".to_string(),
            Style::Plain,
        ),
    ];
    lines
        .iter()
        .take(height)
        .map(|(text, style)| plain_row(text, width, *style))
        .collect()
}

/// The screen when no load has ever worked: the cause, line by line.
pub(super) fn failure_screen(cause: &str, width: usize, height: usize) -> Vec<Vec<Cell>> {
    let body = height.saturating_sub(2);
    let mut lines: Vec<&str> = cause.lines().take(body).collect();
    if height >= 2 {
        lines.push("");
    }
    if height >= 1 {
        lines.push("q quits");
    }
    lines
        .into_iter()
        .map(|line| plain_row(line, width, Style::Plain))
        .collect()
}

/// A one-line header over the last good frame: the first line of `message`.
pub(super) fn failure_header(message: &str, width: usize) -> Vec<Cell> {
    let first = message.lines().next().unwrap_or_default();
    plain_row(first, width, Style::Yellow)
}

/// Whether the viewer may colour what it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Palette {
    Colour,
    Mono,
}

fn sgr(style: Style, palette: Palette) -> &'static str {
    match style {
        Style::Plain => "",
        Style::Bold => "\x1b[1m",
        Style::Dim => "\x1b[2m",
        Style::Cyan if palette == Palette::Colour => "\x1b[36m",
        Style::Yellow if palette == Palette::Colour => "\x1b[33m",
        Style::Cyan | Style::Yellow => "",
    }
}

/// One row as text with SGR escapes, trailing plain blanks dropped.
pub(super) fn render_row(row: &[Cell], palette: Palette) -> String {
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
pub(super) fn diff(previous: &[String], next: &[String]) -> String {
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

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn the_idle_clock_starts_at_the_first_load_that_finds_no_session() {
        let mut clock = IdleClock::default();
        assert!(!clock.due(Duration::from_secs(500)), "no load yet");
        assert!(!clock.observe(Duration::from_secs(10), Seen::Loaded { worked: false }));
        assert!(!clock.due(Duration::from_secs(129)));
        assert!(clock.due(Duration::from_secs(130)));
        assert!(clock.observe(Duration::from_secs(131), Seen::Loaded { worked: false }));
    }

    #[test]
    fn a_failed_load_or_a_worked_ticket_puts_the_idle_clock_back() {
        let mut clock = IdleClock::default();
        clock.observe(Duration::from_secs(0), Seen::Loaded { worked: false });
        assert!(!clock.observe(Duration::from_secs(100), Seen::LoadFailed));
        assert!(!clock.observe(Duration::from_secs(200), Seen::Loaded { worked: false }));
        assert!(!clock.observe(Duration::from_secs(300), Seen::Loaded { worked: true }));
        assert!(!clock.due(Duration::from_secs(1000)));
    }

    fn secs(n: u64) -> Duration {
        SECOND * u32::try_from(n).expect("small")
    }

    fn window() -> Option<Window> {
        Some(Window {
            left: 2,
            columns: 6,
            visible: 3,
        })
    }

    #[test]
    fn an_arrow_key_pauses_following_and_f_resumes_it() {
        let mut view = View::default();
        assert_eq!(view.free_left(), None);
        assert_eq!(view.press(Key::Right, secs(1), window()), Step::Redraw);
        assert_eq!(view.free_left(), Some(3));
        view.press(Key::Right, secs(2), window());
        assert_eq!(view.free_left(), Some(3), "clamped to the last window");
        view.press(Key::Left, secs(3), window());
        assert_eq!(view.free_left(), Some(2));
        view.press(Key::Home, secs(4), window());
        assert_eq!(view.free_left(), Some(0));
        view.press(Key::End, secs(5), window());
        assert_eq!(view.free_left(), Some(3));
        view.press(Key::Follow, secs(6), window());
        assert_eq!(view.free_left(), None);
    }

    #[test]
    fn thirty_seconds_without_a_key_resume_following() {
        let mut view = View::default();
        view.press(Key::Left, secs(100), window());
        assert!(!view.tick(secs(129)));
        assert!(view.free_left().is_some());
        assert!(view.tick(secs(130)));
        assert_eq!(view.free_left(), None);
        assert!(!view.tick(secs(200)), "following has nothing to resume");
    }

    #[test]
    fn a_change_in_the_worked_tickets_follows_except_within_ten_seconds_of_a_key() {
        let mut view = View::default();
        view.press(Key::Left, secs(100), window());
        assert!(!view.worked_changed(secs(105)));
        assert!(view.free_left().is_some());
        assert!(view.worked_changed(secs(112)));
        assert_eq!(view.free_left(), None);
    }

    #[test]
    fn a_change_follows_at_once_when_the_view_was_never_touched_by_a_key() {
        let mut view = View {
            free: Some(1),
            ..View::default()
        };
        assert!(view.worked_changed(secs(1)));
    }

    #[test]
    fn the_question_mark_toggles_the_key_list() {
        let mut view = View::default();
        assert!(!view.help());
        view.press(Key::Help, secs(1), window());
        assert!(view.help());
        view.press(Key::Help, secs(2), window());
        assert!(!view.help());
        let lines = overlay(60, 10, GlyphSet::Unicode);
        let text: Vec<String> = lines
            .iter()
            .map(|row| row.iter().map(|cell| cell.ch).collect())
            .collect();
        assert!(text.iter().any(|line| line.contains("follow")));
        assert!(text.iter().any(|line| line.contains("quit")));
    }

    #[test]
    fn q_quits_and_ctrl_c_interrupts() {
        let mut view = View::default();
        assert_eq!(parse_keys(b"q"), [Key::Quit]);
        assert_eq!(parse_keys(&[0x03]), [Key::Interrupt]);
        assert_eq!(view.press(Key::Quit, secs(1), window()), Step::Quit);
        assert_eq!(
            view.press(Key::Interrupt, secs(1), window()),
            Step::Interrupt
        );
    }

    #[test]
    fn escape_sequences_parse_to_keys() {
        assert_eq!(parse_keys(b"\x1b[D\x1b[C"), [Key::Left, Key::Right]);
        assert_eq!(parse_keys(b"\x1bOD\x1bOC"), [Key::Left, Key::Right]);
        assert_eq!(parse_keys(b"\x1b[H\x1b[F"), [Key::Home, Key::End]);
        assert_eq!(parse_keys(b"\x1b[1~\x1b[4~"), [Key::Home, Key::End]);
        assert_eq!(parse_keys(b"\x1b[1;5C"), [Key::Right]);
        assert_eq!(
            parse_keys(b"hlf?"),
            [Key::Left, Key::Right, Key::Follow, Key::Help]
        );
        assert_eq!(parse_keys(b"\x1bx\x1b[9"), [] as [Key; 0]);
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
        let one = vec!["x".to_string(), "y".to_string()];
        let two = vec!["x".to_string(), "z".to_string(), "w".to_string()];
        assert_eq!(diff(&one, &one), "");
        assert_eq!(diff(&one, &two), "\x1b[2;1H\x1b[2Kz\x1b[3;1H\x1b[2Kw");
        assert_eq!(diff(&two, &one), "\x1b[2;1H\x1b[2Ky\x1b[3;1H\x1b[2K");
        // Never a clear after the text: on a full-width row it erases the last cell.
        assert!(!diff(&one, &two).contains("\x1b[K"));
    }
}
