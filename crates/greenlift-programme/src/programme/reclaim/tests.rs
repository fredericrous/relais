use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;

const GIB: u64 = 1024 * 1024 * 1024;

/// A stub machine: free space rises by each executed step's yield.
struct Stub {
    free: RefCell<u64>,
    steps: BTreeMap<&'static str, Vec<Step>>,
    holders: BTreeMap<PathBuf, Result<Option<u32>, String>>,
    executed: RefCell<Vec<String>>,
}

impl Stub {
    fn new(free_gib: u64) -> Self {
        Self {
            free: RefCell::new(free_gib * GIB),
            steps: BTreeMap::new(),
            holders: BTreeMap::new(),
            executed: RefCell::new(Vec::new()),
        }
    }

    fn step(mut self, source: &'static str, path: &str, gib: u64) -> Self {
        let step = Step {
            source,
            action: Action::Remove(PathBuf::from(path)),
            guard: Some(PathBuf::from(path)),
            estimate: gib * GIB,
        };
        self.steps.entry(source).or_default().push(step);
        self
    }
}

impl Host for Stub {
    fn free(&self) -> Option<u64> {
        Some(*self.free.borrow())
    }
    fn plan(&self, source: &str) -> Result<Vec<Step>, String> {
        Ok(self.steps.get(source).cloned().unwrap_or_default())
    }
    fn holder(&self, path: &Path) -> Result<Option<u32>, String> {
        self.holders.get(path).cloned().unwrap_or(Ok(None))
    }
    fn execute(&self, action: &Action) -> Result<(), String> {
        let label = action.label();
        let gained = self
            .steps
            .values()
            .flatten()
            .find(|step| step.action.label() == label)
            .map_or(0, |step| step.estimate);
        *self.free.borrow_mut() += gained;
        self.executed.borrow_mut().push(label);
        Ok(())
    }
}

fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("relais-reclaim-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
    std::fs::create_dir_all(&path).expect("scratch");
    path
}

fn never() -> bool {
    false
}

#[test]
fn the_run_stops_once_free_space_reaches_the_target() {
    let ledger = scratch("stops").join("reclaimed.jsonl");
    let host = Stub::new(10)
        .step("worktree-target", "/a", 4)
        .step("worktree-target", "/b", 4)
        .step("tmp", "/c", 4)
        .step("tool-cache", "/d", 4);
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &never);
    assert_eq!(*host.executed.borrow(), ["/a", "/b"]);
    assert!(report.reached);
    assert_eq!(report.freed(), 8 * GIB);
    assert!(report.ok());
    let text = std::fs::read_to_string(&ledger).expect("ledger");
    assert_eq!(
        text.lines().count(),
        4,
        "an intent and a done line per step"
    );
    assert!(text.lines().next().expect("first").contains("\"intent\""));
    assert!(text.contains("\"freed_bytes\":4294967296"));
}

#[test]
fn a_held_path_and_an_unanswered_probe_keep_their_targets() {
    let ledger = scratch("held").join("reclaimed.jsonl");
    let mut host = Stub::new(1)
        .step("worktree-target", "/held", 5)
        .step("worktree-target", "/blind", 5)
        .step("tmp", "/free", 5);
    host.holders.insert("/held".into(), Ok(Some(42)));
    host.holders
        .insert("/blind".into(), Err("lsof exit 2".into()));
    let report = reclaim(&host, 5 * GIB, Effects::Write, &ledger, &never);
    assert_eq!(*host.executed.borrow(), ["/free"]);
    let words: Vec<_> = report.entries.iter().map(|e| e.outcome.word()).collect();
    assert_eq!(words, ["kept:busy", "kept:unknown", "removed"]);
    assert!(report.entries[0].line().contains("(pid 42)"));
    assert!(report.troubled(), "an unknown probe is trouble");
}

#[test]
fn a_dry_run_executes_nothing_and_writes_no_ledger() {
    let ledger = scratch("dry").join("reclaimed.jsonl");
    let host = Stub::new(10)
        .step("worktree-target", "/a", 4)
        .step("tmp", "/b", 4)
        .step("tmp", "/c", 4);
    let report = reclaim(&host, 16 * GIB, Effects::DryRun, &ledger, &never);
    assert!(host.executed.borrow().is_empty());
    assert!(!ledger.exists());
    assert_eq!(report.entries.len(), 2, "stops once the estimates reach it");
    assert!(report.reached);
    assert!(report.lines(Effects::DryRun)[0].starts_with("reclaim (dry run)"));
}

#[test]
fn free_space_already_at_the_target_does_nothing() {
    let host = Stub::new(30).step("tmp", "/a", 4);
    let ledger = scratch("met").join("l.jsonl");
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &never);
    assert!(host.executed.borrow().is_empty());
    assert!(report.ok());
    assert!(report.lines(Effects::Write)[1].contains("nothing to do"));
}

#[test]
fn a_target_that_cannot_be_reached_says_so_and_is_not_ok() {
    let host = Stub::new(1).step("tmp", "/a", 2);
    let ledger = scratch("short").join("l.jsonl");
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &never);
    assert!(!report.reached && !report.ok());
    let last = report.lines(Effects::Write).pop().expect("last line");
    assert!(last.contains("still below target"), "{last}");
    assert_eq!(report.json()["reached_target"], false);
}

#[test]
fn an_interrupt_ends_the_pass_between_steps() {
    let host = Stub::new(1).step("tmp", "/a", 2).step("tmp", "/b", 2);
    let ledger = scratch("stop").join("l.jsonl");
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &|| true);
    assert!(host.executed.borrow().is_empty());
    assert!(report.notes.contains(&"interrupted".to_string()));
}

#[test]
fn only_a_gone_owner_makes_a_worktree_a_candidate() {
    let repo = scratch("board");
    let board = serde_json::json!([{
        "path": repo,
        "worktrees": [
            {"path": repo, "branch": "main", "owner": null},
            {"path": "/x/gone", "owner": {"state": "gone"}},
            {"path": "/x/live", "owner": {"state": "live"}},
            {"path": "/x/none", "owner": null},
        ]
    }])
    .to_string();
    assert_eq!(
        gone_worktrees(&board, &repo).expect("parse"),
        [PathBuf::from("/x/gone")]
    );
    assert!(gone_worktrees("not json", &repo).is_err());
}

#[test]
fn tmp_names_keep_sessions_and_system_entries_out() {
    assert!(tmp_name_ok("build-cache"));
    assert!(!tmp_name_ok("claude-501"));
    assert!(!tmp_name_ok("com.apple.launchd.x"));
    assert!(!tmp_name_ok(".hidden"));
}

#[test]
fn the_real_host_removes_a_plain_entry_and_refuses_a_swapped_symlink() {
    let dir = scratch("real");
    let plain = dir.join("aged");
    std::fs::create_dir_all(plain.join("deep")).expect("dir");
    std::fs::write(plain.join("deep/file"), "x").expect("file");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).expect("outside");
    std::fs::write(outside.join("keep"), "x").expect("keep");
    let link = dir.join("link");
    std::os::unix::fs::symlink(&outside, &link).expect("symlink");
    let host = RealHost::new(
        &greenlift_core::disk::StatvfsProbe,
        vec![dir.clone()],
        Vec::new(),
        dir.clone(),
        &super::super::reap::Real,
    );
    host.execute(&Action::Remove(plain.clone()))
        .expect("removed");
    assert!(!plain.exists());
    assert!(host.execute(&Action::Remove(link)).is_err());
    assert!(outside.join("keep").exists(), "a link is never followed");
}
