//! The loop a view runs in: what it loads, watches, refreshes and closes,
//! and the failure and notice rows laid over what the view ([`Pane`]) draws.
//! `--once`, `--ascii` and the size are settled here too. The terminal itself
//! is the shared shell's ([`crate::tui`]).

#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::mpsc::{self, TryRecvError};
#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::time::{Duration, Instant, SystemTime};

#[cfg(unix)]
use greenlift_core::procs::terminal;

#[cfg(unix)]
use crate::cells::{Cell, Style};
use crate::cells::{Frame, GlyphSet};
#[cfg(unix)]
use crate::load::Loaded;
use crate::model::GraphInput;
#[cfg(unix)]
use crate::tui::shell::{self, Exit, KeyRead, Screen};
use crate::tui::{dimension, glyph_set, interactive_terminal, measured_terminal_size};
#[cfg(unix)]
use crate::tui::{Key, Palette};

const DEFAULT_WIDTH: usize = 80;
pub const DEFAULT_HEIGHT: usize = 24;

/// What a key asks of the loop.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Redraw,
    Quit,
    /// Ctrl-C: the viewer ends as a SIGINT would end it.
    Interrupt,
}

/// One view of a programme's tickets: what it draws, and the state its keys
/// move. Times are durations since the viewer started.
pub trait Pane {
    /// Why the view cannot draw its tickets.
    type Error: std::fmt::Display;

    /// The frame `--once` prints, or why the tickets cannot be drawn.
    fn once(
        &self,
        input: &GraphInput,
        size: (usize, usize),
        glyphs: GlyphSet,
    ) -> Result<Frame, Self::Error>;

    /// One key at `now`; `worked` says whether a ticket is worked.
    #[cfg(unix)]
    fn press(&mut self, key: Key, now: Duration, worked: bool) -> Step;

    /// Time passing; whether the view changed.
    #[cfg(unix)]
    fn tick(&mut self, now: Duration) -> bool;

    /// Whether nobody has pressed a key for long enough for the pane to close.
    #[cfg(unix)]
    fn quiet(&self, now: Duration) -> bool;

    /// The footer notice a key that could not act left, while it lasts.
    #[cfg(unix)]
    fn notice(&self) -> Option<&'static str>;

    /// The live screen's rows, or why the tickets cannot be drawn.
    #[cfg(unix)]
    fn compose(
        &mut self,
        input: &GraphInput,
        size: (usize, usize),
        glyphs: GlyphSet,
    ) -> Result<Vec<Vec<Cell>>, Self::Error>;

    /// Whether what is shown takes the place of the graph (the key list): no
    /// failure header goes over it.
    #[cfg(unix)]
    fn covers_header(&self) -> bool;
}

/// How a view was asked to draw.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    pub once: bool,
    pub ascii: bool,
    pub width: Option<u16>,
    pub height: Option<u16>,
}

/// How a view draws, settled from the request and its surroundings.
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    /// Full-screen: no `--once`, two terminals and a `TERM` that can draw.
    pub interactive: bool,
    pub size: (usize, usize),
    pub glyphs: GlyphSet,
}

/// `--width` or `--height` given to a full-screen run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeNeedsOnce;

impl std::fmt::Display for SizeNeedsOnce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("--width and --height need --once")
    }
}

impl std::error::Error for SizeNeedsOnce {}

/// Settles how to draw; `lookup` reads an environment variable.
pub fn setup(
    request: Request,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<Setup, SizeNeedsOnce> {
    use std::io::IsTerminal;

    let interactive = !request.once
        && interactive_terminal(
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
            lookup("TERM").as_deref(),
        );
    if interactive && (request.width.is_some() || request.height.is_some()) {
        return Err(SizeNeedsOnce);
    }
    let measured = measured_terminal_size();
    let size = (
        dimension(
            request.width,
            lookup("COLUMNS").as_deref(),
            measured.map_or(DEFAULT_WIDTH, |(columns, _)| columns),
        ),
        dimension(
            request.height,
            lookup("LINES").as_deref(),
            measured.map_or(DEFAULT_HEIGHT, |(_, rows)| rows),
        ),
    );
    Ok(Setup {
        interactive,
        size,
        glyphs: glyph_set(request.ascii.then_some(GlyphSet::Ascii), lookup),
    })
}

#[cfg(unix)]
const STAT_EVERY: Duration = Duration::from_secs(1);
#[cfg(unix)]
const RELOAD_EVERY: Duration = Duration::from_secs(60);
#[cfg(unix)]
/// After a failed load, the next attempt waits at least this long.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(10);

#[cfg(unix)]
/// Loads the graph again; called from a worker thread, one at a time.
pub type Reload = Arc<dyn Fn() -> Result<Loaded, String> + Send + Sync + 'static>;

/// Asks the multiplexer to close the viewer's pane.
#[cfg(unix)]
pub type CloseSelf = Box<dyn Fn() -> std::io::Result<()>>;

/// How the full-screen viewer draws, and how it closes itself.
#[cfg(unix)]
pub struct Settings {
    pub glyphs: GlyphSet,
    pub palette: Palette,
    pub flag_size: (usize, usize),
    /// Closes the pane once the programme is idle; `None` outside a pane
    /// that can be closed.
    pub close: Option<CloseSelf>,
}

#[cfg(unix)]
/// The modification time of each watched file, `None` for a missing one.
type Stamps = Vec<Option<SystemTime>>;

#[cfg(unix)]
/// A load running on a worker thread.
struct Pending {
    result: mpsc::Receiver<Result<Loaded, String>>,
    /// The watched files' stamps when it started, once their paths are known.
    stamped: Option<Stamps>,
}

#[cfg(unix)]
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
#[cfg(unix)]
pub enum Problem {
    /// A load failed; the next attempt is made after a pause.
    Load(String),
    /// herdr's pane could not be asked to close.
    Close(String),
}

#[cfg(unix)]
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

/// What the screen shows, as rows of cells; a notice the last key left takes
/// the last row, whichever screen is drawn.
#[cfg(unix)]
pub fn compose<P: Pane>(
    loaded: Option<&Loaded>,
    problem: Option<&Problem>,
    pane: &mut P,
    size: (usize, usize),
    glyphs: GlyphSet,
) -> Vec<Vec<Cell>> {
    let mut rows = compose_screen(loaded, problem, pane, size, glyphs);
    if let Some(notice) = pane.notice() {
        // A one-row screen keeps a load failure's header over the notice.
        if size.1 >= 2 || problem.is_none() {
            put_notice(&mut rows, notice, size.0, size.1);
        }
    }
    rows
}

#[cfg(unix)]
fn compose_screen<P: Pane>(
    loaded: Option<&Loaded>,
    problem: Option<&Problem>,
    pane: &mut P,
    size: (usize, usize),
    glyphs: GlyphSet,
) -> Vec<Vec<Cell>> {
    let (width, height) = size;
    let Some(loaded) = loaded else {
        let cause = match problem {
            Some(Problem::Load(cause)) => cause.as_str(),
            Some(Problem::Close(_)) | None => "nothing loaded",
        };
        return failure_screen(cause, width, height);
    };
    match pane.compose(&loaded.input, size, glyphs) {
        Err(cause) => failure_screen(&cause.to_string(), width, height),
        Ok(mut rows) => {
            if let (Some(problem), false) = (problem, pane.covers_header()) {
                if let Some(first) = rows.first_mut() {
                    *first = failure_header(&problem.header(), width);
                }
            }
            rows.truncate(height);
            rows
        }
    }
}

/// How long a view shows no worked ticket before it closes its own pane.
#[cfg(unix)]
const IDLE_CLOSE: Duration = Duration::from_secs(120);

/// What a load told the idle clock.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// A load that failed says nothing of the sessions.
    LoadFailed,
    /// A load that succeeded, and whether any ticket is worked.
    Loaded { worked: bool },
}

/// The time the programme has had no live session, as `IDLE_CLOSE` counts
/// it: it starts at the first successful load that finds none, and any
/// worked ticket or failed load puts it back.
#[cfg(unix)]
#[derive(Debug, Default)]
pub struct IdleClock {
    since: Option<Duration>,
}

#[cfg(unix)]
impl IdleClock {
    /// Records what a load saw at `now`, a time on the viewer's own clock;
    /// true once the programme has been idle for `IDLE_CLOSE`.
    pub fn observe(&mut self, now: Duration, seen: Seen) -> bool {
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
    pub fn due(&self, now: Duration) -> bool {
        self.since
            .is_some_and(|since| now.saturating_sub(since) >= IDLE_CLOSE)
    }
}

/// Whether the pane closes itself at `now`: the programme has been idle for
/// [`IDLE_CLOSE`] and the view is quiet.
#[cfg(unix)]
pub fn should_close<P: Pane>(idle: &IdleClock, pane: &P, now: Duration) -> bool {
    idle.due(now) && pane.quiet(now)
}

#[cfg(unix)]
fn plain_row(text: &str, width: usize, style: Style) -> Vec<Cell> {
    text.chars()
        .take(width)
        .map(|ch| Cell { ch, style })
        .collect()
}

/// The screen when no load has ever worked: the cause, line by line.
#[cfg(unix)]
fn failure_screen(cause: &str, width: usize, height: usize) -> Vec<Vec<Cell>> {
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
#[cfg(unix)]
fn put_notice(rows: &mut Vec<Vec<Cell>>, text: &str, width: usize, height: usize) {
    if height == 0 {
        return;
    }
    rows.resize(height, Vec::new());
    rows[height - 1] = plain_row(text, width, Style::Bold);
}

/// A one-line header over the last good frame: the first line of `message`.
#[cfg(unix)]
fn failure_header(message: &str, width: usize) -> Vec<Cell> {
    let first = message.lines().next().unwrap_or_default();
    plain_row(first, width, Style::Yellow)
}

/// The viewer's state between two turns of its loop.
#[cfg(unix)]
struct Viewer<'a, P> {
    settings: &'a Settings,
    started: Instant,
    pane: &'a mut P,
    loaded: Option<Loaded>,
    /// The current load failure, cleared by the next load that succeeds.
    problem: Option<Problem>,
    /// Why herdr could not be asked to close the pane; it stays shown.
    close_failure: Option<Problem>,
    /// Whether the last graph loaded has a worked ticket.
    worked: bool,
    watched: Option<Stamps>,
    screen: Screen,
    last_stat: Instant,
    last_load: Instant,
    /// When the last load failed, while the failure is current.
    failed_at: Option<Instant>,
    /// The load running on a worker thread, if any, with the watched files'
    /// stamps taken when it started.
    pending: Option<Pending>,
    dirty: bool,
    idle: IdleClock,
    closing: bool,
}

#[cfg(unix)]
impl<'a, P: Pane> Viewer<'a, P> {
    fn new(settings: &'a Settings, pane: &'a mut P, first: Result<Loaded, String>) -> Self {
        let (loaded, problem) = match first {
            Ok(loaded) => (Some(loaded), None),
            Err(cause) => (None, Some(Problem::Load(cause))),
        };
        let now = Instant::now();
        let mut idle = IdleClock::default();
        if let Some(loaded) = &loaded {
            idle.observe(
                Duration::ZERO,
                Seen::Loaded {
                    worked: loaded.input.has_worked(),
                },
            );
        }
        Self {
            settings,
            started: now,
            pane,
            worked: loaded.as_ref().is_some_and(|l| l.input.has_worked()),
            watched: loaded.as_ref().map(|l| stamp(&l.watched)),
            loaded,
            failed_at: problem.is_some().then_some(now),
            problem,
            close_failure: None,
            pending: None,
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
                    match self.pane.press(key, self.started.elapsed(), self.worked) {
                        Step::Quit => return Some(Exit::Done),
                        Step::Interrupt => return Some(Exit::Signal(terminal::SIGINT)),
                        Step::Redraw => self.dirty = true,
                    }
                }
            }
        }
        if self.pane.tick(self.started.elapsed()) {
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
                let worked = fresh.input.has_worked();
                self.idle
                    .observe(self.started.elapsed(), Seen::Loaded { worked });
                self.worked = worked;
                self.watched = Some(stamped.unwrap_or_else(|| stamp(&fresh.watched)));
                self.loaded = Some(fresh);
                self.problem = None;
                self.failed_at = None;
            }
            Err(cause) => {
                self.idle.observe(self.started.elapsed(), Seen::LoadFailed);
                self.problem = Some(Problem::Load(cause));
                self.failed_at = Some(Instant::now());
            }
        }
        self.dirty = true;
    }

    /// Asks herdr to close this pane, once, when the programme has had no
    /// live session for `IDLE_CLOSE`. The detached helper outlives the pane's
    /// hangup. A spawn that fails leaves the pane open and shows its cause in
    /// the header; it is not retried. A ticket opened while the pane is
    /// closing gets no view until its tab is reopened.
    fn close_when_idle(&mut self) {
        let Some(close) = &self.settings.close else {
            return;
        };
        // Someone moving the cursor is reading the view: it stays open.
        let now = self.started.elapsed();
        if self.closing || !should_close(&self.idle, self.pane, now) {
            return;
        }
        self.closing = true;
        if let Err(error) = close() {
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
        let rows = compose(
            self.loaded.as_ref(),
            self.problem.as_ref().or(self.close_failure.as_ref()),
            self.pane,
            self.screen.size(),
            self.settings.glyphs,
        );
        self.screen.paint(&rows, self.settings.palette).err()
    }
}

#[cfg(unix)]
impl<P: Pane> Viewer<'_, P> {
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

#[cfg(unix)]
/// Runs the viewer until it is told to stop. `first` is the first load, a
/// failure shown on screen; `reload` is the later ones. A load failure that
/// is current at the end is written to stderr after the terminal is back,
/// unless the terminal is gone.
pub fn live<P: Pane>(
    settings: &Settings,
    pane: &mut P,
    first: Result<Loaded, String>,
    reload: &Reload,
) -> std::io::Result<Exit> {
    let (exit, problem) = shell::full_screen(|| {
        let mut viewer = Viewer::new(settings, pane, first);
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

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn the_notice_takes_the_screens_last_row_and_no_other() {
        let mut rows: Vec<Vec<Cell>> = (0..8)
            .map(|i| plain_row(&format!("line {i}"), 40, Style::Plain))
            .collect();
        let kept = rows.clone();
        put_notice(&mut rows, "no ticket that way", 40, 12);
        assert_eq!(rows.len(), 12);
        assert_eq!(rows[..8], kept[..], "the key list keeps its lines");
        let last: String = rows[11].iter().map(|cell| cell.ch).collect();
        assert_eq!(last, "no ticket that way");
    }
}
