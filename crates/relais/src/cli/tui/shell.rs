//! The terminal side of a full-screen viewer: raw mode, the alternate
//! screen, signal flags, waiting on stdin and painting rows. The system
//! calls are greenlift-core's (`procs::terminal`), the one module that names
//! a platform API. A viewer owns what it shows; this owns the terminal.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Once;

use greenlift_core::procs::terminal::{self, Input};
use greenlift_programme::programme::render::Cell;

use super::rows::{diff, parse_keys, render_row, Key, Palette};

/// Waiting for input, which is also how often the size is read.
const INPUT_WAIT_MS: i32 = 250;

const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[2J";
const LEAVE: &[u8] = b"\x1b[0m\x1b[?25h\x1b[?1049l";

/// The signal a handler saw, 0 for none.
static SIGNAL: AtomicI32 = AtomicI32::new(0);
/// Whether the terminal is in the viewer's state and must be put back.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the terminal is gone: nothing is written to it any more.
static GONE: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK: Once = Once::new();

/// How the viewer ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    /// `q`, or the terminal's input ended: exit 0.
    Done,
    /// `q` while no load ever succeeded: exit 1, the load's failure.
    NothingLoaded,
    /// A signal, or Ctrl-C as the byte `0x03` (SIGINT): exit 128 plus its
    /// number, 130 for Ctrl-C.
    Signal(i32),
}

impl Exit {
    pub(crate) fn code(self) -> i32 {
        match self {
            Self::Done => 0,
            Self::NothingLoaded => 1,
            Self::Signal(number) => 128 + number,
        }
    }
}

/// How the viewer ends once its terminal is gone (a write failed, or input
/// ended): as the signal that interrupted it, when one did, else exit 0.
pub(crate) fn mark_terminal_gone() -> Exit {
    GONE.store(true, Ordering::SeqCst);
    match SIGNAL.load(Ordering::SeqCst) {
        0 => Exit::Done,
        signal => Exit::Signal(signal),
    }
}

extern "C" fn record_signal(number: i32) {
    SIGNAL.store(number, Ordering::SeqCst);
}

pub(crate) fn stopping() -> bool {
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

/// Whether the terminal is gone: nothing is written to it any more.
pub(crate) fn terminal_gone() -> bool {
    GONE.load(Ordering::SeqCst)
}

/// What was typed: the keys it parses to, and the bytes themselves, for a
/// viewer that tells the keys it does not know.
pub(crate) struct Typed {
    pub keys: Vec<Key>,
    pub bytes: Vec<u8>,
}

/// What waiting on the keyboard found.
pub(crate) enum KeyRead {
    /// Nothing typed, or a signal interrupted the wait.
    Quiet,
    Keys(Typed),
    /// The input ended: the viewer ends with this.
    Ended(Exit),
}

/// Waits up to a quarter second for keys.
pub(crate) fn read_keys() -> KeyRead {
    match terminal::wait_input(INPUT_WAIT_MS) {
        Input::Idle | Input::Interrupted => KeyRead::Quiet,
        Input::Ended => KeyRead::Ended(mark_terminal_gone()),
        Input::Bytes(bytes) => KeyRead::Keys(Typed {
            keys: parse_keys(&bytes),
            bytes,
        }),
    }
}

/// The exit a stop signal asks for, once one arrived; a hangup also means
/// the terminal is gone.
pub(crate) fn signal_exit() -> Option<Exit> {
    match SIGNAL.load(Ordering::SeqCst) {
        0 => None,
        signal => {
            if signal == terminal::SIGHUP {
                GONE.store(true, Ordering::SeqCst);
            }
            Some(Exit::Signal(signal))
        }
    }
}

/// Runs `body` with the terminal in the viewer's state: stop signals
/// recorded, raw mode, the alternate screen. The terminal is put back when
/// `body` returns, or panics.
pub(crate) fn full_screen<T>(body: impl FnOnce() -> T) -> std::io::Result<T> {
    terminal::on_stop_signals(record_signal)?;
    let guard = Guard::enter()?;
    let body_output = body();
    drop(guard);
    Ok(body_output)
}

/// What is on the screen: its size and the rows last written.
#[derive(Default)]
pub(crate) struct Screen {
    size: (usize, usize),
    drawn: Vec<String>,
}

impl Screen {
    /// The size now, the terminal's own else `fallback`. A change clears the
    /// screen; `Ok(true)` says the caller must paint again.
    pub(crate) fn resize(&mut self, fallback: (usize, usize)) -> Result<bool, Exit> {
        let current = terminal::size().unwrap_or(fallback);
        if current == self.size {
            return Ok(false);
        }
        self.size = current;
        self.drawn.clear();
        write_out(b"\x1b[2J").map_err(|_| mark_terminal_gone())?;
        Ok(true)
    }

    pub(crate) fn size(&self) -> (usize, usize) {
        self.size
    }

    /// Writes only the rows that differ from the last paint.
    pub(crate) fn paint(&mut self, rows: &[Vec<Cell>], palette: Palette) -> Result<(), Exit> {
        let next: Vec<String> = rows.iter().map(|row| render_row(row, palette)).collect();
        let bytes = diff(&self.drawn, &next);
        self.drawn = next;
        if !bytes.is_empty() && write_out(bytes.as_bytes()).is_err() {
            return Err(mark_terminal_gone());
        }
        Ok(())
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
