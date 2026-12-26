//! The interactive viewer's pure parts: the follow/free state machine, the
//! key-list overlay and the load-failure screens. No terminal and no clock are touched here: time is an
//! explicit `Duration` since the viewer started.

use std::collections::BTreeSet;
use std::time::Duration;

use greenlift_programme::programme::graph::{Folding, GraphInput, Move, Nav, NodeState, Window};
use greenlift_programme::programme::render::{Cell, GlyphSet, Style};

use crate::cli::tui::Key;

/// Without a key for this long a free view, cursor and all, follows the
/// worked tickets again, and the pane may close: long enough to read the
/// detail panel.
pub(super) const IDLE_FOLLOW: Duration = Duration::from_secs(300);
/// How long a footer notice stays after a key that could not act.
pub(super) const NOTICE_FOR: Duration = Duration::from_secs(2);

/// What a key asks of the loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Redraw,
    Quit,
    /// Ctrl-C: the viewer ends as a SIGINT would end it.
    Interrupt,
}

/// What a key that does not end the viewer asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Help,
    Fold,
    Follow,
    Move(Move),
}

/// Where the cursor is: on the followed ticket, or on one the person chose,
/// with the left column of the window it keeps in view.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cursor {
    Following,
    Free { left: usize, selected: String },
}

/// The viewer's state between frames: the cursor, the last key, the key
/// list, the hiding of far closed work and the footer notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct View {
    cursor: Cursor,
    last_key: Option<Duration>,
    help: bool,
    /// Whether far closed tickets are hidden.
    fold: Folding,
    /// Why the last key did nothing, and when the notice ends.
    notice: Option<(&'static str, Duration)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            cursor: Cursor::Following,
            last_key: None,
            help: false,
            fold: Folding::On,
            notice: None,
        }
    }
}

impl View {
    /// The left column of a free view; `None` follows.
    pub(super) fn free_left(&self) -> Option<usize> {
        match &self.cursor {
            Cursor::Following => None,
            Cursor::Free { left, .. } => Some(*left),
        }
    }

    /// The ticket the cursor chose; `None` selects the followed one.
    pub(super) fn selected(&self) -> Option<&str> {
        match &self.cursor {
            Cursor::Following => None,
            Cursor::Free { selected, .. } => Some(selected),
        }
    }

    pub(super) fn help(&self) -> bool {
        self.help
    }

    pub(super) fn fold(&self) -> Folding {
        self.fold
    }

    /// The footer notice a key that could not act left, while it lasts.
    pub(super) fn notice(&self) -> Option<&'static str> {
        self.notice.map(|(text, _)| text)
    }

    /// Whether no key came for [`IDLE_FOLLOW`] by `now`: the pane may close.
    pub(super) fn quiet(&self, now: Duration) -> bool {
        self.last_key
            .is_none_or(|key| now.saturating_sub(key) >= IDLE_FOLLOW)
    }

    /// One key at `now`. `nav` is the cursor map of the last frame, and
    /// several keys read before the next frame each step from the selection
    /// the one before left; `worked` says whether a ticket is worked, for `f`.
    pub(super) fn press(
        &mut self,
        key: Key,
        now: Duration,
        window: Option<Window>,
        nav: Option<&Nav>,
        worked: bool,
    ) -> Step {
        self.notice = None;
        let action = match key {
            Key::Quit => return Step::Quit,
            Key::Interrupt => return Step::Interrupt,
            Key::Up => Action::Move(Move::Up),
            Key::Down => Action::Move(Move::Down),
            Key::Left => Action::Move(Move::Left),
            Key::Right => Action::Move(Move::Right),
            Key::Home => Action::Move(Move::First),
            Key::End => Action::Move(Move::Last),
            Key::Fold => Action::Fold,
            Key::Help => Action::Help,
            Key::Follow => Action::Follow,
        };
        // Every key but quit counts: someone pressing `c` reads the map too.
        self.last_key = Some(now);
        match action {
            Action::Help => self.help = !self.help,
            // Hiding is a display choice: it leaves the cursor as it is.
            Action::Fold => {
                self.fold = match self.fold {
                    Folding::On => Folding::Off,
                    Folding::Off => Folding::On,
                }
            }
            Action::Follow => {
                self.cursor = Cursor::Following;
                if !worked {
                    self.notice = Some(("no worked ticket to follow", now + NOTICE_FOR));
                }
            }
            Action::Move(to) => {
                if let Some(nav) = nav {
                    // A following cursor sits on the anchor, even when `f`
                    // came after the last frame was drawn.
                    let from = match &self.cursor {
                        Cursor::Free { selected, .. } => Some(selected.as_str()),
                        Cursor::Following => nav.anchor.as_deref(),
                    };
                    match nav.step(from, to) {
                        Some(selected) => {
                            let left = self.free_left().or(window.map(|w| w.left)).unwrap_or(0);
                            self.cursor = Cursor::Free { left, selected };
                        }
                        None => {
                            self.notice = Some(("no ticket that way", now + NOTICE_FOR));
                        }
                    }
                }
            }
        }
        Step::Redraw
    }

    /// The window a frame drew: a free view keeps the left column the
    /// frame moved to, so the selection stays in view.
    pub(super) fn drawn(&mut self, window: Window) {
        if let Cursor::Free { left, .. } = &mut self.cursor {
            *left = window.left;
        }
    }

    /// Time passing: a free view that saw no key for [`IDLE_FOLLOW`] follows
    /// again. Returns whether the view changed.
    pub(super) fn tick(&mut self, now: Duration) -> bool {
        let mut changed = false;
        if self.notice.is_some_and(|(_, until)| now >= until) {
            self.notice = None;
            changed = true;
        }
        if matches!(self.cursor, Cursor::Free { .. }) && self.quiet(now) {
            self.cursor = Cursor::Following;
            changed = true;
        }
        changed
    }
}

/// Whether the pane closes itself at `now`: the programme has been idle for
/// [`IDLE_CLOSE`] and nobody pressed a key for [`IDLE_FOLLOW`].
pub(super) fn should_close(idle: &IdleClock, view: &View, now: Duration) -> bool {
    idle.due(now) && view.quiet(now)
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
        GlyphSet::Unicode => "↑↓←→ hjkl",
        GlyphSet::Ascii => "arrows hjkl",
    };
    let lines = [
        ("keys".to_string(), Style::Bold),
        (format!("{arrows:<14}move between tickets"), Style::Plain),
        (
            "Home End      first and last column".to_string(),
            Style::Plain,
        ),
        (
            "f             follow the worked tickets".to_string(),
            Style::Plain,
        ),
        (
            "c             show/hide old closed work".to_string(),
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

/// Puts `text` on the screen's last row: the rows are padded to `height`
/// first, so a short frame or the key list keeps all its own lines.
pub(super) fn put_notice(rows: &mut Vec<Vec<Cell>>, text: &str, width: usize, height: usize) {
    if height == 0 {
        return;
    }
    rows.resize(height, Vec::new());
    rows[height - 1] = plain_row(text, width, Style::Bold);
}

/// A one-line header over the last good frame: the first line of `message`.
pub(super) fn failure_header(message: &str, width: usize) -> Vec<Cell> {
    let first = message.lines().next().unwrap_or_default();
    plain_row(first, width, Style::Yellow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::tui::rows::parse_keys;
    use greenlift_programme::programme::graph::NavNode;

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

    /// a in column 0; b and c in column 1; d in column 2; a is drawn selected.
    fn nav() -> Nav {
        let node = |id: &str, column, row| NavNode {
            id: id.to_string(),
            column,
            row,
        };
        Nav {
            nodes: vec![
                node("a", 0, 0),
                node("b", 1, 0),
                node("c", 1, 2),
                node("d", 2, 0),
            ],
            selected: Some("a".to_string()),
            anchor: Some("a".to_string()),
        }
    }

    /// Presses `key` with the fixture's window and cursor map.
    fn press(view: &mut View, key: Key, at: u64) -> Step {
        view.press(key, secs(at), window(), Some(&nav()), true)
    }

    #[test]
    fn a_move_key_selects_a_ticket_frees_the_view_and_f_follows_again() {
        let mut view = View::default();
        assert_eq!(view.free_left(), None);
        assert_eq!(press(&mut view, Key::Right, 1), Step::Redraw);
        assert_eq!(view.selected(), Some("b"));
        assert_eq!(view.free_left(), Some(2), "free at the drawn left");
        press(&mut view, Key::Down, 2);
        assert_eq!(view.selected(), Some("c"));
        press(&mut view, Key::Up, 3);
        assert_eq!(view.selected(), Some("b"));
        press(&mut view, Key::End, 4);
        assert_eq!(view.selected(), Some("d"));
        press(&mut view, Key::Home, 5);
        assert_eq!(view.selected(), Some("a"));
        press(&mut view, Key::Follow, 6);
        assert_eq!((view.free_left(), view.selected()), (None, None));
    }

    #[test]
    fn keys_read_before_the_next_frame_each_take_a_step() {
        let mut view = View::default();
        for (at, key) in parse_keys(b"\x1b[C\x1b[B").into_iter().enumerate() {
            press(&mut view, key, at as u64 + 1);
        }
        assert_eq!(view.selected(), Some("c"), "right then down: two steps");
    }

    #[test]
    fn a_drawn_window_keeps_a_free_view_where_the_frame_moved_it() {
        let mut view = View::default();
        view.drawn(Window {
            left: 4,
            columns: 9,
            visible: 3,
        });
        assert_eq!(view.free_left(), None, "a following view stays following");
        press(&mut view, Key::Right, 1);
        view.drawn(Window {
            left: 4,
            columns: 9,
            visible: 3,
        });
        assert_eq!(view.free_left(), Some(4));
    }

    #[test]
    fn five_minutes_without_a_key_resume_following() {
        let mut view = View::default();
        press(&mut view, Key::Right, 100);
        assert!(!view.tick(secs(130)), "thirty seconds keep the selection");
        assert!(!view.tick(secs(399)));
        assert_eq!(view.selected(), Some("b"));
        assert!(view.tick(secs(400)));
        assert_eq!((view.free_left(), view.selected()), (None, None));
        assert!(!view.tick(secs(500)), "following has nothing to resume");
    }

    #[test]
    fn f_then_a_move_before_the_next_frame_steps_from_the_anchor() {
        let mut view = View::default();
        press(&mut view, Key::End, 1);
        assert_eq!(view.selected(), Some("d"));
        // The last frame drew d selected; `f` and Down arrive in one chunk.
        let mut drawn = nav();
        drawn.selected = Some("d".to_string());
        view.press(Key::Follow, secs(2), window(), Some(&drawn), true);
        view.press(Key::Down, secs(3), window(), Some(&drawn), true);
        assert_eq!(view.selected(), None, "a has nothing below: no move");
        view.press(Key::Right, secs(4), window(), Some(&drawn), true);
        assert_eq!(view.selected(), Some("b"), "right of the anchor a");
    }

    #[test]
    fn the_pane_may_close_only_after_five_quiet_minutes() {
        let mut view = View::default();
        assert!(view.quiet(secs(1)), "no key yet");
        press(&mut view, Key::Down, 10);
        assert!(!view.quiet(secs(200)));
        assert!(view.quiet(secs(310)));
        // `c` counts as a key too.
        press(&mut view, Key::Fold, 400);
        assert!(!view.quiet(secs(600)));
    }

    #[test]
    fn the_pane_closes_when_idle_and_quiet_and_not_before() {
        let mut idle = IdleClock::default();
        let mut view = View::default();
        idle.observe(secs(0), Seen::Loaded { worked: false });
        assert!(!should_close(&idle, &view, secs(100)), "idle 100 s");
        press(&mut view, Key::Fold, 50);
        assert!(!should_close(&idle, &view, secs(200)), "a key 150 s ago");
        assert!(should_close(&idle, &view, secs(350)), "idle and quiet");
    }

    #[test]
    fn the_question_mark_toggles_the_key_list() {
        let mut view = View::default();
        assert!(!view.help());
        press(&mut view, Key::Help, 1);
        assert!(view.help());
        press(&mut view, Key::Help, 2);
        assert!(!view.help());
        let lines = overlay(70, 10, GlyphSet::Unicode);
        let text: Vec<String> = lines
            .iter()
            .map(|row| row.iter().map(|cell| cell.ch).collect())
            .collect();
        assert!(text
            .iter()
            .any(|line| line.contains("move between tickets")));
        assert!(text.iter().any(|line| line.contains("follow")));
        assert!(text.iter().any(|line| line.contains("quit")));
        assert!(text.iter().any(|line| line.starts_with("c ")));
    }

    #[test]
    fn no_overlay_line_is_wider_than_80_columns_and_ascii_stays_ascii() {
        for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
            for row in overlay(200, 20, glyphs) {
                assert!(row.len() <= 80, "{} cells", row.len());
                if glyphs == GlyphSet::Ascii {
                    assert!(row.iter().all(|cell| cell.ch.is_ascii()));
                }
            }
        }
    }

    #[test]
    fn c_toggles_hiding_and_leaves_the_cursor_alone() {
        let mut view = View::default();
        assert_eq!(view.fold(), Folding::On, "hiding by default");
        press(&mut view, Key::Right, 1);
        let before = view.clone();
        assert_eq!(press(&mut view, Key::Fold, 50), Step::Redraw);
        assert_eq!(view.fold(), Folding::Off);
        assert_eq!(view.cursor, before.cursor);
        assert_eq!(view.last_key, Some(secs(50)), "c is a key");
        press(&mut view, Key::Fold, 60);
        assert_eq!(view.fold(), Folding::On);
        assert_eq!(view.cursor, before.cursor);
    }

    #[test]
    fn q_quits_and_ctrl_c_interrupts() {
        let mut view = View::default();
        assert_eq!(parse_keys(b"q"), [Key::Quit]);
        assert_eq!(parse_keys(&[0x03]), [Key::Interrupt]);
        assert_eq!(press(&mut view, Key::Quit, 1), Step::Quit);
        assert_eq!(press(&mut view, Key::Interrupt, 1), Step::Interrupt);
    }

    #[test]
    fn a_move_with_nothing_that_way_shows_a_notice_for_two_seconds() {
        let mut view = View::default();
        press(&mut view, Key::Left, 1);
        assert_eq!(view.notice(), Some("no ticket that way"));
        assert_eq!(view.selected(), None, "the selection stays");
        assert!(!view.tick(secs(2)));
        assert_eq!(view.notice(), Some("no ticket that way"));
        assert!(view.tick(secs(3)), "the notice ends: redraw");
        assert_eq!(view.notice(), None);
        press(&mut view, Key::Right, 4);
        assert_eq!(view.notice(), None, "a key that acts says nothing");
    }

    #[test]
    fn f_with_no_worked_ticket_shows_a_notice() {
        let mut view = View::default();
        view.press(Key::Follow, secs(1), window(), None, false);
        assert_eq!(view.notice(), Some("no worked ticket to follow"));
        view.press(Key::Follow, secs(2), window(), None, true);
        assert_eq!(view.notice(), None);
    }

    #[test]
    fn the_notice_takes_the_screens_last_row_and_no_other() {
        let mut rows = overlay(40, 8, GlyphSet::Unicode);
        let kept = rows.clone();
        put_notice(&mut rows, "no ticket that way", 40, 12);
        assert_eq!(rows.len(), 12);
        assert_eq!(rows[..8], kept[..], "the key list keeps its lines");
        let last: String = rows[11].iter().map(|cell| cell.ch).collect();
        assert_eq!(last, "no ticket that way");
    }
}
