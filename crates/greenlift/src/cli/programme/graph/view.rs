//! The interactive viewer's pure parts: the follow/free state machine, the
//! key-list overlay and the load-failure screens. No terminal and no clock are touched here: time is an
//! explicit `Duration` since the viewer started.

use std::collections::BTreeSet;
use std::time::Duration;

use greenlift_programme::programme::graph::{Folding, GraphInput, Move, Nav, NodeState, Window};
use greenlift_programme::programme::render::{Cell, GlyphSet, Style};

use crate::cli::tui::Key;

/// Without a key for this long a free view, cursor and all, follows the
/// worked tickets again: long enough to read the detail panel.
pub(super) const IDLE_FOLLOW: Duration = Duration::from_secs(300);
/// A change in the worked tickets does not move a view the person touched
/// this recently.
pub(super) const KEY_QUIET: Duration = Duration::from_secs(10);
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

/// Whether the window follows the worked tickets or the person moved the
/// cursor, and which ticket the cursor is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct View {
    /// The left column of a free view; `None` follows.
    free: Option<usize>,
    /// The ticket the cursor chose; `None` selects the followed one.
    selected: Option<String>,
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
            free: None,
            selected: None,
            last_key: None,
            help: false,
            fold: Folding::On,
            notice: None,
        }
    }
}

impl View {
    pub(super) fn free_left(&self) -> Option<usize> {
        self.free
    }

    pub(super) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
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
        let to = match key {
            Key::Quit => return Step::Quit,
            Key::Interrupt => return Step::Interrupt,
            Key::Fold => {
                // Hiding is a display choice: it neither pauses follow nor counts as a key.
                self.fold = match self.fold {
                    Folding::On => Folding::Off,
                    Folding::Off => Folding::On,
                };
                return Step::Redraw;
            }
            Key::Up => Some(Move::Up),
            Key::Down => Some(Move::Down),
            Key::Left => Some(Move::Left),
            Key::Right => Some(Move::Right),
            Key::Home => Some(Move::First),
            Key::End => Some(Move::Last),
            Key::Help | Key::Follow => None,
        };
        self.last_key = Some(now);
        match (key, to) {
            (Key::Help, _) => self.help = !self.help,
            (Key::Follow, _) => {
                self.free = None;
                self.selected = None;
                if !worked {
                    self.notice = Some(("no worked ticket to follow", now + NOTICE_FOR));
                }
            }
            (_, Some(to)) => {
                if let Some(nav) = nav {
                    match nav.step(self.selected.as_deref(), to) {
                        Some(id) => {
                            self.selected = Some(id);
                            self.free = Some(self.free.or(window.map(|w| w.left)).unwrap_or(0));
                        }
                        None => {
                            self.notice = Some(("no ticket that way", now + NOTICE_FOR));
                        }
                    }
                }
            }
            (_, None) => {}
        }
        Step::Redraw
    }

    /// The window a frame drew: a free view keeps the left column the
    /// frame moved to, so the selection stays in view.
    pub(super) fn drawn(&mut self, window: Window) {
        if self.free.is_some() {
            self.free = Some(window.left);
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
        if (self.free.is_some() || self.selected.is_some()) && self.quiet(now) {
            self.free = None;
            self.selected = None;
            changed = true;
        }
        changed
    }

    /// The set of worked tickets changed: follow again, unless a key came
    /// within [`KEY_QUIET`] or the cursor chose a ticket, which only `f` or
    /// the idle return give up. Returns whether the view changed.
    pub(super) fn worked_changed(&mut self, now: Duration) -> bool {
        if self.selected.is_some() {
            return false;
        }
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
            "c             show or hide closed work far from open tickets".to_string(),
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
    fn a_change_in_the_worked_tickets_keeps_a_chosen_selection() {
        let mut view = View::default();
        press(&mut view, Key::Right, 100);
        assert!(!view.worked_changed(secs(111)), "11 s after a move");
        assert!(!view.worked_changed(secs(130)));
        assert_eq!(view.selected(), Some("b"));
        assert!(view.free_left().is_some());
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
    fn the_pane_may_close_only_after_five_quiet_minutes() {
        let mut view = View::default();
        assert!(view.quiet(secs(1)), "no key yet");
        press(&mut view, Key::Down, 10);
        assert!(!view.quiet(secs(200)));
        assert!(view.quiet(secs(310)));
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
    fn c_toggles_hiding_and_leaves_the_view_and_last_key_alone() {
        let mut view = View::default();
        assert_eq!(view.fold(), Folding::On, "hiding by default");
        press(&mut view, Key::Right, 1);
        let before = view.clone();
        assert_eq!(press(&mut view, Key::Fold, 50), Step::Redraw);
        assert_eq!(view.fold(), Folding::Off);
        assert_eq!(view.free, before.free);
        assert_eq!(view.selected, before.selected);
        assert_eq!(view.last_key, before.last_key);
        press(&mut view, Key::Fold, 60);
        assert_eq!(view, before);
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
