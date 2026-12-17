//! The interactive viewer's pure parts: the follow/free state machine, the
//! key-list overlay and the load-failure screens. No terminal and no clock are touched here: time is an
//! explicit `Duration` since the viewer started.

use std::collections::BTreeSet;
use std::time::Duration;

use greenlift_programme::programme::graph::{Folding, GraphInput, NodeState, Window};
use greenlift_programme::programme::render::{Cell, GlyphSet, Style};

use crate::cli::tui::Key;

/// Without a key for this long a free view follows the worked tickets again.
pub(super) const IDLE_FOLLOW: Duration = Duration::from_secs(30);
/// A change in the worked tickets does not move a view the person touched
/// this recently.
pub(super) const KEY_QUIET: Duration = Duration::from_secs(10);

/// What a key asks of the loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Redraw,
    Quit,
    /// Ctrl-C: the viewer ends as a SIGINT would end it.
    Interrupt,
}

/// Whether the window follows the worked tickets or the person moved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct View {
    /// The left column of a free view; `None` follows.
    free: Option<usize>,
    last_key: Option<Duration>,
    help: bool,
    /// Whether far closed tickets share one row per depth.
    fold: Folding,
}

impl Default for View {
    fn default() -> Self {
        Self {
            free: None,
            last_key: None,
            help: false,
            fold: Folding::On,
        }
    }
}

impl View {
    pub(super) fn free_left(&self) -> Option<usize> {
        self.free
    }

    pub(super) fn help(&self) -> bool {
        self.help
    }

    pub(super) fn fold(&self) -> Folding {
        self.fold
    }

    /// One key at `now`, over the window last drawn.
    pub(super) fn press(&mut self, key: Key, now: Duration, window: Option<Window>) -> Step {
        match key {
            Key::Quit => return Step::Quit,
            Key::Interrupt => return Step::Interrupt,
            Key::Fold => {
                // Folding is a display choice: it neither pauses follow nor counts as a key.
                self.fold = match self.fold {
                    Folding::On => Folding::Off,
                    Folding::Off => Folding::On,
                };
                return Step::Redraw;
            }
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
                        Key::End
                        | Key::Help
                        | Key::Follow
                        | Key::Fold
                        | Key::Quit
                        | Key::Interrupt => window.last_left(),
                    };
                    self.free = Some(target.min(window.last_left()));
                }
            }
            // Answered by the match above.
            Key::Fold | Key::Quit | Key::Interrupt => {}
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
        (
            "c             fold far closed work; a fold shows first, last id".to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::tui::rows::parse_keys;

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
        assert!(text.iter().any(|line| line.starts_with("c ")));
    }

    #[test]
    fn no_overlay_line_is_wider_than_80_columns() {
        for glyphs in [GlyphSet::Unicode, GlyphSet::Ascii] {
            for row in overlay(200, 20, glyphs) {
                assert!(row.len() <= 80, "{} cells", row.len());
            }
        }
    }

    #[test]
    fn c_toggles_fold_and_leaves_free_and_last_key_alone() {
        let mut view = View::default();
        assert_eq!(view.fold(), Folding::On, "folded by default");
        view.press(Key::Right, secs(1), window());
        let before = view.clone();
        assert_eq!(view.press(Key::Fold, secs(50), window()), Step::Redraw);
        assert_eq!(view.fold(), Folding::Off);
        assert_eq!(view.free, before.free);
        assert_eq!(view.last_key, before.last_key);
        view.press(Key::Fold, secs(60), window());
        assert_eq!(view, before);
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
}
