//! The map as a [`Pane`] of the shared loop: the cursor, the hiding of far
//! closed work and the key list, over the last graph drawn.

#[cfg(unix)]
use std::time::Duration;

use greenlift_view::run::Pane;
#[cfg(unix)]
use greenlift_view::run::Step;
#[cfg(unix)]
use greenlift_view::tui::Key;

use crate::{frame, Frame, GlyphSet, GraphInput, LayoutError};
#[cfg(unix)]
use crate::{frame_scrolled, Cell, Draw, Nav, Surface, Window};

#[cfg(unix)]
mod cursor;

// A piped `--once` frame with no height set still carries the legend.
const _: () = assert!(greenlift_view::run::DEFAULT_HEIGHT >= crate::LEGEND_MIN_HEIGHT);

/// The map's state between frames.
#[derive(Default)]
pub struct MapPane {
    #[cfg(unix)]
    view: cursor::View,
    /// The window of the last graph drawn.
    #[cfg(unix)]
    window: Option<Window>,
    /// The cursor map of the last graph drawn.
    #[cfg(unix)]
    nav: Option<Nav>,
}

impl Pane for MapPane {
    type Error = LayoutError;

    fn once(
        &self,
        input: &GraphInput,
        size: (usize, usize),
        glyphs: GlyphSet,
    ) -> Result<Frame, LayoutError> {
        frame(input, size.0, size.1, glyphs)
    }

    #[cfg(unix)]
    fn press(&mut self, key: Key, now: Duration, worked: bool) -> Step {
        self.view
            .press(key, now, self.window, self.nav.as_ref(), worked)
    }

    #[cfg(unix)]
    fn tick(&mut self, now: Duration) -> bool {
        self.view.tick(now)
    }

    #[cfg(unix)]
    fn quiet(&self, now: Duration) -> bool {
        self.view.quiet(now)
    }

    #[cfg(unix)]
    fn notice(&self) -> Option<&'static str> {
        self.view.notice()
    }

    /// A frame that drew no graph leaves the window and cursor map as they
    /// were.
    #[cfg(unix)]
    fn compose(
        &mut self,
        input: &GraphInput,
        size: (usize, usize),
        glyphs: GlyphSet,
    ) -> Result<Vec<Vec<Cell>>, LayoutError> {
        let (width, height) = size;
        let drawn = frame_scrolled(
            input,
            width,
            height,
            glyphs,
            Draw {
                scroll: self.view.free_left(),
                surface: Surface::Live,
                fold: self.view.fold(),
                selected: self.view.selected(),
            },
        )?;
        let rows = if self.view.help() {
            cursor::overlay(width, height, glyphs)
        } else {
            drawn.frame.rows
        };
        if let Some(window) = drawn.window {
            self.view.drawn(window);
            self.window = Some(window);
        }
        if let Some(nav) = drawn.nav {
            self.nav = Some(nav);
        }
        Ok(rows)
    }

    #[cfg(unix)]
    fn covers_header(&self) -> bool {
        self.view.help()
    }
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use greenlift_view::load::Loaded;
    use greenlift_view::run::{compose, should_close, IdleClock, Problem, Seen};

    use super::*;
    use crate::{GraphTicket, NodeState};

    #[test]
    fn a_notice_shows_on_the_failure_screen_too() {
        let mut pane = MapPane::default();
        pane.press(Key::Follow, Duration::from_secs(1), false);
        let rows = compose(None, None, &mut pane, (40, 6), GlyphSet::Unicode);
        assert_eq!(rows.len(), 6);
        let last: String = rows[5].iter().map(|cell| cell.ch).collect();
        assert_eq!(last, "no worked ticket to follow");
    }

    /// The panel's id rule, `─ <id> ───`, names the drawn selection.
    fn panel_id(rows: &[Vec<Cell>]) -> Option<String> {
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
            .find_map(|line| {
                let rest = line.strip_prefix("─ ")?;
                Some(rest.split(' ').next()?.to_string())
            })
    }

    #[test]
    fn an_arrow_moves_the_selection_the_next_frame_draws() {
        let ticket = |id: &str, state, blocked_by: &[&str]| GraphTicket {
            id: id.to_string(),
            name: format!("name of {id}"),
            state,
            blocked_by: blocked_by.iter().map(|b| (*b).to_string()).collect(),
            hold: None,
        };
        let loaded = Loaded {
            input: GraphInput {
                slug: "demo".to_string(),
                paused: false,
                tickets: vec![
                    ticket("a", NodeState::Ready, &[]),
                    ticket("b", NodeState::Blocked, &["a"]),
                ],
            },
            watched: Vec::new(),
        };
        let mut pane = MapPane::default();
        let rows = compose(Some(&loaded), None, &mut pane, (100, 20), GlyphSet::Unicode);
        assert_eq!(panel_id(&rows).as_deref(), Some("a"), "the anchor");
        pane.press(Key::Right, Duration::from_secs(1), false);
        let rows = compose(Some(&loaded), None, &mut pane, (100, 20), GlyphSet::Unicode);
        assert_eq!(panel_id(&rows).as_deref(), Some("b"), "moved right");
    }

    #[test]
    fn a_failed_refresh_heads_the_graph_but_not_the_key_list() {
        let loaded = Loaded {
            input: GraphInput {
                slug: "demo".to_string(),
                paused: false,
                tickets: Vec::new(),
            },
            watched: Vec::new(),
        };
        let problem = Problem::Load("boom".to_string());
        let lines = |pane: &mut MapPane, height| -> Vec<String> {
            compose(
                Some(&loaded),
                Some(&problem),
                pane,
                (60, height),
                GlyphSet::Unicode,
            )
            .iter()
            .map(|row| row.iter().map(|cell| cell.ch).collect())
            .collect()
        };
        let header = "refresh failed (retrying): boom";
        let mut pane = MapPane::default();
        assert!(lines(&mut pane, 20)[0].starts_with(header));
        pane.press(Key::Follow, Duration::from_secs(1), false);
        assert!(
            lines(&mut pane, 1)[0].starts_with(header),
            "over the notice"
        );
        pane.press(Key::Help, Duration::from_secs(2), false);
        let keys = lines(&mut pane, 20);
        assert!(keys.iter().all(|line| !line.starts_with(header)));
    }

    #[test]
    fn the_pane_closes_when_idle_and_quiet_and_not_before() {
        let secs = Duration::from_secs;
        let mut idle = IdleClock::default();
        let mut pane = MapPane::default();
        idle.observe(secs(0), Seen::Loaded { worked: false });
        assert!(!should_close(&idle, &pane, secs(100)), "idle 100 s");
        pane.press(Key::Fold, secs(50), true);
        assert!(!should_close(&idle, &pane, secs(200)), "a key 150 s ago");
        assert!(should_close(&idle, &pane, secs(350)), "idle and quiet");
    }
}
