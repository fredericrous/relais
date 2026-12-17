//! The full-screen loop of `relais slots`: read the pools every second,
//! repaint what changed, keep the last good frame marked stale while a read
//! fails. The terminal is the shared shell's ([`crate::cli::tui::shell`]).

use std::io::Write;
use std::time::{Duration, Instant};

use greenlift_core::procs::terminal;
use greenlift_programme::programme::render::GlyphSet;

use super::view::{self, Context, PoolView, Surface};
use super::{now_ms, read_pools, stamp, PoolSource};
use crate::cli::tui::shell::{self, Exit, KeyRead, Screen, Typed};
use crate::cli::tui::{Key, Palette};
use crate::cli::{CliError, CliOutcome};

const REFRESH_EVERY: Duration = Duration::from_secs(1);
const NOTICE_FOR: Duration = Duration::from_secs(3);
const NO_SUCH_KEY: &str = "no such key; ? for help";

/// The last good read and when it was taken.
struct Good {
    pools: Vec<PoolView>,
    updated: String,
}

struct Viewer<'a> {
    sources: &'a [PoolSource],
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
        match read_pools(self.sources) {
            Ok(pools) => {
                self.good = Some(Good {
                    pools,
                    updated: stamp(),
                });
                self.failure = None;
            }
            Err(cause) => self.failure = Some(cause),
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
                Key::Left | Key::Right | Key::Home | Key::End | Key::Follow => {}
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
            return vec![view::notice_row(
                &format!("cannot read the slots: {cause}"),
                size.0,
            )];
        };
        let context = Context {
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

pub(super) fn run(
    sources: &[PoolSource],
    glyphs: GlyphSet,
    flag_size: (usize, usize),
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<CliOutcome, CliError> {
    let palette = if env("NO_COLOR").is_none_or(|value| value.is_empty()) {
        Palette::Colour
    } else {
        Palette::Mono
    };
    let (exit, failure) = shell::full_screen(|| {
        let mut viewer = Viewer {
            sources,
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
        Exit::Signal(_) => std::process::exit(exit.code()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewer(sources: &[PoolSource]) -> Viewer<'_> {
        Viewer {
            sources,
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

    #[test]
    fn ctrl_c_with_the_help_overlay_open_exits_130() {
        let mut viewer = viewer(&[]);
        viewer.help = true;
        let exit = viewer.typed(&typed(vec![Key::Interrupt], &[3]));
        let exit = exit.expect("Ctrl-C ends the viewer");
        assert_eq!(exit.code(), 130);
    }

    #[test]
    fn another_key_only_closes_the_help_overlay() {
        let mut viewer = viewer(&[]);
        viewer.help = true;
        assert!(viewer.typed(&typed(vec![Key::Quit], b"q")).is_none());
        assert!(!viewer.help);
    }
}
