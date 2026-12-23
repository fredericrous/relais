//! The full-screen loop of `relais slots`: read the pools every second,
//! repaint what changed, keep the last good frame marked stale while a read
//! fails. The terminal is the shared shell's ([`crate::cli::tui::shell`]).

use std::io::Write;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use greenlift_core::procs::terminal;
use greenlift_programme::programme::render::GlyphSet;

use super::outside::{self, Process};
use super::view::{self, Context, PoolView, Surface};
use super::{now_ms, outside_count, read_pools, stamp, PoolSource, SlotsReadError};
use crate::cli::tui::shell::{self, Exit, KeyRead, Screen, Typed};
use crate::cli::tui::{Key, Palette};
use crate::cli::{CliError, CliOutcome};

const REFRESH_EVERY: Duration = Duration::from_secs(1);
const NOTICE_FOR: Duration = Duration::from_secs(3);
const SCAN_EVERY: Duration = Duration::from_secs(5);
const NO_SUCH_KEY: &str = "no such key; ? for help";

/// The last good read and when it was taken.
struct Good {
    pools: Vec<PoolView>,
    updated: String,
}

/// Where one read of the pools comes from.
type Source<'a> = &'a dyn Fn() -> Result<Vec<PoolView>, SlotsReadError>;

/// How the process table is read; run off the drawing thread.
type Scan = Arc<dyn Fn() -> Option<Vec<Process>> + Send + Sync>;

/// The last process table, refreshed in the background so a slow scan never
/// delays a key.
struct Outside {
    scan: Scan,
    /// `None` before the first scan ends and after a failed one.
    table: Option<Vec<Process>>,
    pending: Option<Receiver<Option<Vec<Process>>>>,
    started: Option<Instant>,
}

impl Outside {
    fn new(scan: Scan) -> Self {
        Self {
            scan,
            table: None,
            pending: None,
            started: None,
        }
    }

    /// Take a finished scan, and start the next one when it is due. Never
    /// waits.
    fn refresh(&mut self, now: Instant) {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(table) => {
                    self.table = table;
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.table = None;
                    self.pending = None;
                }
            }
        }
        let due = self
            .started
            .is_none_or(|at| now.saturating_duration_since(at) >= SCAN_EVERY);
        if due {
            let (sender, receiver) = mpsc::channel();
            let scan = Arc::clone(&self.scan);
            std::thread::spawn(move || {
                let _ = sender.send(scan()); // the viewer quit: nobody left to tell
            });
            self.pending = Some(receiver);
            self.started = Some(now);
        }
    }
}

struct Viewer<'a> {
    source: Source<'a>,
    outside: Outside,
    home: Option<String>,
    glyphs: GlyphSet,
    palette: Palette,
    flag_size: (usize, usize),
    screen: Screen,
    good: Option<Good>,
    /// Why the latest read failed, until one succeeds.
    failure: Option<String>,
    help: bool,
    notice: Option<Instant>,
    last_read: Option<Instant>,
}

impl Viewer<'_> {
    fn read(&mut self) {
        match (self.source)() {
            Ok(pools) => {
                self.good = Some(Good {
                    pools,
                    updated: stamp(),
                });
                self.failure = None;
            }
            Err(cause) => self.failure = Some(cause.to_string()),
        }
        self.last_read = Some(Instant::now());
    }

    fn keys(&mut self) -> Option<Exit> {
        match shell::read_keys() {
            KeyRead::Quiet => {}
            KeyRead::Ended(exit) => return Some(exit),
            KeyRead::Keys(typed) => {
                if let Some(exit) = self.typed(&typed) {
                    return Some(exit);
                }
            }
        }
        if self.notice.is_some_and(|at| at.elapsed() >= NOTICE_FOR) {
            self.notice = None;
        }
        None
    }

    /// What typed keys ask for. Ctrl-C always ends the viewer, with the help
    /// overlay open too; any other key only closes the overlay.
    fn typed(&mut self, typed: &Typed) -> Option<Exit> {
        if typed.keys.contains(&Key::Interrupt) {
            return Some(Exit::Signal(terminal::SIGINT));
        }
        if self.help {
            self.help = false;
            return None;
        }
        let mut known = false;
        for key in &typed.keys {
            match key {
                Key::Quit => return Some(Exit::Done),
                Key::Interrupt => return Some(Exit::Signal(terminal::SIGINT)),
                Key::Help => {
                    known = true;
                    self.help = true;
                }
                Key::Left | Key::Right | Key::Home | Key::End | Key::Follow | Key::Fold => {}
            }
        }
        if !known && !typed.bytes.is_empty() {
            self.notice = Some(Instant::now());
        }
        None
    }

    fn rows(&self, size: (usize, usize)) -> Vec<Vec<greenlift_programme::programme::render::Cell>> {
        if self.help {
            return view::overlay(size);
        }
        let Some(good) = &self.good else {
            let cause = self.failure.as_deref().unwrap_or("nothing read");
            return view::wrapped(
                &format!("cannot read the slots: {cause}; it retries every second, q quits"),
                size.0,
                size.1,
            );
        };
        // A stale read's holders say nothing about a fresh process table.
        let table = self
            .outside
            .table
            .as_deref()
            .filter(|_| self.failure.is_none());
        let context = Context {
            outside: outside_count(table, &good.pools),
            home: self.home.as_deref(),
            now_ms: now_ms(),
            updated: &good.updated,
            stale: self.failure.as_deref(),
            glyphs: self.glyphs,
            surface: Surface::Live,
            notice: self.notice.map(|_| NO_SUCH_KEY),
        };
        view::frame(&good.pools, &context, size)
    }

    fn run_until_exit(&mut self) -> Exit {
        // One read before the first key wait, so a `q` in the first quarter
        // second is a clean exit when the read worked.
        self.read();
        loop {
            if let Some(exit) = shell::signal_exit() {
                return exit;
            }
            if let Some(exit) = self.keys() {
                return match (exit, &self.good) {
                    (Exit::Done, None) => Exit::NothingLoaded,
                    (exit, _) => exit,
                };
            }
            if self
                .last_read
                .is_none_or(|at| at.elapsed() >= REFRESH_EVERY)
            {
                self.read();
            }
            self.outside.refresh(Instant::now());
            if let Err(exit) = self.screen.resize(self.flag_size) {
                return exit;
            }
            let rows = self.rows(self.screen.size());
            if let Err(exit) = self.screen.paint(&rows, self.palette) {
                return exit;
            }
        }
    }
}

/// Colour unless `NO_COLOR` is set to a non-empty value, the one switch;
/// then no escape at all, bold and dim included.
fn palette_for(env: &dyn Fn(&str) -> Option<String>) -> Palette {
    if env("NO_COLOR").is_none_or(|value| value.is_empty()) {
        Palette::Colour
    } else {
        Palette::Unstyled
    }
}

pub(super) fn run(
    sources: &[PoolSource],
    glyphs: GlyphSet,
    flag_size: (usize, usize),
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<CliOutcome, CliError> {
    let palette = palette_for(env);
    let (exit, failure) = shell::full_screen(|| {
        let source = || read_pools(sources);
        let mut viewer = Viewer {
            source: &source,
            outside: Outside::new(Arc::new(outside::scan)),
            home: env("HOME"),
            glyphs,
            palette,
            flag_size,
            screen: Screen::default(),
            good: None,
            failure: None,
            help: false,
            notice: None,
            last_read: None,
        };
        let exit = viewer.run_until_exit();
        (exit, viewer.failure)
    })
    .map_err(|cause| CliError::Operational {
        operation: "slots: terminal",
        cause: Box::new(cause),
    })?;
    match exit {
        Exit::Done => Ok(CliOutcome::Accepted),
        Exit::NothingLoaded => {
            if let (Some(cause), false) = (failure, shell::terminal_gone()) {
                let _ = writeln!(std::io::stderr(), "relais: slots: {cause}"); // stderr closed: nobody to tell
            }
            Ok(CliOutcome::OperationalFailure)
        }
        Exit::Signal(number) => Ok(signal_outcome(number)),
    }
}

/// The outcome whose exit code is 128 + the signal: 130, 129, 143.
fn signal_outcome(number: i32) -> CliOutcome {
    match number {
        terminal::SIGINT => CliOutcome::Sigint,
        terminal::SIGHUP => CliOutcome::Sighup,
        // The shell records SIGINT, SIGTERM and SIGHUP only, so this is SIGTERM.
        _ => CliOutcome::Sigterm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_recorded_signal_exits_with_128_plus_its_number() {
        use crate::cli::outcome::exit_code;
        assert_eq!(exit_code(&signal_outcome(terminal::SIGINT)), 130);
        assert_eq!(exit_code(&signal_outcome(terminal::SIGHUP)), 129);
        assert_eq!(exit_code(&signal_outcome(terminal::SIGTERM)), 143);
    }

    fn no_pools() -> Result<Vec<PoolView>, SlotsReadError> {
        Ok(Vec::new())
    }

    fn viewer(source: Source<'_>) -> Viewer<'_> {
        Viewer {
            source,
            outside: Outside::new(Arc::new(|| None)),
            home: None,
            glyphs: GlyphSet::Ascii,
            palette: Palette::Mono,
            flag_size: (80, 24),
            screen: Screen::default(),
            good: None,
            failure: None,
            help: false,
            notice: None,
            last_read: None,
        }
    }

    fn typed(keys: Vec<Key>, bytes: &[u8]) -> Typed {
        Typed {
            keys,
            bytes: bytes.to_vec(),
        }
    }

    fn pool(name: &str) -> PoolView {
        PoolView {
            name: name.to_string(),
            cap: 2,
            holders: Vec::new(),
            unrecorded: view::Unrecorded::Counted(0),
            queue: Vec::new(),
            admission: view::Admission::Open,
        }
    }

    fn header_of(viewer: &Viewer<'_>) -> String {
        let rows = viewer.rows((80, 24));
        rows[0].iter().map(|cell| cell.ch).collect::<String>()
    }

    #[test]
    fn a_failing_then_recovering_source_gives_a_stale_frame_then_a_clean_one() {
        let reads = std::cell::Cell::new(0);
        let source = || {
            reads.set(reads.get() + 1);
            match reads.get() {
                2 => Err(SlotsReadError::Status {
                    dir: "/slots".into(),
                    source: std::io::Error::other("gone"),
                }),
                _ => Ok(vec![pool("host slots")]),
            }
        };
        let mut viewer = viewer(&source);
        viewer.read();
        assert!(header_of(&viewer).starts_with("relais slots  updated"));
        viewer.read();
        let stale = header_of(&viewer);
        assert!(stale.starts_with("relais slots  STALE since"), "{stale}");
        assert!(stale.contains("reading /slots: gone"), "{stale}");
        viewer.read();
        let clean = header_of(&viewer);
        assert!(clean.starts_with("relais slots  updated"), "{clean}");
        assert!(!clean.contains("STALE"));
    }

    #[test]
    fn no_bold_or_dim_escape_reaches_the_screen_under_no_color() {
        let painted = |env: &dyn Fn(&str) -> Option<String>| {
            let source = || Ok(vec![pool("host slots")]);
            let mut viewer = viewer(&source);
            viewer.palette = palette_for(env);
            viewer.read();
            viewer
                .rows((80, 24))
                .iter()
                .map(|row| crate::cli::tui::rows::render_row(row, viewer.palette))
                .collect::<String>()
        };
        let coloured = painted(&|_| None);
        assert!(
            coloured.contains("\x1b[1m") || coloured.contains("\x1b[2m"),
            "the frame has bold or dim to drop: {coloured:?}"
        );
        let plain = painted(&|name| (name == "NO_COLOR").then(|| "1".to_string()));
        assert!(plain.contains("relais slots"));
        assert!(!plain.contains('\u{1b}'), "{plain:?}");
    }

    #[test]
    fn the_live_frame_counts_outside_cargo_and_drops_the_row_while_stale() {
        let reads = std::cell::Cell::new(0);
        let source = || {
            reads.set(reads.get() + 1);
            match reads.get() {
                1 => Ok(vec![pool("host slots")]),
                _ => Err(SlotsReadError::Status {
                    dir: "/slots".into(),
                    source: std::io::Error::other("gone"),
                }),
            }
        };
        let mut viewer = viewer(&source);
        viewer.outside.table = Some(outside::parse("9 1 cargo\n"));
        let shown = |viewer: &Viewer<'_>| {
            viewer.rows((80, 24)).iter().any(|row| {
                let text: String = row.iter().map(|cell| cell.ch).collect();
                text.contains("outside slots: 1 cargo command")
            })
        };
        viewer.read();
        assert!(shown(&viewer));
        viewer.read();
        assert!(!shown(&viewer));
    }

    /// Refresh at `now` until the scan in flight has ended.
    fn settle(outside: &mut Outside, now: Instant) {
        while outside.pending.is_some() {
            outside.refresh(now);
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_failed_scan_leaves_no_outside_row_and_the_next_waits_five_seconds() {
        let scans = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&scans);
        let mut viewer = viewer(&no_pools);
        viewer.outside = Outside::new(Arc::new(move || {
            (counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0).then(Vec::new)
        }));
        let start = Instant::now();
        viewer.outside.refresh(start);
        settle(&mut viewer.outside, start);
        assert!(viewer.outside.table.is_some());
        viewer.outside.refresh(start + Duration::from_secs(4));
        assert!(viewer.outside.pending.is_none());
        let later = start + SCAN_EVERY;
        viewer.outside.refresh(later);
        settle(&mut viewer.outside, later);
        assert!(viewer.outside.table.is_none());
        assert_eq!(scans.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn a_hanging_scan_blocks_neither_the_refresh_nor_the_keys() {
        let (release, blocked) = mpsc::channel::<()>();
        let blocked = std::sync::Mutex::new(blocked);
        let mut viewer = viewer(&no_pools);
        viewer.outside = Outside::new(Arc::new(move || {
            let _ = blocked.lock().map(|end| end.recv()); // the error is the release: the test dropped its end
            None
        }));
        let start = Instant::now();
        viewer.outside.refresh(start);
        viewer.outside.refresh(start + SCAN_EVERY * 2);
        assert!(viewer.outside.pending.is_some());
        assert!(matches!(
            viewer.typed(&typed(vec![Key::Quit], b"q")),
            Some(Exit::Done)
        ));
        drop(release);
    }

    #[test]
    fn ctrl_c_with_the_help_overlay_open_exits_130() {
        let mut viewer = viewer(&no_pools);
        viewer.help = true;
        let exit = viewer.typed(&typed(vec![Key::Interrupt], &[3]));
        let exit = exit.expect("Ctrl-C ends the viewer");
        assert_eq!(exit.code(), 130);
    }

    #[test]
    fn another_key_only_closes_the_help_overlay() {
        let mut viewer = viewer(&no_pools);
        viewer.help = true;
        assert!(viewer.typed(&typed(vec![Key::Quit], b"q")).is_none());
        assert!(!viewer.help);
    }
}
