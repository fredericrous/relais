use super::{array, close_one, pane_number, text, Api, ENDED_MARK, MAP_PANE};
use serde_json::Value;
use std::path::Path;

/// The most closes one [`reap`] pass makes, failed attempts included, so the
/// shared [`Cli`](super::Cli) time budget holds and a backlog drains over ticks.
pub const REAP_CLOSES: usize = 8;

/// A tab younger than this, in seconds, is never reaped: its session may
/// still be opening its pane.
pub const YOUNG_TAB: i64 = 60;

/// What a launch record says of one ticket's newest session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub dead: bool,
    pub launched_at: i64,
}

/// Looks a ticket pane up by repository, programme slug and ticket; `None`
/// when no record is found or it cannot be read, which counts as live.
pub type Sessions<'a> = &'a dyn Fn(&str, &str, &str) -> Option<Session>;

/// What one [`reap`] pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reaped {
    pub closed: usize,
    pub failed: usize,
    /// Why herdr could not be read, or the first close that failed.
    pub cause: Option<String>,
    /// A list call failed: herdr is not answering, so the next ticks skip it.
    /// A single failed close does not set this.
    pub listing_failed: bool,
}

pub(super) fn is_not_found(cause: &str) -> bool {
    let cause = cause.to_ascii_lowercase();
    cause.contains("not found") || cause.contains("not_found")
}

/// The workspace an id like `w6:t4` or `w6:p12` belongs to.
pub(super) fn workspace_of(id: &str) -> &str {
    id.split_once(':').map_or(id, |(workspace, _)| workspace)
}

pub(super) fn tab_ids_in(api: &dyn Api, workspace: &str) -> Result<Vec<String>, String> {
    // herdr closes a workspace with its last tab: one it no longer has lists
    // no tabs.
    let tabs = match api.call(&["tab", "list", "--workspace", workspace]) {
        Ok(tabs) => tabs,
        Err(cause) if is_not_found(&cause) => return Ok(Vec::new()),
        Err(cause) => return Err(cause),
    };
    Ok(array(&tabs, "tabs")
        .filter_map(|tab| text(tab, "tab_id").map(str::to_string))
        .collect())
}

/// Closes `pane`, then its tab when that left no pane, then the workspace
/// when that left no tab. The panes and tabs are listed again before each of
/// the last two closes, so a pane another session opened meanwhile keeps its
/// tab. A close of something already gone counts as success.
pub fn close_up(api: &dyn Api, pane: &str) -> Result<(), String> {
    let listed = api.call(&["pane", "list"])?;
    let tab = array(&listed, "panes")
        .find(|found| text(found, "pane_id") == Some(pane))
        .and_then(|found| text(found, "tab_id"))
        .map(str::to_string);
    close_one(api, "pane", pane)?;
    let Some(tab) = tab else {
        return Ok(());
    };
    let left = api.call(&["pane", "list"])?;
    let remaining: Vec<&Value> = array(&left, "panes")
        .filter(|found| text(found, "tab_id") == Some(tab.as_str()))
        .collect();
    if remaining
        .iter()
        .any(|found| text(found, "label") != Some(MAP_PANE))
    {
        return Ok(());
    }
    // Only the map is left: it closes with the tab.
    for map in remaining.iter().filter_map(|found| text(found, "pane_id")) {
        close_one(api, "pane", map)?;
    }
    close_one(api, "tab", &tab)?;
    let workspace = workspace_of(&tab);
    if tab_ids_in(api, workspace)?.is_empty() {
        close_one(api, "workspace", workspace)?;
    }
    Ok(())
}

/// How far one pass has got through its closes.
pub(super) struct Closing<'a> {
    pub(super) api: &'a dyn Api,
    pub(super) reaped: Reaped,
}

pub(super) enum Closed {
    Yes,
    No,
    OutOfBudget,
}

impl Closing<'_> {
    pub(super) fn close(&mut self, kind: &str, id: &str) -> Closed {
        if self.reaped.closed + self.reaped.failed >= REAP_CLOSES {
            return Closed::OutOfBudget;
        }
        match close_one(self.api, kind, id) {
            Ok(()) => {
                self.reaped.closed += 1;
                Closed::Yes
            }
            Err(cause) => {
                self.reaped.failed += 1;
                self.reaped.cause.get_or_insert(cause);
                Closed::No
            }
        }
    }

    pub(super) fn spent(&self) -> bool {
        self.reaped.closed + self.reaped.failed >= REAP_CLOSES
    }

    pub(super) fn listing_failed(&mut self, cause: String) {
        self.reaped.listing_failed = true;
        self.reaped.cause.get_or_insert(cause);
    }

    /// The pane ids in `tab` now, listed again.
    pub(super) fn panes_now(&mut self, tab: &str) -> Option<Vec<String>> {
        match self.api.call(&["pane", "list"]) {
            Ok(listed) => Some(
                array(&listed, "panes")
                    .filter(|pane| text(pane, "tab_id") == Some(tab))
                    .filter_map(|pane| text(pane, "pane_id").map(str::to_string))
                    .collect(),
            ),
            Err(cause) => {
                self.listing_failed(cause);
                None
            }
        }
    }
}

/// The repository and programme slug a tab's panes belong to: `<repo>/<slug>`
/// in the catch-all workspace, the workspace's label and the tab's label in a
/// repository's own.
pub(super) fn tab_owner<'a>(space: &'a str, tab: &'a str) -> (&'a str, &'a str) {
    match tab.split_once('/') {
        Some((repo, slug)) if !repo.is_empty() && !slug.is_empty() => (repo, slug),
        _ => (space, tab),
    }
}

/// What `reap` reads of one tab's panes.
pub(super) struct TabPanes<'a> {
    /// Ticket panes whose session ended or is dead.
    pub(super) reapable: Vec<&'a str>,
    /// `map` panes: they neither keep nor block the tab.
    pub(super) maps: Vec<&'a str>,
    /// A live session's pane, or a pane `reap` does not know.
    pub(super) keeps: bool,
    /// The newest launch among the tab's sessions.
    pub(super) newest: Option<i64>,
}

pub(super) fn judge_tab<'a>(
    panes: &'a Value,
    tab_id: &str,
    session_of: impl Fn(&str) -> Option<Session>,
) -> TabPanes<'a> {
    let mut judged = TabPanes {
        reapable: Vec::new(),
        maps: Vec::new(),
        keeps: false,
        newest: None,
    };
    for pane in array(panes, "panes").filter(|pane| text(pane, "tab_id") == Some(tab_id)) {
        let (Some(pane_id), Some(label)) = (text(pane, "pane_id"), text(pane, "label")) else {
            judged.keeps = true;
            continue;
        };
        if label == MAP_PANE {
            judged.maps.push(pane_id);
            continue;
        }
        let (ticket, ended) = match label.strip_suffix(ENDED_MARK) {
            Some(ticket) => (ticket, true),
            None => (label, false),
        };
        let session = session_of(ticket);
        if let Some(session) = &session {
            judged.newest = judged.newest.max(Some(session.launched_at));
        }
        if ended || session.is_some_and(|session| session.dead) {
            judged.reapable.push(pane_id);
        } else {
            judged.keeps = true;
        }
    }
    judged
}

/// Closes the panes of ended sessions and of sessions their launch record
/// says are dead, the tabs they leave and the spaces those leave. A tab is
/// reaped only when every pane is a ticket pane of a finished session; a
/// blank or foreign pane, a live session's pane and a tab younger than
/// [`YOUNG_TAB`] are left alone. A tab born with a root pane that has none
/// left is reapable. The panes are listed again right before each tab close
/// and the tabs right before each workspace close, so something another
/// session opened meanwhile keeps its tab or workspace. A pane whose record is
/// missing or unreadable counts as live, unless its name says it ended.
pub fn reap(api: &dyn Api, sessions: Sessions<'_>, now: i64) -> Reaped {
    let listed = (|| {
        Ok::<_, String>((
            api.call(&["workspace", "list"])?,
            api.call(&["tab", "list"])?,
            api.call(&["pane", "list"])?,
        ))
    })();
    let (workspaces, tabs, panes) = match listed {
        Ok(all) => all,
        Err(cause) => {
            return Reaped {
                cause: Some(cause),
                listing_failed: true,
                ..Reaped::default()
            }
        }
    };
    let mut run = Closing {
        api,
        reaped: Reaped::default(),
    };
    'spaces: for space in array(&workspaces, "workspaces") {
        let (Some(space_id), Some(space_label)) =
            (text(space, "workspace_id"), text(space, "label"))
        else {
            continue;
        };
        if space_label == super::orchestrator_space::SPACE {
            continue;
        }
        let in_space: Vec<&Value> = array(&tabs, "tabs")
            .filter(|tab| text(tab, "workspace_id") == Some(space_id))
            .collect();
        let mut closed_tabs = 0;
        for tab in &in_space {
            let (Some(tab_id), Some(tab_label)) = (text(tab, "tab_id"), text(tab, "label")) else {
                continue;
            };
            let (repo, slug) = tab_owner(space_label, tab_label);
            let TabPanes {
                reapable,
                mut maps,
                keeps,
                newest,
            } = judge_tab(&panes, tab_id, |ticket| sessions(repo, slug, ticket));
            let young = newest.is_some_and(|at| now - at < YOUNG_TAB);
            if young {
                continue;
            }
            if keeps {
                // Two opens racing on one tab can make two maps: the newer closes.
                maps.sort_by_key(|id| pane_number(id));
                let newer_maps = maps.iter().skip(1).copied();
                for pane in reapable.iter().copied().chain(newer_maps) {
                    if matches!(run.close("pane", pane), Closed::OutOfBudget) {
                        break 'spaces;
                    }
                }
                continue;
            }
            if run.spent() {
                break 'spaces;
            }
            let Some(now_in_tab) = run.panes_now(tab_id) else {
                break 'spaces;
            };
            if now_in_tab
                .iter()
                .any(|pane| !reapable.contains(&pane.as_str()) && !maps.contains(&pane.as_str()))
            {
                continue;
            }
            match run.close("tab", tab_id) {
                Closed::Yes => closed_tabs += 1,
                Closed::No => {}
                Closed::OutOfBudget => break 'spaces,
            }
        }
        if closed_tabs == 0 || closed_tabs != in_space.len() {
            continue;
        }
        if run.spent() {
            break;
        }
        match tab_ids_in(api, space_id) {
            Ok(left) if left.is_empty() => {}
            Ok(_) => continue,
            Err(cause) => {
                run.listing_failed(cause);
                break;
            }
        }
        if matches!(run.close("workspace", space_id), Closed::OutOfBudget) {
            break;
        }
    }
    run.reaped
}

/// The newest launch record of each ticket, as [`Sessions`] reads them.
pub fn sessions_from_records(
    launches: &Path,
    now: i64,
) -> std::collections::HashMap<(String, String, String), Session> {
    use super::super::launch::record::{self, LaunchRecord};
    // Each ticket's newest session so far, with the record it came from.
    let mut found: std::collections::HashMap<(String, String, String), (Session, LaunchRecord)> =
        std::collections::HashMap::new();
    for entry in std::fs::read_dir(launches).into_iter().flatten().flatten() {
        let path = entry.path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".launch.json"))
        {
            continue;
        }
        let Some(launch) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<LaunchRecord>(&bytes).ok())
        else {
            continue;
        };
        let ended_with_result = matches!(
            record::read_result_file(launches, &launch.session),
            Ok(Some(bytes)) if super::super::launch::has_result(&bytes)
        );
        let dead = !launch.actor
            && (ended_with_result || !record::liveness(&launch, now, false, None).session_alive);
        let session = Session {
            dead,
            launched_at: launch.launched_at,
        };
        let key = (
            launch.repo.clone(),
            launch.slug.clone(),
            launch.ticket.clone(),
        );
        // The greatest launch order wins, so the answer does not depend on
        // the directory's listing order.
        let newer = found
            .get(&key)
            .is_none_or(|(_, older)| launch.launch_order() > older.launch_order());
        if newer {
            found.insert(key, (session, launch));
        }
    }
    found
        .into_iter()
        .map(|(key, (session, _))| (key, session))
        .collect()
}
