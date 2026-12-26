use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;

#[cfg(unix)]
use std::time::Duration;

const GIB: u64 = 1024 * 1024 * 1024;

/// A stub machine: free space rises by each executed step's yield.
struct Stub {
    free: RefCell<u64>,
    steps: Vec<Step>,
    holders: BTreeMap<PathBuf, Result<Option<u32>, String>>,
    executed: RefCell<Vec<String>>,
}

impl Stub {
    fn new(free_gib: u64) -> Self {
        Self {
            free: RefCell::new(free_gib * GIB),
            steps: Vec::new(),
            holders: BTreeMap::new(),
            executed: RefCell::new(Vec::new()),
        }
    }

    fn step(mut self, source: Source, path: &str, gib: u64) -> Self {
        let step = Step {
            source,
            action: Action::Remove(PathBuf::from(path)),
            guard: Some(PathBuf::from(path)),
            estimate: gib * GIB,
        };
        self.steps.push(step);
        self
    }
}

impl Host for Stub {
    fn free(&self) -> Option<u64> {
        Some(*self.free.borrow())
    }
    fn plan(&self, source: Source, _stop: &dyn Fn() -> bool) -> Result<Plan, String> {
        Ok(Plan {
            steps: self
                .steps
                .iter()
                .filter(|step| step.source == source)
                .cloned()
                .collect(),
            kept: Vec::new(),
        })
    }
    fn holder(&self, path: &Path) -> Result<Option<u32>, String> {
        self.holders.get(path).cloned().unwrap_or(Ok(None))
    }
    fn execute(&self, action: &Action) -> Result<(), Refusal> {
        let label = action.label();
        let gained = self
            .steps
            .iter()
            .find(|step| step.action.label() == label)
            .map_or(0, |step| step.estimate);
        *self.free.borrow_mut() += gained;
        self.executed.borrow_mut().push(label);
        Ok(())
    }
}

fn scratch(name: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("greenlift-reclaim-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path); // a fresh scratch: absence is fine
    std::fs::create_dir_all(&path).expect("scratch");
    path
}

fn never(_: Source) -> bool {
    false
}

#[test]
fn the_run_stops_once_free_space_reaches_the_target() {
    let ledger = scratch("stops").join("reclaimed.jsonl");
    let host = Stub::new(10)
        .step(Source::WorktreeTarget, "/a", 4)
        .step(Source::WorktreeTarget, "/b", 4)
        .step(Source::Tmp, "/c", 4)
        .step(Source::ToolCache, "/d", 4);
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
        .step(Source::WorktreeTarget, "/held", 5)
        .step(Source::WorktreeTarget, "/blind", 5)
        .step(Source::Tmp, "/free", 5);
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
        .step(Source::WorktreeTarget, "/a", 4)
        .step(Source::Tmp, "/b", 4)
        .step(Source::Tmp, "/c", 4);
    let report = reclaim(&host, 16 * GIB, Effects::DryRun, &ledger, &never);
    assert!(host.executed.borrow().is_empty());
    assert!(!ledger.exists());
    assert_eq!(report.entries.len(), 2, "stops once the estimates reach it");
    assert!(report.reached);
    assert!(report.lines(Effects::DryRun)[0].starts_with("reclaim (dry run)"));
}

#[test]
fn free_space_already_at_the_target_does_nothing() {
    let host = Stub::new(30).step(Source::Tmp, "/a", 4);
    let ledger = scratch("met").join("l.jsonl");
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &never);
    assert!(host.executed.borrow().is_empty());
    assert!(report.ok());
    assert!(report.lines(Effects::Write)[1].contains("nothing to do"));
}

#[test]
fn a_target_that_cannot_be_reached_says_so_and_is_not_ok() {
    let host = Stub::new(1).step(Source::Tmp, "/a", 2);
    let ledger = scratch("short").join("l.jsonl");
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &never);
    assert!(!report.reached && !report.ok());
    let last = report.lines(Effects::Write).pop().expect("last line");
    assert!(last.contains("still below target"), "{last}");
    assert!(last.contains("lower GREENLIFT_DISK_FLOOR_GIB"), "{last}");
    assert_eq!(report.json()["reached_target"], false);
}

#[test]
fn a_short_run_by_hand_names_what_a_confirmation_would_free() {
    let entry = |outcome| Entry {
        source: Source::Repository,
        label: "/r/alpha".into(),
        estimate: 2 * GIB,
        outcome,
    };
    let report = Report {
        entries: vec![entry(Outcome::Unconfirmed)],
        ..Report::default()
    };
    let lines = report.lines(Effects::Write);
    assert_eq!(
        lines[1],
        "repository /r/alpha 2.0 GiB kept (idle and all on origin; goes only with --yes)"
    );
    let last = lines.last().expect("a last line");
    assert!(
        last.contains("with --yes to remove 1 idle checkout(s) (2.0 GiB)"),
        "{last}"
    );
}

#[test]
fn an_interrupt_ends_the_pass_between_steps() {
    let host = Stub::new(1)
        .step(Source::Tmp, "/a", 2)
        .step(Source::Tmp, "/b", 2);
    let ledger = scratch("stop").join("l.jsonl");
    let report = reclaim(&host, 16 * GIB, Effects::Write, &ledger, &|_| true);
    assert!(host.executed.borrow().is_empty());
    assert!(report.notes.iter().any(|note| note.contains("interrupted")));
}

#[test]
fn a_source_out_of_time_leaves_the_next_one_its_turn() {
    let host =
        Stub::new(1)
            .step(Source::WorktreeTarget, "/slow", 2)
            .step(Source::Repository, "/repo", 2);
    let ledger = scratch("turn").join("l.jsonl");
    let report = reclaim(&host, 3 * GIB, Effects::Write, &ledger, &|source| {
        source == Source::WorktreeTarget
    });
    assert_eq!(*host.executed.borrow(), ["/repo"]);
    assert_eq!(
        report.notes,
        ["worktree-target: interrupted or out of time"]
    );
}

#[test]
fn only_a_gone_owner_makes_a_worktree_a_candidate() {
    let repo = scratch("board");
    let board_json = serde_json::json!([{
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
        gone_worktrees(&board_json, &repo).expect("parse"),
        [PathBuf::from("/x/gone")]
    );
    assert!(gone_worktrees("not json", &repo).is_err());
    assert!(
        gone_worktrees("[{\"path\": \"/elsewhere\"}]", &repo).is_err(),
        "a document of another shape is not 'nothing to free'"
    );
}

#[test]
fn tmp_names_keep_sessions_and_system_entries_out() {
    assert!(tmp_name_ok("build-cache"));
    assert!(!tmp_name_ok("claude-501"));
    assert!(!tmp_name_ok("com.apple.launchd.x"));
    assert!(!tmp_name_ok(".hidden"));
}

#[cfg(unix)]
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

#[cfg(unix)]
fn age(path: &Path, days: u64) {
    let old = std::time::SystemTime::now() - Duration::from_secs(days * 86_400);
    let file = std::fs::File::open(path).expect("open");
    file.set_modified(old).expect("set mtime");
}

#[cfg(unix)]
const MIN_BYTES: u64 = 64 * 1024;

#[cfg(unix)]
fn big_file(path: &Path) {
    // Real blocks: `du` sizes a sparse file as empty.
    std::fs::write(path, vec![1u8; (MIN_BYTES + 4096) as usize]).expect("fill");
}

#[cfg(unix)]
#[test]
fn the_tmp_source_lists_only_aged_plain_entries_without_git() {
    let dir = scratch("tmp-source");
    let make = |name: &str| {
        let entry = dir.join(name);
        std::fs::create_dir_all(&entry).expect("entry");
        big_file(&entry.join("blob"));
        entry
    };
    let aged = make("aged");
    let fresh_inside = make("fresh-inside");
    let with_git = make("with-git");
    let session = make("claude-1");
    std::fs::create_dir_all(with_git.join(".git")).expect(".git");
    std::os::unix::fs::symlink(&aged, dir.join("link")).expect("symlink");
    for old in [&aged, &with_git, &session, &fresh_inside] {
        age(&old.join("blob"), 10);
        age(old, 10);
    }
    // A fresh file deep inside keeps the whole entry, though the entry's
    // own mtime is old again: only the deep age check can see it.
    std::fs::create_dir_all(fresh_inside.join("sub")).expect("sub");
    big_file(&fresh_inside.join("sub/sub-blob"));
    age(&fresh_inside.join("sub"), 10);
    age(&fresh_inside, 10);
    let mut host = RealHost::new(
        &greenlift_core::disk::StatvfsProbe,
        vec![dir.clone()],
        Vec::new(),
        dir.clone(),
        &super::super::reap::Real,
    );
    host.tmp_roots = vec![dir.clone()];
    assert_eq!(host.tmp_min_bytes, TMP_MIN_BYTES);
    host.tmp_min_bytes = MIN_BYTES;
    let plan = host.plan(Source::Tmp, &|| false).expect("plan");
    let listed: Vec<_> = plan.steps.iter().map(|step| step.action.label()).collect();
    assert_eq!(
        listed,
        [super::super::reap::canonical(&aged).display().to_string()]
    );
}
