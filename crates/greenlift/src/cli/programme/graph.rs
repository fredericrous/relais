//! `greenlift programme graph <dir>`: the programme's tickets as a dependency
//! graph (f190). It reads only, as `frontier` does. This wires what only the
//! binary has (fetching origin, the claim store, the cached `waits_on`
//! answers, the pane closer) into the shared loop and the map view.

use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::Arc;

use greenlift_map::MapPane;
use greenlift_view::load::{self, LoadError, Loaded, Sources};
use greenlift_view::run::{self, Pane, Request};

use super::{
    now_unix, print_stdout, programme_error, resolve_dir, view_store, view_waits, CliError,
    CliOutcome, Fetch,
};

pub(crate) struct GraphArgs {
    pub dir: PathBuf,
    pub once: bool,
    pub ascii: bool,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub fetch: Fetch,
}

/// The load failure as the command reports it: what failed, why, and the
/// command that reads the programme without drawing it.
#[derive(Debug)]
struct LoadFailure(String);

impl std::fmt::Display for LoadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadFailure {}

fn load_failure(dir: &Path, cause: &dyn std::fmt::Display) -> CliError {
    CliError::Operational {
        operation: "programme graph",
        cause: Box::new(LoadFailure(format!(
            "cannot load {}: {cause}\nsee: greenlift programme show {}",
            dir.display(),
            dir.display()
        ))),
    }
}

fn load_graph(dir: &Path, fetch: Fetch) -> Result<Loaded, CliError> {
    let sources = Sources {
        resolve: &|gate, dir| resolve_dir(gate, dir, fetch),
        claims: &view_store,
        waits: &view_waits,
        now: &now_unix,
        paused: &|gate, programme| {
            programme
                .paused(gate, chrono::Local::now().date_naive())
                .is_some()
        },
    };
    load::load_graph(dir, &sources).map_err(|error| match error {
        LoadError::Resolve(cause) => load_failure(dir, &cause),
        LoadError::Programme(cause) => load_failure(dir, &programme_error(cause)),
        LoadError::NoStanding(ticket) => {
            load_failure(dir, &format!("no standing for ticket {ticket}"))
        }
    })
}

pub(crate) fn graph_command(args: GraphArgs) -> Result<CliOutcome, CliError> {
    let GraphArgs {
        dir,
        once,
        ascii,
        width,
        height,
        fetch,
    } = args;
    let env = |name: &str| std::env::var(name).ok();
    let request = Request {
        once,
        ascii,
        width,
        height,
    };
    let setup = run::setup(request, &env).map_err(|refused| CliError::Usage {
        detail: refused.to_string(),
    })?;

    #[cfg(unix)]
    if setup.interactive {
        return run_interactive(&dir, fetch, setup, &env);
    }

    let loaded = load_graph(&dir, fetch)?;
    let frame = MapPane::default()
        .once(&loaded.input, setup.size, setup.glyphs)
        .map_err(|e| load_failure(&dir, &e))?;
    print_stdout(&format!("{}\n", frame.to_text()))?;
    Ok(CliOutcome::Accepted)
}

/// The full-screen viewer. Refreshes read origin as the tick last fetched
/// it; only the first load honours `--no-fetch`'s absence.
#[cfg(unix)]
fn run_interactive(
    dir: &Path,
    fetch: Fetch,
    setup: run::Setup,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<CliOutcome, CliError> {
    use greenlift_view::tui::shell::Exit;
    use greenlift_view::tui::Palette;

    let settings = run::Settings {
        glyphs: setup.glyphs,
        palette: if env("NO_COLOR").is_none_or(|value| value.is_empty()) {
            Palette::Colour
        } else {
            Palette::Mono
        },
        flag_size: setup.size,
        close: env("HERDR_PANE_ID")
            .filter(|pane| !pane.is_empty())
            .map(|pane| -> run::CloseSelf { Box::new(move || super::follow::spawn_closer(&pane)) }),
    };
    let first = load_graph(dir, fetch).map_err(|error| error.to_string());
    let later = dir.to_path_buf();
    let reload: run::Reload =
        Arc::new(move || load_graph(&later, Fetch::LastFetch).map_err(|error| error.to_string()));
    let exit = run::live(&settings, &mut MapPane::default(), first, &reload).map_err(|cause| {
        CliError::Operational {
            operation: "programme graph: terminal",
            cause: Box::new(cause),
        }
    })?;
    match exit {
        Exit::Done => Ok(CliOutcome::Accepted),
        // The cause is already on stderr.
        Exit::NothingLoaded => Ok(CliOutcome::OperationalFailure),
        // The terminal is restored; a signal ends the process as the shell
        // reads it, 128 plus the signal number.
        Exit::Signal(_) => std::process::exit(exit.code()),
    }
}
