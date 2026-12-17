//! `relais slots`: a read-only viewer of the host slot holders and the
//! queue behind them, one block per pool (`docs/plans/2026-12-16-slots-viewer.md`).
//! Reading the holders takes the admission lock briefly when it is free and
//! never waits for it; reading the queue never takes it. Nothing is written
//! to the slot directory. On a
//! terminal at both ends it runs full-screen; otherwise it prints one plain
//! frame and exits.

use std::io::IsTerminal;

use greenharness_slots::{JobState, Machine, Sizing};
use greenlift_programme::programme::render::{Cell, GlyphSet};

use super::host_slots::{resolve_host_pool, slot_settings, NoSlots};
use super::stdout::print_stdout;
use super::tui::{dimension, glyph_set, interactive_terminal, measured_terminal_size};
use super::{CliError, CliOutcome};

#[cfg(unix)]
mod live;
mod view;

use view::{HolderView, Place, PoolView, QueuedView, Unrecorded};

const DEFAULT_WIDTH: usize = 80;
const DEFAULT_HEIGHT: usize = 24;

pub(crate) struct SlotsArgs {
    pub once: bool,
    pub ascii: bool,
    pub width: Option<u16>,
    pub height: Option<u16>,
}

/// Where one pool's slots live.
struct PoolSource {
    name: String,
    dir: std::path::PathBuf,
    sizing: Sizing,
    machine: Machine,
}

/// Why a pool could not be read: which of the two reads failed, in which
/// directory, and the io error under it.
#[derive(Debug)]
pub(crate) enum SlotsReadError {
    Status {
        dir: std::path::PathBuf,
        source: std::io::Error,
    },
    Queue {
        dir: std::path::PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for SlotsReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status { dir, source } => write!(f, "reading {}: {source}", dir.display()),
            Self::Queue { dir, source } => {
                write!(f, "reading the queue in {}: {source}", dir.display())
            }
        }
    }
}

impl std::error::Error for SlotsReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Status { source, .. } | Self::Queue { source, .. } => Some(source),
        }
    }
}

fn operational(
    operation: &'static str,
    cause: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> CliError {
    CliError::Operational {
        operation,
        cause: cause.into(),
    }
}

/// The pools there are: the host's one, or why it cannot be read.
fn pool_sources() -> Result<Vec<PoolSource>, NoSlots> {
    let (settings, warning) = slot_settings();
    if let Some(line) = warning {
        eprintln!("{line}");
    }
    let (dir, sizing, machine) = resolve_host_pool(&settings)?;
    Ok(vec![PoolSource {
        name: "host slots".to_string(),
        dir,
        sizing,
        machine,
    }])
}

/// One pool read, as the crate's two entry points give it: the holders (the
/// admission lock taken briefly when free, never waited for), then the
/// waiting jobs (no lock).
fn read_pool(source: &PoolSource) -> Result<PoolView, SlotsReadError> {
    let status = greenharness_slots::status_in_on(&source.dir, source.sizing, source.machine)
        .map_err(|error| SlotsReadError::Status {
            dir: source.dir.clone(),
            source: error,
        })?;
    let queue =
        greenharness_slots::queue_in(&source.dir).map_err(|error| SlotsReadError::Queue {
            dir: source.dir.clone(),
            source: error,
        })?;
    let unrecorded = if status.complete {
        Unrecorded::Counted(status.unknown)
    } else {
        Unrecorded::Unknown
    };
    Ok(PoolView {
        name: source.name.clone(),
        cap: status.cap,
        holders: status
            .holders
            .into_iter()
            .map(|holder| HolderView {
                repo: holder.repo,
                command: holder.command,
                started_ms: holder.started_ms,
            })
            .collect(),
        unrecorded,
        queue: queue
            .into_iter()
            .map(|job| {
                let (repo, command) = job
                    .holder
                    .map(|holder| (holder.repo, holder.command))
                    .unwrap_or_default();
                QueuedView {
                    place: match job.state {
                        JobState::Waiting { position } => Place::Waiting(position),
                        JobState::Gone => Place::Gone,
                    },
                    repo,
                    command,
                    joined_ms: job.joined_ms,
                }
            })
            .collect(),
    })
}

fn read_pools(sources: &[PoolSource]) -> Result<Vec<PoolView>, SlotsReadError> {
    sources.iter().map(read_pool).collect()
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

fn stamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn plain_text(rows: &[Vec<Cell>]) -> String {
    let lines: Vec<String> = rows
        .iter()
        .map(|row| {
            let text: String = row.iter().map(|cell| cell.ch).collect();
            text.trim_end().to_string()
        })
        .collect();
    format!("{}\n", lines.join("\n"))
}

pub(crate) fn slots_command(args: SlotsArgs) -> Result<CliOutcome, CliError> {
    let SlotsArgs {
        once,
        ascii,
        width,
        height,
    } = args;
    let env = |name: &str| std::env::var(name).ok();
    let interactive = !once
        && interactive_terminal(
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
            env("TERM").as_deref(),
        );
    if interactive && (width.is_some() || height.is_some()) {
        return Err(CliError::Usage {
            detail: "--width and --height need --once on a terminal".to_string(),
        });
    }
    let measured = measured_terminal_size();
    let size = (
        dimension(
            width,
            env("COLUMNS").as_deref(),
            measured.map_or(DEFAULT_WIDTH, |(columns, _)| columns),
        ),
        dimension(
            height,
            env("LINES").as_deref(),
            measured.map_or(DEFAULT_HEIGHT, |(_, rows)| rows),
        ),
    );
    let glyphs: GlyphSet = glyph_set(ascii.then_some(GlyphSet::Ascii), &env);
    let sources =
        pool_sources().map_err(|no_slots| operational("slots", no_slots.why().to_string()))?;

    #[cfg(unix)]
    if interactive {
        return live::run(&sources, glyphs, size, &env);
    }

    let pools = read_pools(&sources).map_err(|cause| operational("slots", cause))?;
    let context = view::Context {
        now_ms: now_ms(),
        updated: &stamp(),
        stale: None,
        glyphs,
        surface: view::Surface::Once,
        notice: None,
    };
    print_stdout(&plain_text(&view::frame(&pools, &context, size)))?;
    Ok(CliOutcome::Accepted)
}
