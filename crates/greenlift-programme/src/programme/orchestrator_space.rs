//! The `orchestrator` space in herdr: one tab `slots` whose pane `slots`
//! runs the slot viewer (`relais slots`).
//!
//! The tick calls [`ensure`] before it reaps. It is idempotent: a viewer that
//! is already there is never touched, a space or tab the person made for
//! something else (a `relais-tick-loop` tab, say) is never renamed, closed or
//! run in, and two ticks that race end with one space and one viewer pane.
//!
//! herdr is a viewer here as everywhere: a failed call is a cause the tick
//! logs, never an error it returns.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::herdr::{self, Api};

/// The label of the space.
pub const SPACE: &str = "orchestrator";
/// The label of the tab that holds the viewer.
pub const TAB: &str = "slots";
/// The label of the viewer's pane.
pub const PANE: &str = "slots";

/// How many ticks a pane that died before any tick saw it is left closed.
const WAIT_TICKS: u32 = 4;

const LOCK_FILE: &str = "orchestrator-space.lock";
const STAMP_FILE: &str = "orchestrator-space.json";

/// What one [`ensure`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ensured {
    /// The viewer's pane was there; nothing was changed.
    Present,
    /// The viewer's pane was made and started: its id.
    Created(String),
    /// The pane is gone and died before a tick saw it, so it is not made
    /// again yet: how many ticks it has waited.
    Skipped { waited: u32 },
    /// Another tick is ensuring the space; herdr was not called.
    Busy,
    /// herdr, the lock or the stamp failed: the cause.
    Failed(String),
}

/// The throttle stamp: when the pane was made, whether a later tick saw it
/// alive, and how many ticks a missing, never-seen pane has waited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    created_at: i64,
    seen: bool,
    waited: u32,
}

/// Makes sure the space, its tab and the viewer's pane exist, and starts
/// `command` in a pane it had to make.
pub fn ensure(api: &dyn Api, watch_dir: &Path, command: &str, now: i64) -> Ensured {
    if let Err(error) = std::fs::create_dir_all(watch_dir) {
        return Ensured::Failed(format!("{}: {error}", watch_dir.display()));
    }
    let lock_path = watch_dir.join(LOCK_FILE);
    let _lock = match greenlift_core::procs::LockFile::try_acquire_private(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Ensured::Busy,
        Err(error) => return Ensured::Failed(format!("{}: {error}", lock_path.display())),
    };
    match ensure_locked(api, watch_dir, command, now) {
        Ok(ensured) => ensured,
        Err(cause) => Ensured::Failed(cause),
    }
}

/// What a look-up found inside the space.
struct Inside {
    tab: Option<String>,
    pane: Option<String>,
    /// The oldest pane of the tab, the one a new pane is split off.
    oldest: Option<String>,
}

fn ensure_locked(
    api: &dyn Api,
    watch_dir: &Path,
    command: &str,
    now: i64,
) -> Result<Ensured, String> {
    let workspace = space_ids(api)?.into_iter().next();
    let known = match workspace {
        Some(id) => {
            let inside = look_up_in(api, &id)?;
            Some((id, inside))
        }
        None => None,
    };
    if known
        .as_ref()
        .is_some_and(|(_, inside)| inside.pane.is_some())
    {
        mark_seen(watch_dir)?;
        return Ok(Ensured::Present);
    }
    if let Some(waited) = wait_another_tick(watch_dir)? {
        return Ok(Ensured::Skipped { waited });
    }
    match make(api, known, command)? {
        Some(pane) => {
            write_stamp(
                watch_dir,
                &Stamp {
                    created_at: now,
                    seen: false,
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
    let mut ids: Vec<String> = herdr::array(&listed, "workspaces")
        .filter(|space| herdr::text(space, "label") == Some(SPACE))
        .filter_map(|space| herdr::text(space, "workspace_id").map(str::to_string))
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
    let tab = herdr::array(&tabs, "tabs")
        .find(|tab| herdr::text(tab, "label") == Some(TAB))
        .and_then(|tab| herdr::text(tab, "tab_id").map(str::to_string));
    let Some(tab) = tab else {
        return Ok(Inside {
            tab: None,
            pane: None,
            oldest: None,
        });
    };
    let panes = herdr::panes_in_tab(api, workspace, &tab)?;
    Ok(Inside {
        pane: panes
            .iter()
            .find(|(_, label)| label == PANE)
            .map(|(id, _)| id.clone()),
        oldest: panes.first().map(|(id, _)| id.clone()),
        tab: Some(tab),
    })
}

/// Makes what is missing and starts `command` in the pane. `None` when a
/// racing tick turned out to have made the pane first.
fn make(
    api: &dyn Api,
    known: Option<(String, Inside)>,
    command: &str,
) -> Result<Option<String>, String> {
    let (workspace, inside, fresh_root) = match known {
        Some((workspace, inside)) => (workspace, inside, None),
        None => {
            let made = api.call(&["workspace", "create", "--label", SPACE, "--no-focus"])?;
            let mine = herdr::id_of(&made, &["workspace"], "workspace_id")?;
            let tab = herdr::id_of(&made, &["tab"], "tab_id")?;
            let root = herdr::id_of(&made, &["root_pane"], "pane_id")?;
            api.call(&["tab", "rename", &tab, TAB])?;
            match settle_workspace(api, &mine)? {
                None => {
                    let inside = Inside {
                        tab: Some(tab),
                        pane: None,
                        oldest: Some(root.clone()),
                    };
                    (mine, inside, Some(root))
                }
                Some(kept) => {
                    let inside = look_up_in(api, &kept)?;
                    if inside.pane.is_some() {
                        return Ok(None);
                    }
                    (kept, inside, None)
                }
            }
        }
    };
    let (tab, pane) = match (fresh_root, inside) {
        (Some(root), inside) => (inside.tab.unwrap_or_default(), root),
        (None, Inside { tab: None, .. }) => {
            let made = api.call(&[
                "tab",
                "create",
                "--workspace",
                &workspace,
                "--label",
                TAB,
                "--no-focus",
            ])?;
            (
                herdr::id_of(&made, &["tab"], "tab_id")?,
                herdr::id_of(&made, &["root_pane"], "pane_id")?,
            )
        }
        (
            None,
            Inside {
                tab: Some(tab),
                oldest,
                ..
            },
        ) => {
            let from = oldest.ok_or_else(|| format!("tab {TAB} has no pane to split"))?;
            let made = api.call(&["pane", "split", &from, "--direction", "down", "--no-focus"])?;
            (tab, herdr::id_of(&made, &["pane"], "pane_id")?)
        }
    };
    api.call(&["pane", "rename", &pane, PANE])?;
    api.call(&["pane", "run", &pane, command])?;
    close_duplicate_panes(api, &workspace, &tab)?;
    Ok(Some(pane))
}

/// After this call made a workspace: when an older one labelled [`SPACE`]
/// exists too, closes this call's and returns the one kept.
fn settle_workspace(api: &dyn Api, mine: &str) -> Result<Option<String>, String> {
    let ids = space_ids(api)?;
    match ids.first() {
        Some(oldest) if oldest != mine && ids.iter().any(|id| id == mine) => {
            herdr::close_one(api, "workspace", mine)?;
            Ok(Some(oldest.clone()))
        }
        _ => Ok(None),
    }
}

/// Two ticks racing on one tab can make two viewer panes: the higher closes.
fn close_duplicate_panes(api: &dyn Api, workspace: &str, tab: &str) -> Result<(), String> {
    let mut viewers: Vec<String> = herdr::panes_in_tab(api, workspace, tab)?
        .into_iter()
        .filter(|(_, label)| label == PANE)
        .map(|(id, _)| id)
        .collect();
    viewers.sort_by_key(|id| herdr::pane_number(id));
    for extra in viewers.iter().skip(1) {
        herdr::close_one(api, "pane", extra)?;
    }
    Ok(())
}

/// For a pane that is missing: `Some(waited)` when it stays missing this
/// tick (it died before a tick saw it, and fewer than [`WAIT_TICKS`] ticks
/// have waited), `None` when it is to be made now.
fn wait_another_tick(watch_dir: &Path) -> Result<Option<u32>, String> {
    let Some(stamp) = read_stamp(watch_dir) else {
        return Ok(None);
    };
    if stamp.seen || stamp.waited >= WAIT_TICKS {
        return Ok(None);
    }
    let waited = stamp.waited + 1;
    write_stamp(watch_dir, &Stamp { waited, ..stamp })?;
    Ok(Some(waited))
}

/// A tick saw the pane alive: a later missing pane was closed by the person.
fn mark_seen(watch_dir: &Path) -> Result<(), String> {
    match read_stamp(watch_dir) {
        Some(stamp) if !stamp.seen => write_stamp(
            watch_dir,
            &Stamp {
                seen: true,
                ..stamp
            },
        ),
        _ => Ok(()),
    }
}

/// The stamp; one that is missing, unreadable or unparsable counts as absent.
fn read_stamp(watch_dir: &Path) -> Option<Stamp> {
    let bytes = std::fs::read(watch_dir.join(STAMP_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_stamp(watch_dir: &Path, stamp: &Stamp) -> Result<(), String> {
    let path = watch_dir.join(STAMP_FILE);
    let body = serde_json::to_vec(stamp).map_err(|error| error.to_string())?;
    std::fs::write(&path, body).map_err(|error| format!("{}: {error}", path.display()))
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
    }

    impl Space {
        fn empty() -> Self {
            Self {
                workspaces: RefCell::new(Vec::new()),
                tabs: RefCell::new(Vec::new()),
                panes: RefCell::new(Vec::new()),
                calls: RefCell::new(Vec::new()),
                racer: None,
            }
        }

        /// An `orchestrator` space `w1` holding only the person's own tab.
        fn with_foreign_tab() -> Self {
            let api = Self::empty();
            api.add_space("w1");
            api.tabs.borrow_mut().push(
                json!({"tab_id": "w1:t1", "workspace_id": "w1", "label": "relais-tick-loop"}),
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
                .filter(|pane| herdr::text(pane, "label") == Some(PANE))
                .count()
        }

        fn relabel(&self, list: &RefCell<Vec<Value>>, key: &str, id: &str, label: &str) {
            for item in list.borrow_mut().iter_mut() {
                if herdr::text(item, key) == Some(id) {
                    item["label"] = json!(label);
                }
            }
        }
    }

    impl Api for Space {
        fn call(&self, args: &[&str]) -> Result<Value, String> {
            self.calls.borrow_mut().push(args.join(" "));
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
                    let all: Vec<Value> = self
                        .tabs
                        .borrow()
                        .iter()
                        .filter(|tab| herdr::text(tab, "workspace_id") == Some(args[3]))
                        .cloned()
                        .collect();
                    Ok(json!({"tabs": all}))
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
                        .find(|pane| herdr::text(pane, "pane_id") == Some(args[2]))
                        .and_then(|pane| herdr::text(pane, "tab_id").map(str::to_string))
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
                (kind, "close") => {
                    let (list, key) = match kind {
                        "pane" => (&self.panes, "pane_id"),
                        "tab" => (&self.tabs, "tab_id"),
                        _ => (&self.workspaces, "workspace_id"),
                    };
                    list.borrow_mut()
                        .retain(|item| herdr::text(item, key) != Some(args[2]));
                    Ok(Value::Null)
                }
                _ => Ok(Value::Null),
            }
        }
    }

    const COMMAND: &str = "exec relais slots";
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
                "pane rename w9:p1 slots",
                "pane run w9:p1 exec relais slots",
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
                "pane rename w1:p20 slots",
                "pane run w1:p20 exec relais slots",
            ]
        );
        let tabs = api.tabs.borrow();
        assert_eq!(herdr::text(&tabs[0], "label"), Some("relais-tick-loop"));
        let panes = api.panes.borrow();
        assert_eq!(herdr::text(&panes[0], "label"), Some(""));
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
                "pane rename w1:p30 slots",
                "pane run w1:p30 exec relais slots",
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
        for waited in 1..=4 {
            assert_eq!(
                ensure(&api, &dir, COMMAND, NOW + waited as i64),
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
        let stamp = read_stamp(&dir).unwrap();
        assert_eq!(
            stamp,
            Stamp {
                created_at: NOW + 5,
                seen: false,
                waited: 0
            }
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
    fn a_herdr_error_is_a_failed_value() {
        struct Down;
        impl Api for Down {
            fn call(&self, _: &[&str]) -> Result<Value, String> {
                Err("no herdr server is running".into())
            }
        }
        assert_eq!(
            ensure(&Down, &watch(), COMMAND, NOW),
            Ensured::Failed("no herdr server is running".into())
        );
    }
}
