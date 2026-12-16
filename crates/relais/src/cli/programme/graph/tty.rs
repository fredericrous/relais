//! The terminal side of the full-screen graph: raw mode, the alternate
//! screen, signal flags, waiting on stdin and the redraw loop. The system
//! calls are greenlift-core's (`procs::terminal`), the one module that names
//! a platform API.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant, SystemTime};

use greenlift_core::procs::terminal::{self, Input};
use greenlift_programme::programme::graph::{self, GlyphSet, Window};

use super::view::{self, Palette, Step, View};
use super::Loaded;

/// Waiting for input, which is also how often the size is read.
const INPUT_WAIT_MS: i32 = 250;
const STAT_EVERY: Duration = Duration::from_secs(1);
const RELOAD_EVERY: Duration = Duration::from_secs(60);
/// After a failed load, the next attempt waits at least this long.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(10);

const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[2J";
const LEAVE: &[u8] = b"\x1b[0m\x1b[?25h\x1b[?1049l";

/// The signal a handler saw, 0 for none.
static SIGNAL: AtomicI32 = AtomicI32::new(0);
/// Whether the terminal is in the viewer's state and must be put back.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the terminal is gone: nothing is written to it any more.
static GONE: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK: Once = Once::new();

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

/// How the viewer ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Exit {
    /// `q`, or the terminal's input ended: exit 0.
    Done,
    /// `q` while no load ever succeeded: exit 1, the load's failure.
    NothingLoaded,
    /// A signal, or Ctrl-C as the byte `0x03` (SIGINT): exit 128 plus its
    /// number, 130 for Ctrl-C.
    Signal(i32),
}

impl Exit {
    pub(super) fn code(self) -> i32 {
        match self {
            Self::Done => 0,
            Self::NothingLoaded => 1,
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
fn restore_terminal(saved: &terminal::Settings) {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    if !GONE.load(Ordering::SeqCst) {
        // Never retried: the exit must go on even when nobody reads the
        // terminal; the settings below are restored regardless.
        terminal::write_once(LEAVE);
    }
    terminal::restore(saved);
}

/// The terminal in the viewer's state until it is dropped; it holds the
/// settings to put back.
struct Guard {
    saved: terminal::Settings,
}

impl Guard {
    fn enter() -> std::io::Result<Self> {
        let saved = terminal::settings()?;
        terminal::enter_raw(&saved)?;
        ACTIVE.store(true, Ordering::SeqCst);
        PANIC_HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore_terminal(&saved);
                previous(info);
            }));
        });
        if let Err(error) = write_out(ENTER) {
            restore_terminal(&saved);
            return Err(error);
        }
        Ok(Self { saved })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        restore_terminal(&self.saved);
    }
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

/// What the screen shows, as rows of cells, and the window it drew.
fn compose(
    loaded: Option<&Loaded>,
    problem: Option<&Problem>,
    view: &View,
    size: (usize, usize),
    glyphs: GlyphSet,
) -> (Vec<Vec<graph::Cell>>, Option<Window>) {
    let (width, height) = size;
    let Some(loaded) = loaded else {
        let cause = match problem {
            Some(Problem::Load(cause)) => cause.as_str(),
            Some(Problem::Close(_)) | None => "nothing loaded",
        };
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
            if let (Some(problem), false) = (problem, view.help()) {
                if let Some(first) = rows.first_mut() {
                    *first = view::failure_header(&problem.header(), width);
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
    /// The current load failure, cleared by the next load that succeeds.
    problem: Option<Problem>,
    /// Why herdr could not be asked to close the pane; it stays shown.
    close_failure: Option<Problem>,
    worked: std::collections::BTreeSet<String>,
    watched: Option<Stamps>,
    window: Option<Window>,
    drawn: Vec<String>,
    size: (usize, usize),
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
                if ids != self.worked {
                    self.view.worked_changed(self.started.elapsed());
                }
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
        if self.closing || !self.idle.due(self.started.elapsed()) {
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
            self.problem.as_ref().or(self.close_failure.as_ref()),
            &self.view,
            self.size,
            self.settings.glyphs,
        );
        self.window = drew.or(self.window);
        let next: Vec<String> = rows
            .iter()
            .map(|row| view::render_row(row, self.settings.palette))
            .collect();
        let bytes = view::diff(&self.drawn, &next);
        self.drawn = next;
        if !bytes.is_empty() && write_out(bytes.as_bytes()).is_err() {
            return Some(gone_exit());
        }
        None
    }
}

impl Viewer<'_> {
    /// Turns the loop until a key, a signal or a gone terminal ends it.
    fn run_until_exit(&mut self, reload: &Reload) -> Exit {
        loop {
            let signal = SIGNAL.load(Ordering::SeqCst);
            if signal != 0 {
                if signal == terminal::SIGHUP {
                    GONE.store(true, Ordering::SeqCst);
                }
                return Exit::Signal(signal);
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
    terminal::on_stop_signals(record_signal)?;
    let guard = Guard::enter()?;
    let mut viewer = Viewer::new(settings, first);
    let exit = viewer.run_until_exit(reload);
    drop(guard);
    if let Some(Problem::Load(cause)) = &viewer.problem {
        if !GONE.load(Ordering::SeqCst) {
            let _ = writeln!(std::io::stderr(), "{cause}"); // stderr closed: nobody to tell
        }
    }
    Ok(exit)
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
