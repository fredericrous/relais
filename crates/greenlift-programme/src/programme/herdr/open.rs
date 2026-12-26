use super::{id_of, is_ticket_pane, panes_in_tab, text, Api, ENDED_MARK, MAP_PANE, WORKSPACE};
use serde_json::Value;
use std::io::Write;

/// Where a tab label lives: `<repo>/<slug>` is the tab `slug` of the space
/// named `repo`; a label with no `/` (the `sessions` tab) stays in the
/// catch-all [`WORKSPACE`]. A pending entry queued before the per-repository
/// spaces carries the same `<repo>/<slug>` label, so it resolves unchanged.
pub(super) fn place(tab_label: &str) -> (&str, &str) {
    match tab_label.split_once('/') {
        Some((repo, slug)) if !repo.is_empty() && !slug.is_empty() => (repo, slug),
        _ => (WORKSPACE, tab_label),
    }
}

/// The id of the workspace labelled `label`, in a `workspace list` answer.
pub(super) fn workspace_named(workspaces: &Value, label: &str) -> Option<String> {
    workspaces
        .get("workspaces")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|ws| text(ws, "label") == Some(label)))
        .and_then(|ws| text(ws, "workspace_id").map(str::to_string))
}

/// The pane of `ticket`, ended or not, in the tab labelled `tab` of
/// `workspace`, when there is one.
pub(super) fn ticket_pane_in(
    api: &dyn Api,
    workspace: &str,
    tab: &str,
    ticket: &str,
) -> Result<Option<String>, String> {
    let tabs = api.call(&["tab", "list", "--workspace", workspace])?;
    let Some(tab_id) = tabs
        .get("tabs")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|t| text(t, "label") == Some(tab)))
        .and_then(|t| text(t, "tab_id").map(str::to_string))
    else {
        return Ok(None);
    };
    let panes = api.call(&["pane", "list", "--workspace", workspace])?;
    Ok(panes
        .get("panes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|pane| text(pane, "tab_id") == Some(tab_id.as_str()))
        .filter_map(|pane| Some((text(pane, "pane_id")?, text(pane, "label")?)))
        .find(|(_, label)| is_ticket_pane(label, ticket))
        .map(|(id, _)| id.to_string()))
}

/// Opens, or reuses, the pane of `ticket` and runs `command` in it. A
/// `<repo>/<slug>` `tab_label` puts the pane in the tab `slug` of the
/// workspace `repo`; any other label is a tab of the `greenlift` workspace. A
/// session whose pane the old catch-all `greenlift` workspace still holds, in
/// its `<repo>/<slug>` tab, keeps that pane. Returns the pane id, or the
/// cause herdr could not be used.
pub fn open(
    api: &dyn Api,
    tab_label: &str,
    ticket: &str,
    command: &str,
    map: Option<&str>,
) -> Result<String, String> {
    let (space, tab_label_in_space) = place(tab_label);
    let workspaces = api.call(&["workspace", "list"])?;
    if tab_label_in_space != tab_label {
        // The catch-all workspace is the greenlift repository's space too, and
        // the home of every pane opened before the split: a live session
        // shown there is not given a second pane.
        if let Some(old) = workspace_named(&workspaces, WORKSPACE) {
            if let Some(pane) = ticket_pane_in(api, &old, tab_label, ticket)? {
                api.call(&["pane", "rename", &pane, ticket])?;
                api.call(&["pane", "run", &pane, command])?;
                return Ok(pane);
            }
        }
    }
    // Only a `<repo>/<slug>` tab gets a map.
    let map = map.filter(|_| tab_label_in_space != tab_label);
    let tab_label = tab_label_in_space;
    let existing = workspace_named(&workspaces, space);
    // A pane and tab that exist only because the workspace or the tab was
    // just made: the first session takes them instead of leaving them blank.
    let mut fresh: Option<(Option<String>, String)> = None;
    let workspace = match existing {
        Some(id) => id,
        None => {
            let made = api.call(&["workspace", "create", "--label", space, "--no-focus"])?;
            let tab = id_of(&made, &["tab"], "tab_id")?;
            let pane = id_of(&made, &["root_pane"], "pane_id")?;
            fresh = Some((Some(tab), pane));
            id_of(&made, &["workspace"], "workspace_id")?
        }
    };
    let tabs = api.call(&["tab", "list", "--workspace", &workspace])?;
    let tab = tabs
        .get("tabs")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find(|tab| text(tab, "label") == Some(tab_label)))
        .and_then(|tab| text(tab, "tab_id").map(str::to_string));
    let tab = match tab {
        Some(id) => id,
        None => match fresh.take() {
            Some((Some(tab), pane)) => {
                api.call(&["tab", "rename", &tab, tab_label])?;
                fresh = Some((None, pane));
                tab
            }
            _ => {
                let made = api.call(&[
                    "tab",
                    "create",
                    "--workspace",
                    &workspace,
                    "--label",
                    tab_label,
                    "--no-focus",
                ])?;
                let pane = id_of(&made, &["root_pane"], "pane_id")?;
                fresh = Some((None, pane));
                id_of(&made, &["tab"], "tab_id")?
            }
        },
    };
    let in_tab = panes_in_tab(api, &workspace, &tab)?;
    let fresh_root = fresh.as_ref().map(|(_, root)| root.as_str());
    let (plan, followers) = plan_map(map, fresh_root, in_tab);
    let slot = match &plan {
        MapPlan::Have(pane) | MapPlan::RootBecomes(pane, _) => MapSlot::Pane(pane),
        MapPlan::SplitOff(..) => MapSlot::Coming,
        MapPlan::Skip => MapSlot::None,
    };
    let reused = followers
        .iter()
        .find(|(_, label)| is_ticket_pane(label, ticket))
        .map(|(id, _)| id.clone());
    let pane = match (reused, fresh) {
        (Some(id), _) => id,
        (None, Some((_, root))) if !matches!(plan, MapPlan::RootBecomes(..)) => root,
        (None, _) => split_pane(api, &followers, slot, tab_label)?,
    };
    // The ticket's pane is whole before the map step, so a `reap` between
    // the two never sees a tab holding only the map.
    api.call(&["pane", "rename", &pane, ticket])?;
    api.call(&["pane", "run", &pane, command])?;
    start_planned_map(api, &plan);
    Ok(pane)
}

/// What the map step does once the ticket's pane is in place.
pub(super) enum MapPlan {
    /// The tab has this map already: nothing to do.
    Have(String),
    /// A fresh tab's root pane becomes the map, with this command.
    RootBecomes(String, String),
    /// An older tab gets a map split `down` off this pane, with this command.
    SplitOff(String, String),
    /// No map is wanted for this tab, or none can be placed.
    Skip,
}

/// Where the tab's map is while the ticket's pane is split.
#[derive(Clone, Copy)]
pub(super) enum MapSlot<'a> {
    /// A pane that is, or is about to be named, the map.
    Pane(&'a str),
    /// A map split off a follower once the ticket's pane exists.
    Coming,
    None,
}

impl MapSlot<'_> {
    pub(super) fn has_map(self) -> bool {
        match self {
            Self::Pane(_) | Self::Coming => true,
            Self::None => false,
        }
    }
}

/// Decides how a `<repo>/<slug>` tab gets its map when it has none, and
/// returns the tab's follower panes. A fresh tab's root pane becomes the map
/// (it leaves the followers); an older tab gets one split `down` off its
/// oldest pane.
pub(super) fn plan_map(
    command: Option<&str>,
    fresh_root: Option<&str>,
    in_tab: Vec<(String, String)>,
) -> (MapPlan, Vec<(String, String)>) {
    let map = in_tab
        .iter()
        .find(|(_, label)| label == MAP_PANE)
        .map(|(id, _)| id.clone());
    let mut followers: Vec<(String, String)> = in_tab
        .into_iter()
        .filter(|(_, label)| label != MAP_PANE)
        .collect();
    if let Some(map) = map {
        return (MapPlan::Have(map), followers);
    }
    let Some(command) = command else {
        return (MapPlan::Skip, followers);
    };
    match (fresh_root, followers.first()) {
        (Some(root), _) => {
            // herdr lists the root before it is named: it is the map now.
            followers.retain(|(id, _)| id != root);
            (
                MapPlan::RootBecomes(root.to_string(), command.to_string()),
                followers,
            )
        }
        (None, Some((oldest, _))) => (
            MapPlan::SplitOff(oldest.clone(), command.to_string()),
            followers,
        ),
        (None, None) => (MapPlan::Skip, followers),
    }
}

/// Runs the map step of `plan`. Best-effort: a failed step is logged, never
/// returned.
pub(super) fn start_planned_map(api: &dyn Api, plan: &MapPlan) {
    match plan {
        MapPlan::RootBecomes(root, command) => start_map(api, root, command),
        MapPlan::SplitOff(oldest, command) => match split_down(api, oldest) {
            Ok(made) => start_map(api, &made, command),
            Err(cause) => note_map_failure("split", &cause),
        },
        MapPlan::Have(_) | MapPlan::Skip => {}
    }
}

/// Names `pane` the map and runs `command` in it; a failure is logged and
/// never fails the ticket's open.
pub(super) fn start_map(api: &dyn Api, pane: &str, command: &str) {
    if let Err(cause) = api.call(&["pane", "rename", pane, MAP_PANE]) {
        note_map_failure("rename", &cause);
    }
    if let Err(cause) = api.call(&["pane", "run", pane, command]) {
        note_map_failure("run", &cause);
    }
}

pub(super) fn note_map_failure(step: &str, cause: &str) {
    // Not `eprintln!`: it panics when stderr is closed.
    let _ = writeln!(
        std::io::stderr(),
        "greenlift: herdr: map pane {step} failed: {cause}"
    ); // stderr closed too: nobody is left to tell
}

pub(super) fn split_down(api: &dyn Api, from: &str) -> Result<String, String> {
    let made = api.call(&["pane", "split", from, "--direction", "down", "--no-focus"])?;
    id_of(&made, &["pane"], "pane_id")
}

/// Splits a pane off the tab's newest live follower, or its newest follower
/// when every one has ended; with no follower, off the map, `down`. The
/// direction alternates with the follower count: in a tab with a map the
/// first follower sits below it, so an odd count splits `right`; without a
/// map an even one does. Closing finished panes is `reap`'s and
/// `close_up`'s work, never a launch's.
pub(super) fn split_pane(
    api: &dyn Api,
    followers: &[(String, String)],
    map: MapSlot<'_>,
    tab_label: &str,
) -> Result<String, String> {
    let newest = followers
        .iter()
        .rev()
        .find(|(_, label)| !label.ends_with(ENDED_MARK))
        .or_else(|| followers.last());
    let (from, direction) = match (newest, map) {
        (Some((last, _)), map) => {
            let odd = followers.len() % 2 == 1;
            (
                last.as_str(),
                if odd == map.has_map() {
                    "right"
                } else {
                    "down"
                },
            )
        }
        (None, MapSlot::Pane(map)) => (map, "down"),
        (None, MapSlot::Coming | MapSlot::None) => {
            return Err(format!("tab {tab_label} has no pane to split"))
        }
    };
    let made = api.call(&[
        "pane",
        "split",
        from,
        "--direction",
        direction,
        "--no-focus",
    ])?;
    id_of(&made, &["pane"], "pane_id")
}
