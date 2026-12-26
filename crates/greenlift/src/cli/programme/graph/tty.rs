//! The graph viewer's loop: what it loads, watches and draws. The terminal
//! itself is the shared shell's ([`crate::cli::tui`]).

use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use greenlift_core::procs::terminal;
use greenlift_programme::programme::graph::{self, Nav, Window};
use greenlift_programme::programme::render::GlyphSet;

use super::view::{self, Step, View};
use super::Loaded;
use crate::cli::tui::shell::{self, Exit, KeyRead, Screen};
use crate::cli::tui::Palette;

const STAT_EVERY: Duration = Duration::from_secs(1);
const RELOAD_EVERY: Duration = Duration::from_secs(60);
/// After a failed load, the next attempt waits at least this long.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(10);

/// Loads the graph again; called from a worker thread, one at a time.
pub(super) type Reload = Arc<dyn Fn() -> Result<Loaded, String> + Send + Sync + 'static>;

/// How the viewer was asked to draw.
pub(super) struct Settings {
    pub glyphs: GlyphSet,
    pub palette: Palette,
    pub flag_size: (usize, usize),
    /// The herdr pane the viewer runs in, closed once the programme is idle.
    pub close_pane: Option<String>,
}

/// The modification time of each watched file, `None` for a missing one.
type Stamps = Vec<Option<SystemTime>>;

/// A load running on a worker thread.
struct Pending {
    result: mpsc::Receiver<Result<Loaded, String>>,
    /// The watched files' stamps when it started, once their paths are known.
    stamped: Option<Stamps>,
}

fn stamp(paths: &[PathBuf]) -> Stamps {
    paths
        .iter()
        .map(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
        }) // a missing file is a stamp of its own
        .collect()
}

/// What went wrong that the viewer shows and goes on from.
enum Problem {
    /// A load failed; the next attempt is made after a pause.
    Load(String),
    /// herdr's pane could not be asked to close.
    Close(String),
}

impl Problem {
    fn header(&self) -> String {
        match self {
            Self::Load(cause) => format!(
                "refresh failed (retrying): {}",
                cause.lines().next().unwrap_or_default()
            ),
            Self::Close(cause) => format!("cannot close this pane, close it by hand: {cause}"),
        }
    }
}

/// What a composed screen holds: its rows, and the window and cursor map
/// of the graph it drew, if it drew one.
type Composed = (Vec<Vec<graph::Cell>>, Option<Window>, Option<Nav>);

/// What the screen shows, as rows of cells, and the window it drew; a notice
/// the last key left takes the last row, whichever screen is drawn.
fn compose(
    loaded: Option<&Loaded>,
    problem: Option<&Problem>,
    view: &View,
    size: (usize, usize),
    glyphs: GlyphSet,
) -> Composed {
    let (mut rows, window, nav) = compose_screen(loaded, problem, view, size, glyphs);
    if let Some(notice) = view.notice() {
        // A one-row screen keeps a load failure's header over the notice.
        if size.1 >= 2 || problem.is_none() {
            view::put_notice(&mut rows, notice, size.0, size.1);
        }
    }
    (rows, window, nav)
}

fn compose_screen(
    loaded: Option<&Loaded>,
    problem: Option<&Problem>,
    view: &View,
    size: (usize, usize),
    glyphs: GlyphSet,
) -> Composed {
    let (width, height) = size;
    let Some(loaded) = loaded else {
        let cause = match problem {
            Some(Problem::Load(cause)) => cause.as_str(),
            Some(Problem::Close(_)) | None => "nothing loaded",
        };
        return (view::failure_screen(cause, width, height), None, None);
    };
    match graph::frame_scrolled(
        &loaded.input,
        width,
        height,
        glyphs,
        graph::Draw {
            scroll: view.free_left(),
            surface: graph::Surface::Live,
            fold: view.fold(),
            selected: view.selected(),
        },
    ) {
        Err(layout) => (
            view::failure_screen(&layout.to_string(), width, height),
            None,
            None,
        ),
        Ok(drawn) => {
            let mut rows = if view.help() {
                view::overlay(width, height, glyphs)
            } else {
                drawn.frame.rows
            };
            if let (Some(problem), false) = (problem, view.help()) {
                if let Some(first) = rows.first_mut() {
                    *first = view::failure_header(&problem.header(), width);
                }
            }
            rows.truncate(height);
            (rows, drawn.window, drawn.nav)
        }
    }
}

/// The viewer's state between two turns of its loop.
struct Viewer<'a> {
    settings: &'a Settings,
    started: Instant,
    view: View,
    loaded: Option<Loaded>,
    /// The current load failure, cleared by the next load that succeeds.
    problem: Option<Problem>,
    /// Why herdr could not be asked to close the pane; it stays shown.
    close_failure: Option<Problem>,
    worked: std::collections::BTreeSet<String>,
    watched: Option<Stamps>,
    window: Option<Window>,
    /// The cursor map of the last graph drawn.
    nav: Option<Nav>,
    screen: Screen,
    last_stat: Instant,
    last_load: Instant,
    /// When the last load failed, while the failure is current.
    failed_at: Option<Instant>,
    /// The load running on a worker thread, if any, with the watched files'
    /// stamps taken when it started.
    pending: Option<Pending>,
    dirty: bool,
    idle: view::IdleClock,
    closing: bool,
}

impl<'a> Viewer<'a> {
    fn new(settings: &'a Settings, first: Result<Loaded, String>) -> Self {
        let (loaded, problem) = match first {
            Ok(loaded) => (Some(loaded), None),
            Err(cause) => (None, Some(Problem::Load(cause))),
        };
        let now = Instant::now();
        let mut idle = view::IdleClock::default();
        if let Some(loaded) = &loaded {
            idle.observe(
                Duration::ZERO,
                view::Seen::Loaded {
                    worked: !view::worked_ids(&loaded.input).is_empty(),
                },
            );
        }
        Self {
            settings,
            started: now,
            view: View::default(),
            worked: loaded
                .as_ref()
                .map(|l| view::worked_ids(&l.input))
                .unwrap_or_default(),
            watched: loaded.as_ref().map(|l| stamp(&l.watched)),
            loaded,
            failed_at: problem.is_some().then_some(now),
            problem,
            close_failure: None,
            pending: None,
            window: None,
            nav: None,
            screen: Screen::default(),
            last_stat: now,
            last_load: now,
            dirty: true,
            idle,
            closing: false,
        }
    }

    /// Reads the keys typed; `Some` when the viewer must end.
    fn read_keys(&mut self) -> Option<Exit> {
        match shell::read_keys() {
            KeyRead::Quiet => {}
            KeyRead::Ended(exit) => return Some(exit),
            KeyRead::Keys(typed) => {
                for key in typed.keys {
                    match self.view.press(
                        key,
                        self.started.elapsed(),
                        self.window,
                        self.nav.as_ref(),
                        !self.worked.is_empty(),
                    ) {
                        Step::Quit => return Some(Exit::Done),
                        Step::Interrupt => return Some(Exit::Signal(terminal::SIGINT)),
                        Step::Redraw => self.dirty = true,
                    }
                }
            }
        }
        if self.view.tick(self.started.elapsed()) {
            self.dirty = true;
        }
        None
    }

    /// Takes the result of a load that finished, and starts one when a
    /// watched file changed, when nothing loaded yet, or once `RELOAD_EVERY`
    /// passed; stats at most once a second. The load runs on a worker thread,
    /// at most one at a time, and never holds the input loop. After a failed
    /// load the next attempt waits `RETRY_AFTER_FAILURE`.
    fn refresh(&mut self, reload: &Reload) {
        if let Some(pending) = &self.pending {
            let received = match pending.result.try_recv() {
                Ok(load) => load,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Err("the load ended without a result".to_string())
                }
            };
            let stamped = self.pending.take().and_then(|pending| pending.stamped);
            self.take_load(received, stamped);
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_stat) < STAT_EVERY {
            return;
        }
        self.last_stat = now;
        if self
            .failed_at
            .is_some_and(|at| now.duration_since(at) < RETRY_AFTER_FAILURE)
        {
            return;
        }
        let changed = self
            .loaded
            .as_ref()
            .zip(self.watched.as_ref())
            .is_some_and(|(l, before)| &stamp(&l.watched) != before);
        if !changed && self.loaded.is_some() && now.duration_since(self.last_load) < RELOAD_EVERY {
            return;
        }
        self.last_load = now;
        // Stamped before the load reads them: a change while it runs is seen
        // by the next stat, not taken as already loaded.
        let stamped = self.loaded.as_ref().map(|l| stamp(&l.watched));
        let (sender, receiver) = mpsc::channel();
        let work = Arc::clone(reload);
        let spawned = std::thread::Builder::new()
            .name("graph-reload".to_string())
            .spawn(move || {
                let _ = sender.send(work()); // the viewer ended and dropped the receiver
            });
        match spawned {
            Ok(_) => {
                self.pending = Some(Pending {
                    result: receiver,
                    stamped,
                })
            }
            Err(error) => self.take_load(Err(format!("cannot start a reload: {error}")), None),
        }
    }

    /// Takes the result of a load; `stamped` holds the watched files' stamps
    /// from when it started, when the watched paths were known then.
    fn take_load(&mut self, load: Result<Loaded, String>, stamped: Option<Stamps>) {
        match load {
            Ok(fresh) => {
                let ids = view::worked_ids(&fresh.input);
                let seen = view::Seen::Loaded {
                    worked: !ids.is_empty(),
                };
                self.idle.observe(self.started.elapsed(), seen);
                self.worked = ids;
                self.watched = Some(stamped.unwrap_or_else(|| stamp(&fresh.watched)));
                self.loaded = Some(fresh);
                self.problem = None;
                self.failed_at = None;
            }
            Err(cause) => {
                self.idle
                    .observe(self.started.elapsed(), view::Seen::LoadFailed);
                self.problem = Some(Problem::Load(cause));
                self.failed_at = Some(Instant::now());
            }
        }
        self.dirty = true;
    }

    /// Asks herdr to close this pane, once, when the programme has had no
    /// live session for `IDLE_CLOSE`. The detached helper outlives the pane's
    /// hangup. A spawn that fails leaves the pane open and shows its cause in
    /// the header; it is not retried. A ticket opened while the map is
    /// closing gets no map until its tab is reopened.
    fn close_when_idle(&mut self) {
        let Some(pane) = &self.settings.close_pane else {
            return;
        };
        // Someone moving the cursor is reading the map: it stays open.
        let now = self.started.elapsed();
        if self.closing || !view::should_close(&self.idle, &self.view, now) {
            return;
        }
        self.closing = true;
        if let Err(error) = super::super::follow::spawn_closer(pane) {
            self.close_failure = Some(Problem::Close(error.to_string()));
            self.dirty = true;
        }
    }

    /// Redraws what changed; `Some` when the terminal went away.
    fn draw(&mut self) -> Option<Exit> {
        match self.screen.resize(self.settings.flag_size) {
            Ok(true) => self.dirty = true,
            Ok(false) => {}
            Err(exit) => return Some(exit),
        }
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let (rows, drew, nav) = compose(
            self.loaded.as_ref(),
            self.problem.as_ref().or(self.close_failure.as_ref()),
            &self.view,
            self.screen.size(),
            self.settings.glyphs,
        );
        if let Some(window) = drew {
            self.view.drawn(window);
        }
        self.window = drew.or(self.window);
        self.nav = nav.or(self.nav.take());
        self.screen.paint(&rows, self.settings.palette).err()
    }
}

impl Viewer<'_> {
    /// Turns the loop until a key, a signal or a gone terminal ends it.
    fn run_until_exit(&mut self, reload: &Reload) -> Exit {
        loop {
            if let Some(exit) = shell::signal_exit() {
                return exit;
            }
            if let Some(exit) = self.read_keys() {
                return self.settled(exit);
            }
            self.refresh(reload);
            self.close_when_idle();
            if let Some(exit) = self.draw() {
                return exit;
            }
        }
    }

    /// A plain quit while nothing ever loaded reports the load's failure.
    fn settled(&self, exit: Exit) -> Exit {
        match (exit, &self.loaded) {
            (Exit::Done, None) => Exit::NothingLoaded,
            (exit, _) => exit,
        }
    }
}

/// Runs the viewer until it is told to stop. `first` is the first load, a
/// failure shown on screen; `reload` is the later ones. A load failure that
/// is current at the end is written to stderr after the terminal is back,
/// unless the terminal is gone.
pub(super) fn run(
    settings: &Settings,
    first: Result<Loaded, String>,
    reload: &Reload,
) -> std::io::Result<Exit> {
    let (exit, problem) = shell::full_screen(|| {
        let mut viewer = Viewer::new(settings, first);
        let exit = viewer.run_until_exit(reload);
        (exit, viewer.problem)
    })?;
    if let Some(Problem::Load(cause)) = &problem {
        if !shell::terminal_gone() {
            let _ = writeln!(std::io::stderr(), "{cause}"); // stderr closed: nobody to tell
        }
    }
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::tui::Key;

    #[test]
    fn a_notice_shows_on_the_failure_screen_too() {
        let mut view = View::default();
        view.press(Key::Follow, Duration::from_secs(1), None, None, false);
        let (rows, _, _) = compose(None, None, &view, (40, 6), GlyphSet::Unicode);
        assert_eq!(rows.len(), 6);
        let last: String = rows[5].iter().map(|cell| cell.ch).collect();
        assert_eq!(last, "no worked ticket to follow");
    }

    /// The panel's id rule, `─ <id> ───`, names the drawn selection.
    fn panel_id(rows: &[Vec<graph::Cell>]) -> Option<String> {
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
            .find_map(|line| {
                let rest = line.strip_prefix("─ ")?;
                Some(rest.split(' ').next()?.to_string())
            })
    }

    #[test]
    fn an_arrow_moves_the_selection_the_next_frame_draws() {
        use greenlift_programme::programme::graph::{GraphInput, GraphTicket, NodeState};
        let ticket = |id: &str, state, blocked_by: &[&str]| GraphTicket {
            id: id.to_string(),
            name: format!("name of {id}"),
            state,
            blocked_by: blocked_by.iter().map(|b| (*b).to_string()).collect(),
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
        let mut view = View::default();
        let (rows, window, nav) = compose(Some(&loaded), None, &view, (100, 20), GlyphSet::Unicode);
        assert_eq!(panel_id(&rows).as_deref(), Some("a"), "the anchor");
        view.press(
            Key::Right,
            Duration::from_secs(1),
            window,
            nav.as_ref(),
            false,
        );
        let (rows, _, _) = compose(Some(&loaded), None, &view, (100, 20), GlyphSet::Unicode);
        assert_eq!(panel_id(&rows).as_deref(), Some("b"), "moved right");
    }
}
