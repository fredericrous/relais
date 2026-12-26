//! The `orchestrator` space in herdr: one tab `slots` whose pane `slots`
//! runs the slot viewer (`greenlift slots`).
//!
//! The tick's sweep calls [`ensure`] before it reaps. It is idempotent: a
//! viewer that is already there is never touched, a tab or pane of the space
//! that this module did not make (a `greenlift-tick-loop` tab, say) is never
//! renamed, closed or run in, and two ticks that race end with one space and
//! one viewer pane.
//!
//! The pane runs `exec <greenlift> slots`, so herdr closes it when the viewer
//! exits: a missing pane means the viewer is not running.
//!
//! herdr is a viewer here as everywhere: a failure is a value the sweep
//! logs, never an error it returns, and never a reason to skip the reap.
//!
//! The labels `orchestrator`, `slots` and the stamp's file name are one-way:
//! renaming one later leaves the old space or pane behind in a running herdr.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{array, close_one, id_of, pane_number, panes_in_tab, text, Api};

/// The label of the space.
pub(super) const SPACE: &str = "orchestrator";
/// The label of the tab that holds the viewer.
const TAB: &str = "slots";
/// The label of the viewer's pane.
const PANE: &str = "slots";

/// How many ticks a pane that died before any tick saw it stays missing:
/// with the create, one create per `WAIT_TICKS + 1` ticks.
pub(super) const WAIT_TICKS: u32 = 4;

const LOCK_FILE: &str = "orchestrator-space.lock";
const STAMP_FILE: &str = "orchestrator-space.json";

/// What one [`ensure`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ensured {
    /// The viewer's pane was there; nothing was changed.
    Present,
    /// The viewer's pane was made and started: its id.
    Created(String),
    /// The pane is gone and died before a tick saw it, so it is not made
    /// again yet: how many ticks it has waited.
    Skipped {
        waited: u32,
    },
    /// Another tick is ensuring the space; herdr was not called.
    Busy,
    Failed(Failure),
}

/// Why [`ensure`] could not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failure {
    /// herdr did not answer its first call: it is down for the whole tick.
    Unreachable(String),
    /// herdr answered, then refused one step: the step and its cause.
    Herdr(String),
    /// The watch directory's lock or stamp could not be used.
    State(String),
}

/// The throttle stamp, written when the pane is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Stamp {
    /// No later tick has seen the pane yet; a missing pane has waited this
    /// many ticks.
    Unseen { created_at: i64, waited: u32 },
    /// A later tick saw the pane running: a missing pane was closed since.
    Seen { created_at: i64 },
}

/// Makes sure the space, its tab and the viewer's pane exist, and starts
/// `command` in a pane it had to make.
pub(super) fn ensure(api: &dyn Api, watch_dir: &Path, command: &str, now: i64) -> Ensured {
    if let Err(error) = std::fs::create_dir_all(watch_dir) {
        return Ensured::Failed(Failure::State(format!("{}: {error}", watch_dir.display())));
    }
    let lock_path = watch_dir.join(LOCK_FILE);
    let _lock = match greenlift_core::procs::LockFile::try_acquire_private(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Ensured::Busy,
        Err(error) => {
            return Ensured::Failed(Failure::State(format!("{}: {error}", lock_path.display())))
        }
    };
    match ensure_locked(api, watch_dir, command, now) {
        Ok(ensured) => ensured,
        Err(failure) => Ensured::Failed(failure),
    }
}

/// What a look-up found in one `orchestrator` space.
enum Inside {
    NoTab,
    /// The tab is there without a viewer: its id and its oldest pane, the
    /// one a new pane is split off.
    TabWithoutViewer {
        tab: String,
        oldest: Option<String>,
    },
    Viewer,
}

fn ensure_locked(
    api: &dyn Api,
    watch_dir: &Path,
    command: &str,
    now: i64,
) -> Result<Ensured, Failure> {
    let space = space_ids(api)
        .map_err(Failure::Unreachable)?
        .into_iter()
        .next();
    let inside = match &space {
        Some(workspace) => Some(look_up_in(api, workspace).map_err(Failure::Herdr)?),
        None => None,
    };
    if matches!(inside, Some(Inside::Viewer)) {
        // Best effort: a stamp left unseen only makes a later close wait
        // the throttle, and the next tick writes it again.
        let _ = mark_seen(watch_dir);
        return Ok(Ensured::Present);
    }
    if let Some(waited) = wait_another_tick(watch_dir)? {
        return Ok(Ensured::Skipped { waited });
    }
    let made = match (space, inside) {
        (Some(workspace), Some(inside)) => make_in(api, &workspace, inside, command)?,
        _ => make_space(api, command)?,
    };
    match made {
        Some(pane) => {
            write_stamp(
                watch_dir,
                Stamp::Unseen {
                    created_at: now,
                    waited: 0,
                },
            )?;
            Ok(Ensured::Created(pane))
        }
        None => Ok(Ensured::Present),
    }
}

/// The ids of the workspaces labelled [`SPACE`], oldest first.
fn space_ids(api: &dyn Api) -> Result<Vec<String>, String> {
    let listed = api.call(&["workspace", "list"])?;
    let mut ids: Vec<String> = array(&listed, "workspaces")
        .filter(|space| text(space, "label") == Some(SPACE))
        .filter_map(|space| text(space, "workspace_id").map(str::to_string))
        .collect();
    ids.sort_by_key(|id| workspace_number(id));
    Ok(ids)
}

/// A workspace's number in its id (`w3` is 3).
fn workspace_number(id: &str) -> u64 {
    id.trim_start_matches('w').parse().unwrap_or(u64::MAX)
}

fn look_up_in(api: &dyn Api, workspace: &str) -> Result<Inside, String> {
    let tabs = api.call(&["tab", "list", "--workspace", workspace])?;
    let tab = array(&tabs, "tabs")
        .find(|tab| text(tab, "label") == Some(TAB))
        .and_then(|tab| text(tab, "tab_id").map(str::to_string));
    let Some(tab) = tab else {
        return Ok(Inside::NoTab);
    };
    let panes = panes_in_tab(api, workspace, &tab)?;
    if panes.iter().any(|(_, label)| label == PANE) {
        return Ok(Inside::Viewer);
    }
    Ok(Inside::TabWithoutViewer {
        oldest: panes.first().map(|(id, _)| id.clone()),
        tab,
    })
}

/// What a create made, so a failed start closes exactly that.
enum Made<'a> {
    Workspace(&'a str),
    Tab(&'a str),
    Pane,
}

/// Makes the space, then the viewer in its fresh tab. `None` when a racing
/// tick turned out to have made the viewer first.
fn make_space(api: &dyn Api, command: &str) -> Result<Option<String>, Failure> {
    let step = |what: &str, cause: String| Failure::Herdr(format!("{what}: {cause}"));
    let made = api
        .call(&["workspace", "create", "--label", SPACE, "--no-focus"])
        .map_err(|cause| step("workspace create", cause))?;
    let ids = (|| {
        Ok::<_, String>((
            id_of(&made, &["workspace"], "workspace_id")?,
            id_of(&made, &["tab"], "tab_id")?,
            id_of(&made, &["root_pane"], "pane_id")?,
        ))
    })();
    let (mine, tab, root) = ids.map_err(|cause| step("workspace create", cause))?;
    if let Err(cause) = api.call(&["tab", "rename", &tab, TAB]) {
        // Best effort: the rename's cause is the one reported; a space left
        // behind has no `slots` tab, so the next tick adds one to it.
        let _ = close_one(api, "workspace", &mine);
        return Err(step("tab rename", cause));
    }
    match settle_workspace(api, &mine).map_err(|cause| step("workspace list", cause))? {
        Some(kept) => {
            let inside = look_up_in(api, &kept).map_err(|cause| step("tab list", cause))?;
            make_in(api, &kept, inside, command)
        }
        None => start(api, &mine, &tab, &root, Made::Workspace(&mine), command).map(Some),
    }
}

/// Makes the viewer in an existing space: a tab, or a pane in its tab.
fn make_in(
    api: &dyn Api,
    workspace: &str,
    inside: Inside,
    command: &str,
) -> Result<Option<String>, Failure> {
    let step = |what: &str, cause: String| Failure::Herdr(format!("{what}: {cause}"));
    match inside {
        Inside::Viewer => Ok(None),
        Inside::NoTab => {
            let made = api
                .call(&[
                    "tab",
                    "create",
                    "--workspace",
                    workspace,
                    "--label",
                    TAB,
                    "--no-focus",
                ])
                .map_err(|cause| step("tab create", cause))?;
            let tab =
                id_of(&made, &["tab"], "tab_id").map_err(|cause| step("tab create", cause))?;
            let root = id_of(&made, &["root_pane"], "pane_id")
                .map_err(|cause| step("tab create", cause))?;
            start(api, workspace, &tab, &root, Made::Tab(&tab), command).map(Some)
        }
        Inside::TabWithoutViewer { tab, oldest } => {
            let from =
                oldest.ok_or_else(|| step("pane split", format!("tab {TAB} has no pane")))?;
            let made = api
                .call(&["pane", "split", &from, "--direction", "down", "--no-focus"])
                .map_err(|cause| step("pane split", cause))?;
            let pane =
                id_of(&made, &["pane"], "pane_id").map_err(|cause| step("pane split", cause))?;
            start(api, workspace, &tab, &pane, Made::Pane, command).map(Some)
        }
    }
}

/// Runs `command` in `pane`, then names it: the label marks a started
/// viewer. A step that fails closes what this call made, so the next tick
/// starts clean instead of finding a labelled pane with no viewer.
fn start(
    api: &dyn Api,
    workspace: &str,
    tab: &str,
    pane: &str,
    made: Made<'_>,
    command: &str,
) -> Result<String, Failure> {
    let started = api
        .call(&["pane", "run", pane, command])
        .map_err(|cause| format!("pane run: {cause}"))
        .and_then(|_| {
            api.call(&["pane", "rename", pane, PANE])
                .map_err(|cause| format!("pane rename: {cause}"))
        });
    if let Err(cause) = started {
        // Best effort: the start's cause is the one reported; what stays has
        // no `slots` label, so the next tick does not take it for a viewer.
        let _ = match made {
            Made::Workspace(id) => close_one(api, "workspace", id),
            Made::Tab(id) => close_one(api, "tab", id),
            Made::Pane => close_one(api, "pane", pane),
        };
        return Err(Failure::Herdr(cause));
    }
    close_duplicate_panes(api, workspace, tab)
        .map_err(|cause| Failure::Herdr(format!("pane close: {cause}")))?;
    Ok(pane.to_string())
}

/// After this call made a workspace: when an older one labelled [`SPACE`]
/// exists too, closes this call's and returns the one kept.
fn settle_workspace(api: &dyn Api, mine: &str) -> Result<Option<String>, String> {
    let ids = space_ids(api)?;
    match ids.first() {
        Some(oldest) if oldest != mine && ids.iter().any(|id| id == mine) => {
            close_one(api, "workspace", mine)?;
            Ok(Some(oldest.clone()))
        }
        Some(_) | None => Ok(None),
    }
}

/// Two ticks racing on one tab can make two viewer panes: the higher closes.
fn close_duplicate_panes(api: &dyn Api, workspace: &str, tab: &str) -> Result<(), String> {
    let mut viewers: Vec<String> = panes_in_tab(api, workspace, tab)?
        .into_iter()
        .filter(|(_, label)| label == PANE)
        .map(|(id, _)| id)
        .collect();
    viewers.sort_by_key(|id| pane_number(id));
    for extra in viewers.iter().skip(1) {
        close_one(api, "pane", extra)?;
    }
    Ok(())
}

/// For a pane that is missing: `Some(waited)` when it stays missing this
/// tick (it died before a tick saw it, and fewer than [`WAIT_TICKS`] ticks
/// have waited), `None` when it is to be made now.
fn wait_another_tick(watch_dir: &Path) -> Result<Option<u32>, Failure> {
    match read_stamp(watch_dir) {
        Some(Stamp::Unseen { created_at, waited }) if waited < WAIT_TICKS => {
            let waited = waited + 1;
            write_stamp(watch_dir, Stamp::Unseen { created_at, waited })?;
            Ok(Some(waited))
        }
        Some(Stamp::Unseen { .. } | Stamp::Seen { .. }) | None => Ok(None),
    }
}

/// A tick saw the pane alive: a later missing pane was closed by the person.
fn mark_seen(watch_dir: &Path) -> Result<(), Failure> {
    match read_stamp(watch_dir) {
        Some(Stamp::Unseen { created_at, .. }) => {
            write_stamp(watch_dir, Stamp::Seen { created_at })
        }
        Some(Stamp::Seen { .. }) | None => Ok(()),
    }
}

/// The stamp; one that is missing, unreadable or unparsable counts as absent.
fn read_stamp(watch_dir: &Path) -> Option<Stamp> {
    let bytes = std::fs::read(watch_dir.join(STAMP_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Writes the stamp through a temporary file renamed over it, so a crash
/// mid-write never leaves a truncated stamp that would reset the throttle.
fn write_stamp(watch_dir: &Path, stamp: Stamp) -> Result<(), Failure> {
    let path = watch_dir.join(STAMP_FILE);
    let partial = watch_dir.join(format!("{STAMP_FILE}.partial"));
    let body = serde_json::to_vec(&stamp).map_err(|error| Failure::State(error.to_string()))?;
    std::fs::write(&partial, body)
        .and_then(|()| std::fs::rename(&partial, &path))
        .map_err(|error| Failure::State(format!("{}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::cell::RefCell;

    /// A herdr that remembers what is made, renamed and closed.
    struct Space {
        workspaces: RefCell<Vec<Value>>,
        tabs: RefCell<Vec<Value>>,
        panes: RefCell<Vec<Value>>,
        calls: RefCell<Vec<String>>,
        /// A workspace a racing tick makes at the moment `workspace create` runs.
        racer: Option<(&'static str, &'static str, &'static str)>,
        /// A call, by its first words, that herdr refuses.
        refuses: Option<&'static str>,
    }

    impl Space {
        fn empty() -> Self {
            Self {
                workspaces: RefCell::new(Vec::new()),
                tabs: RefCell::new(Vec::new()),
                panes: RefCell::new(Vec::new()),
                calls: RefCell::new(Vec::new()),
                racer: None,
                refuses: None,
            }
        }

        /// An `orchestrator` space `w1` holding only the person's own tab.
        fn with_foreign_tab() -> Self {
            let api = Self::empty();
            api.add_space("w1");
            api.tabs.borrow_mut().push(
                json!({"tab_id": "w1:t1", "workspace_id": "w1", "label": "greenlift-tick-loop"}),
            );
            api.panes
                .borrow_mut()
                .push(json!({"pane_id": "w1:p1", "tab_id": "w1:t1", "label": ""}));
            api
        }

        fn add_space(&self, id: &str) {
            self.workspaces
                .borrow_mut()
                .push(json!({"workspace_id": id, "label": SPACE}));
        }

        fn add_viewer(&self, workspace: &str, tab: &str, pane: &str) {
            self.tabs
                .borrow_mut()
                .push(json!({"tab_id": tab, "workspace_id": workspace, "label": TAB}));
            self.panes
                .borrow_mut()
                .push(json!({"pane_id": pane, "tab_id": tab, "label": PANE}));
        }

        /// herdr closes a tab with its last pane and a space with its last tab.
        fn close_everything(&self) {
            self.panes.borrow_mut().clear();
            self.tabs.borrow_mut().clear();
            self.workspaces.borrow_mut().clear();
        }

        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }

        fn mutating(&self) -> Vec<String> {
            self.calls()
                .into_iter()
                .filter(|call| !call.ends_with(" list") && !call.contains(" list "))
                .collect()
        }

        fn space_count(&self) -> usize {
            self.workspaces.borrow().len()
        }

        fn viewer_count(&self) -> usize {
            self.panes
                .borrow()
                .iter()
                .filter(|pane| text(pane, "label") == Some(PANE))
                .count()
        }

        fn relabel(&self, items: &RefCell<Vec<Value>>, key: &str, id: &str, label: &str) {
            for item in items.borrow_mut().iter_mut() {
                if text(item, key) == Some(id) {
                    item["label"] = json!(label);
                }
            }
        }
    }

    impl Api for Space {
        fn call(&self, args: &[&str]) -> Result<Value, String> {
            let joined = args.join(" ");
            self.calls.borrow_mut().push(joined.clone());
            if self
                .refuses
                .is_some_and(|refused| joined.starts_with(refused))
            {
                return Err("refused".into());
            }
            match (args[0], args[1]) {
                ("workspace", "list") => Ok(json!({"workspaces": *self.workspaces.borrow()})),
                ("workspace", "create") => {
                    if let Some((workspace, tab, pane)) = self.racer {
                        self.add_space(workspace);
                        self.add_viewer(workspace, tab, pane);
                    }
                    self.add_space("w9");
                    self.tabs
                        .borrow_mut()
                        .push(json!({"tab_id": "w9:t1", "workspace_id": "w9", "label": ""}));
                    self.panes
                        .borrow_mut()
                        .push(json!({"pane_id": "w9:p1", "tab_id": "w9:t1", "label": ""}));
                    Ok(json!({
                        "workspace": {"workspace_id": "w9"},
                        "tab": {"tab_id": "w9:t1"},
                        "root_pane": {"pane_id": "w9:p1"}
                    }))
                }
                ("tab", "list") => {
                    let in_space: Vec<Value> = self
                        .tabs
                        .borrow()
                        .iter()
                        .filter(|tab| text(tab, "workspace_id") == Some(args[3]))
                        .cloned()
                        .collect();
                    Ok(json!({"tabs": in_space}))
                }
                ("tab", "create") => {
                    self.tabs.borrow_mut().push(
                        json!({"tab_id": "w1:t9", "workspace_id": args[3], "label": args[5]}),
                    );
                    self.panes
                        .borrow_mut()
                        .push(json!({"pane_id": "w1:p20", "tab_id": "w1:t9", "label": ""}));
                    Ok(json!({"tab": {"tab_id": "w1:t9"}, "root_pane": {"pane_id": "w1:p20"}}))
                }
                ("tab", "rename") => {
                    self.relabel(&self.tabs, "tab_id", args[2], args[3]);
                    Ok(Value::Null)
                }
                ("pane", "list") => Ok(json!({"panes": *self.panes.borrow()})),
                ("pane", "split") => {
                    let tab = self
                        .panes
                        .borrow()
                        .iter()
                        .find(|pane| text(pane, "pane_id") == Some(args[2]))
                        .and_then(|pane| text(pane, "tab_id").map(str::to_string))
                        .unwrap_or_default();
                    self.panes
                        .borrow_mut()
                        .push(json!({"pane_id": "w1:p30", "tab_id": tab, "label": ""}));
                    Ok(json!({"pane": {"pane_id": "w1:p30"}}))
                }
                ("pane", "rename") => {
                    self.relabel(&self.panes, "pane_id", args[2], args[3]);
                    Ok(Value::Null)
                }
                ("pane" | "tab" | "workspace", "close") => {
                    let (items, key) = match args[0] {
                        "pane" => (&self.panes, "pane_id"),
                        "tab" => (&self.tabs, "tab_id"),
                        _ => (&self.workspaces, "workspace_id"),
                    };
                    items
                        .borrow_mut()
                        .retain(|item| text(item, key) != Some(args[2]));
                    // herdr closes a tab's panes with it.
                    if args[0] == "tab" {
                        self.panes
                            .borrow_mut()
                            .retain(|pane| text(pane, "tab_id") != Some(args[2]));
                    }
                    Ok(Value::Null)
                }
                (_, _) => Ok(Value::Null),
            }
        }
    }

    const COMMAND: &str = "exec greenlift slots";
    const NOW: i64 = 1_000;

    fn watch() -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::temp_dir("orchestrator-space")
    }

    #[test]
    fn an_absent_space_gets_a_workspace_a_named_tab_and_a_running_pane() {
        let api = Space::empty();
        let ensured = ensure(&api, &watch(), COMMAND, NOW);
        assert_eq!(ensured, Ensured::Created("w9:p1".into()));
        assert_eq!(
            api.mutating(),
            [
                "workspace create --label orchestrator --no-focus",
                "tab rename w9:t1 slots",
                "pane run w9:p1 exec greenlift slots",
                "pane rename w9:p1 slots",
            ]
        );
    }

    #[test]
    fn a_space_with_only_a_foreign_tab_gets_one_tab_and_the_foreign_tab_is_untouched() {
        let api = Space::with_foreign_tab();
        let ensured = ensure(&api, &watch(), COMMAND, NOW);
        assert_eq!(ensured, Ensured::Created("w1:p20".into()));
        assert_eq!(
            api.mutating(),
            [
                "tab create --workspace w1 --label slots --no-focus",
                "pane run w1:p20 exec greenlift slots",
                "pane rename w1:p20 slots",
            ]
        );
        let tabs = api.tabs.borrow();
        assert_eq!(text(&tabs[0], "label"), Some("greenlift-tick-loop"));
        let panes = api.panes.borrow();
        assert_eq!(text(&panes[0], "label"), Some(""));
    }

    #[test]
    fn a_tab_without_its_pane_gets_a_split_off_its_oldest_pane() {
        let api = Space::with_foreign_tab();
        api.tabs
            .borrow_mut()
            .push(json!({"tab_id": "w1:t5", "workspace_id": "w1", "label": TAB}));
        api.panes
            .borrow_mut()
            .push(json!({"pane_id": "w1:p8", "tab_id": "w1:t5", "label": "other"}));
        let ensured = ensure(&api, &watch(), COMMAND, NOW);
        assert_eq!(ensured, Ensured::Created("w1:p30".into()));
        assert_eq!(
            api.mutating(),
            [
                "pane split w1:p8 --direction down --no-focus",
                "pane run w1:p30 exec greenlift slots",
                "pane rename w1:p30 slots",
            ]
        );
    }

    #[test]
    fn a_present_pane_makes_no_mutating_call() {
        let api = Space::with_foreign_tab();
        api.add_viewer("w1", "w1:t5", "w1:p7");
        assert_eq!(ensure(&api, &watch(), COMMAND, NOW), Ensured::Present);
        assert_eq!(api.mutating(), Vec::<String>::new());
        assert!(!api.calls().iter().any(|call| call.contains("pane run")));
    }

    #[test]
    fn a_pane_that_was_seen_and_then_closed_is_made_again_at_once() {
        let dir = watch();
        let api = Space::empty();
        assert_eq!(
            ensure(&api, &dir, COMMAND, NOW),
            Ensured::Created("w9:p1".into())
        );
        assert_eq!(ensure(&api, &dir, COMMAND, NOW + 60), Ensured::Present);
        assert_eq!(read_stamp(&dir), Some(Stamp::Seen { created_at: NOW }));
        api.close_everything();
        assert_eq!(
            ensure(&api, &dir, COMMAND, NOW + 120),
            Ensured::Created("w9:p1".into())
        );
    }

    #[test]
    fn a_pane_never_seen_alive_is_skipped_four_ticks_then_made_again() {
        let dir = watch();
        let api = Space::empty();
        assert_eq!(
            ensure(&api, &dir, COMMAND, NOW),
            Ensured::Created("w9:p1".into())
        );
        api.close_everything();
        for waited in 1..=WAIT_TICKS {
            assert_eq!(
                ensure(&api, &dir, COMMAND, NOW + i64::from(waited)),
                Ensured::Skipped { waited }
            );
        }
        assert!(matches!(
            ensure(&api, &dir, COMMAND, NOW + 5),
            Ensured::Created(_)
        ));
        let runs = api
            .calls()
            .iter()
            .filter(|call| call.starts_with("pane run"))
            .count();
        assert_eq!(runs, 2, "{:?}", api.calls());
        assert_eq!(
            read_stamp(&dir),
            Some(Stamp::Unseen {
                created_at: NOW + 5,
                waited: 0
            })
        );
    }

    #[test]
    fn an_unreadable_stamp_counts_as_absent() {
        let dir = watch();
        std::fs::write(dir.join(STAMP_FILE), "not json").unwrap();
        let api = Space::empty();
        assert!(matches!(
            ensure(&api, &dir, COMMAND, NOW),
            Ensured::Created(_)
        ));
    }

    #[test]
    fn two_ensures_racing_leave_one_workspace() {
        let mut api = Space::empty();
        api.racer = Some(("w1", "w1:t1", "w1:p1"));
        let ensured = ensure(&api, &watch(), COMMAND, NOW);
        assert_eq!(ensured, Ensured::Present);
        assert_eq!(api.space_count(), 1);
        assert_eq!(api.viewer_count(), 1);
        assert!(api.calls().contains(&"workspace close w9".to_string()));
        assert!(!api.calls().iter().any(|call| call.starts_with("pane run")));
    }

    #[test]
    fn two_viewer_panes_in_the_tab_leave_the_lower_one() {
        let api = Space::with_foreign_tab();
        api.add_viewer("w1", "w1:t5", "w1:p7");
        api.panes
            .borrow_mut()
            .push(json!({"pane_id": "w1:p25", "tab_id": "w1:t5", "label": PANE}));
        close_duplicate_panes(&api, "w1", "w1:t5").unwrap();
        assert_eq!(api.viewer_count(), 1);
        assert_eq!(api.mutating(), ["pane close w1:p25"]);
    }

    #[test]
    fn a_failed_run_closes_the_tab_it_made_and_the_next_tick_makes_it_again() {
        let dir = watch();
        let mut api = Space::with_foreign_tab();
        api.refuses = Some("pane run");
        assert_eq!(
            ensure(&api, &dir, COMMAND, NOW),
            Ensured::Failed(Failure::Herdr("pane run: refused".into()))
        );
        assert!(api.calls().contains(&"tab close w1:t9".to_string()));
        assert_eq!(api.viewer_count(), 0);
        assert_eq!(read_stamp(&dir), None);
        api.refuses = None;
        assert!(matches!(
            ensure(&api, &dir, COMMAND, NOW + 60),
            Ensured::Created(_)
        ));
        assert_eq!(api.viewer_count(), 1);
    }

    #[test]
    fn a_failed_rename_closes_the_pane_it_split_off() {
        let mut api = Space::with_foreign_tab();
        api.tabs
            .borrow_mut()
            .push(json!({"tab_id": "w1:t5", "workspace_id": "w1", "label": TAB}));
        api.panes
            .borrow_mut()
            .push(json!({"pane_id": "w1:p8", "tab_id": "w1:t5", "label": "other"}));
        api.refuses = Some("pane rename");
        assert_eq!(
            ensure(&api, &watch(), COMMAND, NOW),
            Ensured::Failed(Failure::Herdr("pane rename: refused".into()))
        );
        assert!(api.calls().contains(&"pane close w1:p30".to_string()));
    }

    #[test]
    fn a_failed_tab_rename_closes_the_workspace_it_made() {
        let mut api = Space::empty();
        api.refuses = Some("tab rename");
        assert_eq!(
            ensure(&api, &watch(), COMMAND, NOW),
            Ensured::Failed(Failure::Herdr("tab rename: refused".into()))
        );
        assert_eq!(api.space_count(), 0);
    }

    #[test]
    fn a_busy_lock_gives_busy_and_no_call() {
        let dir = watch();
        let held = greenlift_core::procs::LockFile::try_acquire_private(&dir.join(LOCK_FILE))
            .unwrap()
            .unwrap();
        let api = Space::empty();
        assert_eq!(ensure(&api, &dir, COMMAND, NOW), Ensured::Busy);
        assert!(api.calls().is_empty());
        drop(held);
    }

    #[test]
    fn a_first_call_herdr_refuses_is_unreachable() {
        struct Down;
        impl Api for Down {
            fn call(&self, _: &[&str]) -> Result<Value, String> {
                Err("no herdr server is running".into())
            }
        }
        assert_eq!(
            ensure(&Down, &watch(), COMMAND, NOW),
            Ensured::Failed(Failure::Unreachable("no herdr server is running".into()))
        );
    }

    #[test]
    fn a_stamp_that_cannot_be_written_is_a_state_failure() {
        let dir = watch();
        std::fs::create_dir(dir.join(STAMP_FILE)).unwrap();
        let api = Space::empty();
        assert!(matches!(
            ensure(&api, &dir, COMMAND, NOW),
            Ensured::Failed(Failure::State(_))
        ));
    }
}
