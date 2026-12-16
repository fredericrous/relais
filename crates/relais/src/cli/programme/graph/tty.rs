//! The terminal side of the full-screen graph: raw mode, the alternate
//! screen, signal flags, waiting on stdin and the redraw loop. The system
//! calls are greenlift-core's (`procs::terminal`), the one module that names
//! a platform API.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use greenlift_core::procs::terminal::{self, Input};
use relais::programme::graph::{self, GlyphSet, GraphInput, Window};

use super::view::{self, Step, View};

/// Waiting for input, which is also how often the size is read.
const INPUT_WAIT_MS: i32 = 250;
const STAT_EVERY: Duration = Duration::from_secs(1);
const RELOAD_EVERY: Duration = Duration::from_secs(60);

const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[2J";
const LEAVE: &[u8] = b"\x1b[0m\x1b[?25h\x1b[?1049l";

/// The signal a handler saw, 0 for none.
static SIGNAL: AtomicI32 = AtomicI32::new(0);
/// Whether the terminal is in the viewer's state and must be put back.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the terminal is gone: nothing is written to it any more.
static GONE: AtomicBool = AtomicBool::new(false);
static SAVED: OnceLock<Mutex<Option<terminal::Settings>>> = OnceLock::new();

/// A graph that was loaded, and the paths whose change says it is stale.
pub(super) struct Loaded {
    pub input: GraphInput,
    pub watched: Vec<PathBuf>,
}

/// How the viewer was asked to draw.
pub(super) struct Settings {
    pub glyphs: GlyphSet,
    pub color: bool,
    pub flag_size: (usize, usize),
    /// The herdr pane the viewer runs in, closed once the programme is idle.
    pub close_pane: Option<String>,
}

/// How the viewer ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Exit {
    /// `q`, Ctrl-C, or the terminal's input ended: exit 0.
    Done,
    /// A signal: exit 128 plus its number.
    Signal(i32),
}

impl Exit {
    pub(super) fn code(self) -> i32 {
        match self {
            Self::Done => 0,
            Self::Signal(number) => 128 + number,
        }
    }
}

/// How the viewer ends once its terminal is gone (a write failed, or input
/// ended): as the signal that interrupted it, when one did, else exit 0.
fn gone_exit() -> Exit {
    GONE.store(true, Ordering::SeqCst);
    match SIGNAL.load(Ordering::SeqCst) {
        0 => Exit::Done,
        signal => Exit::Signal(signal),
    }
}

extern "C" fn record_signal(number: i32) {
    SIGNAL.store(number, Ordering::SeqCst);
}

fn stopping() -> bool {
    SIGNAL.load(Ordering::SeqCst) != 0
}

/// Writes to the terminal; a stop signal ends a write that blocks.
fn write_out(bytes: &[u8]) -> std::io::Result<()> {
    terminal::write_all(bytes, &stopping)
}

/// Puts the terminal back: one write of the leave sequence while the
/// terminal is there to be written to, then the saved settings. Idempotent,
/// and callable from a panic hook.
fn restore_terminal() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    if !GONE.load(Ordering::SeqCst) {
        // Never retried: the exit must go on even when nobody reads the
        // terminal; the settings below are restored regardless.
        terminal::write_once(LEAVE);
    }
    let saved = SAVED
        .get()
        .and_then(|cell| cell.lock().ok().and_then(|slot| *slot));
    if let Some(state) = saved {
        terminal::restore(&state);
    }
}

/// The terminal in the viewer's state until it is dropped.
struct Guard;

impl Guard {
    fn enter() -> std::io::Result<Self> {
        let saved = terminal::settings()?;
        let cell = SAVED.get_or_init(|| Mutex::new(None));
        if let Ok(mut slot) = cell.lock() {
            *slot = Some(saved);
        }
        terminal::enter_raw(&saved)?;
        ACTIVE.store(true, Ordering::SeqCst);
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal();
            previous(info);
        }));
        if let Err(error) = write_out(ENTER) {
            restore_terminal();
            return Err(error);
        }
        Ok(Self)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

fn stamp(paths: &[PathBuf]) -> Vec<Option<SystemTime>> {
    paths
        .iter()
        .map(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
        }) // a missing file is a stamp of its own
        .collect()
}

/// What the screen shows, as rows of cells, and the window it drew.
fn compose(
    loaded: Option<&Loaded>,
    error: Option<&str>,
    view: &View,
    size: (usize, usize),
    glyphs: GlyphSet,
) -> (Vec<Vec<graph::Cell>>, Option<Window>) {
    let (width, height) = size;
    let Some(loaded) = loaded else {
        let cause = error.unwrap_or("nothing loaded");
        return (view::failure_screen(cause, width, height), None);
    };
    match graph::frame_scrolled(
        &loaded.input,
        width,
        height,
        glyphs,
        view.free_left(),
        graph::Surface::Live,
    ) {
        Err(layout) => (
            view::failure_screen(&layout.to_string(), width, height),
            None,
        ),
        Ok((frame, window)) => {
            let mut rows = if view.help() {
                view::overlay(width, height, glyphs)
            } else {
                frame.rows
            };
            if let (Some(cause), false) = (error, view.help()) {
                if let Some(first) = rows.first_mut() {
                    *first = view::failure_header(cause, width);
                }
            }
            rows.truncate(height);
            (rows, window)
        }
    }
}

/// The viewer's state between two turns of its loop.
struct Viewer<'a> {
    settings: &'a Settings,
    started: Instant,
    view: View,
    loaded: Option<Loaded>,
    error: Option<String>,
    worked: std::collections::BTreeSet<String>,
    watched: Option<Vec<Option<SystemTime>>>,
    window: Option<Window>,
    drawn: Vec<String>,
    size: (usize, usize),
    last_stat: Instant,
    last_load: Instant,
    dirty: bool,
    idle: view::IdleClock,
    closing: bool,
}

impl<'a> Viewer<'a> {
    fn new(settings: &'a Settings, first: Result<Loaded, String>) -> Self {
        let (loaded, error) = match first {
            Ok(loaded) => (Some(loaded), None),
            Err(cause) => (None, Some(cause)),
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
            error,
            window: None,
            drawn: Vec::new(),
            size: (0, 0),
            last_stat: now,
            last_load: now,
            dirty: true,
            idle,
            closing: false,
        }
    }

    /// Reads the keys typed; `Some` when the viewer must end.
    fn read_keys(&mut self) -> Option<Exit> {
        match terminal::wait_input(INPUT_WAIT_MS) {
            Input::Idle | Input::Interrupted => {}
            Input::Ended => return Some(gone_exit()),
            Input::Bytes(bytes) => {
                for key in view::parse_keys(&bytes) {
                    match self.view.press(key, self.started.elapsed(), self.window) {
                        Step::Quit => return Some(Exit::Done),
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

    /// Reloads the graph when a watched file changed, when nothing loaded
    /// yet, or once `RELOAD_EVERY` passed; stats at most once a second.
    fn refresh(&mut self, reload: &mut dyn FnMut() -> Result<Loaded, String>) {
        let now = Instant::now();
        if now.duration_since(self.last_stat) < STAT_EVERY {
            return;
        }
        self.last_stat = now;
        let changed = self
            .loaded
            .as_ref()
            .zip(self.watched.as_ref())
            .is_some_and(|(l, before)| &stamp(&l.watched) != before);
        if !changed && self.loaded.is_some() && now.duration_since(self.last_load) < RELOAD_EVERY {
            return;
        }
        self.last_load = now;
        match reload() {
            Ok(fresh) => {
                let ids = view::worked_ids(&fresh.input);
                if ids != self.worked {
                    self.view.worked_changed(self.started.elapsed());
                }
                let seen = view::Seen::Loaded {
                    worked: !ids.is_empty(),
                };
                self.idle.observe(self.started.elapsed(), seen);
                self.worked = ids;
                self.watched = Some(stamp(&fresh.watched));
                self.loaded = Some(fresh);
                self.error = None;
            }
            Err(cause) => {
                self.idle
                    .observe(self.started.elapsed(), view::Seen::LoadFailed);
                self.error = Some(cause);
            }
        }
        self.dirty = true;
    }

    /// Asks herdr to close this pane, once, when the programme has had no
    /// live session for `IDLE_CLOSE`. The detached helper outlives the pane's
    /// hangup; a spawn that fails leaves the pane open.
    fn close_when_idle(&mut self) {
        let Some(pane) = &self.settings.close_pane else {
            return;
        };
        if self.closing || !self.idle.due(self.started.elapsed()) {
            return;
        }
        self.closing = super::super::follow::spawn_closer(pane).is_ok();
    }

    /// Redraws what changed; `Some` when the terminal went away.
    fn draw(&mut self) -> Option<Exit> {
        let current = terminal::size().unwrap_or(self.settings.flag_size);
        if current != self.size {
            self.size = current;
            self.drawn.clear();
            if write_out(b"\x1b[2J").is_err() {
                return Some(gone_exit());
            }
            self.dirty = true;
        }
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let (rows, drew) = compose(
            self.loaded.as_ref(),
            self.error.as_deref(),
            &self.view,
            self.size,
            self.settings.glyphs,
        );
        self.window = drew.or(self.window);
        let next: Vec<String> = rows
            .iter()
            .map(|row| view::render_row(row, self.settings.color))
            .collect();
        let bytes = view::diff(&self.drawn, &next);
        self.drawn = next;
        if !bytes.is_empty() && write_out(bytes.as_bytes()).is_err() {
            return Some(gone_exit());
        }
        None
    }
}

/// Runs the viewer until it is told to stop. `first` is the first load, a
/// failure shown on screen; `reload` is the later ones.
pub(super) fn run(
    settings: &Settings,
    first: Result<Loaded, String>,
    reload: &mut dyn FnMut() -> Result<Loaded, String>,
) -> std::io::Result<Exit> {
    terminal::on_stop_signals(record_signal)?;
    let _guard = Guard::enter()?;
    let mut viewer = Viewer::new(settings, first);
    loop {
        let signal = SIGNAL.load(Ordering::SeqCst);
        if signal != 0 {
            if signal == terminal::SIGHUP {
                GONE.store(true, Ordering::SeqCst);
            }
            return Ok(Exit::Signal(signal));
        }
        if let Some(exit) = viewer.read_keys() {
            return Ok(exit);
        }
        viewer.refresh(reload);
        viewer.close_when_idle();
        if let Some(exit) = viewer.draw() {
            return Ok(exit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_exits_with_128_plus_its_number() {
        assert_eq!(Exit::Done.code(), 0);
        assert_eq!(Exit::Signal(terminal::SIGTERM).code(), 143);
        assert_eq!(Exit::Signal(terminal::SIGINT).code(), 130);
        assert_eq!(Exit::Signal(terminal::SIGHUP).code(), 129);
    }
}
