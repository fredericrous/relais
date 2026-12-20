//! The panes `launch` and `watch` open to show a session.

use super::super::now_unix;
use super::{queue_launch, queue_or_note, Target};
use greenlift_programme::programme::launch::Launch;
use std::path::Path;

/// The session whose viewer pane is opened.
pub(in crate::cli::programme) struct Viewed<'a> {
    pub(super) repo: &'a str,
    pub(super) slug: &'a str,
    pub(super) ticket: &'a str,
    pub(super) session: &'a str,
    pub(super) cwd: &'a Path,
    /// The repository root the map reads the programme from.
    pub(super) root: &'a Path,
}

impl<'a> Viewed<'a> {
    pub(super) fn of(target: &'a Target<'_>, launch: &'a Launch) -> Self {
        Viewed {
            repo: &target.repo,
            slug: target.slug,
            ticket: target.id,
            session: &launch.session,
            cwd: &launch.cwd,
            root: &target.root,
        }
    }
}

/// Puts the session's viewer pane in herdr (fleet-orchestrator t35). herdr
/// is never on the launch's path: a failure is one line in the watch log,
/// once per tick, and the launch goes on.
pub(in crate::cli::programme) fn open_viewer(viewed: &Viewed<'_>, launches: &Path) {
    open_viewer_with(
        greenlift_programme::programme::herdr::Cli::from_environment(),
        viewed,
        launches,
    );
}

pub(in crate::cli::programme) fn open_viewer_with(
    cli: Option<greenlift_programme::programme::herdr::Cli>,
    viewed: &Viewed<'_>,
    launches: &Path,
) {
    let command = |exe: &str| {
        format!(
            "{} programme follow {} --cwd {}",
            super::super::shell_quote(exe),
            super::super::shell_quote(viewed.session),
            super::super::shell_quote(&viewed.cwd.to_string_lossy())
        )
    };
    let map = |exe: &str| {
        let dir = viewed
            .root
            .join("docs")
            .join("programmes")
            .join(viewed.slug);
        format!(
            "{} programme graph {}",
            super::super::shell_quote(exe),
            super::super::shell_quote(&dir.to_string_lossy())
        )
    };
    let Some(state) = launches.parent() else {
        return;
    };
    open_pane_for(
        cli,
        &format!("{}/{}", viewed.repo, viewed.slug),
        viewed.ticket,
        &command,
        Some(&map),
        &greenlift_programme::programme::watch::resume::watch_dir(state),
        SkipStamp::Honour,
    );
}

/// The tab of the sessions the watcher resumes: global, since a driver
/// spans programmes (fleet-orchestrator t40).
pub(in crate::cli::programme) const RESUMED_TAB: &str = "sessions";

/// What kind of session the watcher resumed.
#[derive(Clone, Copy)]
pub(in crate::cli::programme) enum ResumedRole {
    Driver,
    Root,
}

impl ResumedRole {
    pub(in crate::cli::programme) fn as_str(self) -> &'static str {
        match self {
            Self::Driver => "driver",
            Self::Root => "root",
        }
    }
}

/// A session the watcher resumed (fleet-orchestrator t40).
pub(in crate::cli::programme) struct ResumedView<'a> {
    pub(in crate::cli::programme) role: ResumedRole,
    pub(in crate::cli::programme) session: &'a str,
    pub(in crate::cli::programme) cwd: &'a Path,
    pub(in crate::cli::programme) exit_file: &'a Path,
    pub(in crate::cli::programme) pid: u32,
}

/// Puts the viewer pane of a resumed session in herdr's `sessions` tab. As
/// for a launch, herdr is never on the path: a failure is one watch-log line.
pub(in crate::cli::programme) fn open_resumed_viewer(view: &ResumedView<'_>, watch_dir: &Path) {
    open_resumed_viewer_with(
        greenlift_programme::programme::herdr::Cli::from_environment(),
        view,
        watch_dir,
    );
}

/// `driver abcd1234`: the role and the session's first eight characters.
pub(in crate::cli::programme) fn resumed_label(role: ResumedRole, session: &str) -> String {
    let short: String = session.chars().take(8).collect();
    format!("{} {short}", role.as_str())
}

pub(in crate::cli::programme) fn open_resumed_viewer_with(
    cli: Option<greenlift_programme::programme::herdr::Cli>,
    view: &ResumedView<'_>,
    watch_dir: &Path,
) {
    let label = resumed_label(view.role, view.session);
    let command = |exe: &str| {
        format!(
            "{} programme follow {} --cwd {} --exit-file {} --pid {} --label {}",
            super::super::shell_quote(exe),
            super::super::shell_quote(view.session),
            super::super::shell_quote(&view.cwd.to_string_lossy()),
            super::super::shell_quote(&view.exit_file.to_string_lossy()),
            view.pid,
            super::super::shell_quote(&label)
        )
    };
    open_pane_for(
        cli,
        RESUMED_TAB,
        &label,
        &command,
        None,
        watch_dir,
        SkipStamp::Ignore,
    );
}

/// Whether a failure that t38 stamped earlier in the tick keeps herdr from
/// being asked: a launch honours it; a resume opens its pane once, with no
/// later try, so it asks anyway (and still stamps its own failure).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SkipStamp {
    Honour,
    Ignore,
}

/// The one place a viewer pane is opened: `command` is built from the
/// running executable; a failure goes to the watch log, once a tick.
fn open_pane_for(
    cli: Option<greenlift_programme::programme::herdr::Cli>,
    tab: &str,
    pane: &str,
    command: &dyn Fn(&str) -> String,
    map: Option<&dyn Fn(&str) -> String>,
    watch_dir: &Path,
    skip: SkipStamp,
) {
    use greenlift_programme::programme::herdr;
    if herdr::disabled() {
        return;
    }
    let now = now_unix();
    // Queues this launch for its pane; whether an entry was written. A
    // write that fails, or an executable that cannot be named, leaves a
    // watch-log line naming the ticket.
    let exe = std::env::current_exe().map_err(|error| error.to_string());
    let queued = || {
        if skip == SkipStamp::Ignore {
            return false;
        }
        queue_launch(watch_dir, exe.clone(), tab, pane, command, map, now)
    };
    // A herdr that failed earlier in this tick is not asked again by a
    // launch: it waits for its pane until herdr answers, and says so. A
    // resume opens its pane once and has no later try, so it asks anyway
    // (rare), and still stamps a failure.
    if skip == SkipStamp::Honour && herdr::skip_stamped(watch_dir, now, herdr::SKIP_WINDOW) {
        if queued() {
            herdr::note_skipped(watch_dir, pane, now);
        }
        return;
    }
    let Some(cli) = cli else {
        herdr::note_cause(watch_dir, "herdr is not installed", now, herdr::SKIP_WINDOW);
        return;
    };
    let open = |tab: &str, pane: &str, command: &str, map: Option<&str>| {
        herdr::open(&cli, tab, pane, command, map)
    };
    let waiting = herdr::take_pending(watch_dir, now);
    let mut cause = match &exe {
        Ok(exe) => {
            let exe = exe.to_string_lossy();
            open(
                tab,
                pane,
                &command(&exe),
                map.map(|map| map(&exe)).as_deref(),
            )
            .err()
        }
        Err(error) => Some(error.clone()),
    };
    if cause.is_some() {
        // The launch has no pane yet: it waits like a skipped one.
        let _ = queued();
    }
    // The launches the stamp skipped get their panes now; the first one
    // herdr refuses stays queued, with those after it.
    let mut refused = cause.is_some();
    for entry in waiting {
        if entry.tab == tab && entry.pane == pane {
            continue;
        }
        if !refused {
            if let Err(error) = open(
                &entry.tab,
                &entry.pane,
                &entry.command,
                entry.map.as_deref(),
            ) {
                cause = Some(error);
                refused = true;
            } else {
                continue;
            }
        }
        queue_or_note(watch_dir, &entry, now);
    }
    if let Some(cause) = cause {
        herdr::stamp_skip(watch_dir, now);
        herdr::note_cause(watch_dir, &cause, now, herdr::SKIP_WINDOW);
    }
}
