use std::path::Path;

use super::*;
use greenlift_programme::programme::stranded::forge::parse_remote;

fn context() -> Context {
    Context {
        root: None,
        state_dir: PathBuf::from("/state"),
        home: PathBuf::from("/home"),
        floor: 0,
        effects: Effects::DryRun,
        quiet: true,
        from_tick: false,
        said: RefCell::default(),
    }
}

fn selected() -> Selected {
    Selected {
        name: "widget".into(),
        dir: PathBuf::from("/repos/widget"),
        repo_key: "k".into(),
        slugs: BTreeSet::new(),
        unread: BTreeSet::new(),
    }
}

fn next(error: &ReadError<'_>) -> String {
    read_again(&context(), &selected(), error)
}

#[test]
fn ci_wait_is_the_next_of_a_failed_checks_read_only() {
    let retry = Some("ci wait".to_owned());
    let checks = Class::Unknown(Fact::Checks);
    let other = Class::Unknown(Fact::Conflicting);
    assert_eq!(
        place_retry(Some("why"), &checks, retry.clone()),
        (None, retry.clone())
    );
    assert_eq!(
        place_retry(Some("why"), &other, retry.clone()),
        (retry.clone(), None)
    );
    assert_eq!(
        place_retry(None, &checks, retry.clone()),
        (retry.clone(), None)
    );
}

const DRY_RUN_AGAIN: &str = "git -C /repos/widget fetch origin --no-prune --no-auto-maintenance";

#[test]
fn the_next_of_a_failed_fetch_is_the_fetch_of_the_pass() {
    assert_eq!(
        fetch_args(Effects::DryRun),
        ["fetch", "origin", "--no-prune", "--no-auto-maintenance"]
    );
    assert_eq!(fetch_args(Effects::Write), ["fetch", "origin", "--prune"]);
    let write = Context {
        effects: Effects::Write,
        ..context()
    };
    for end in [
        CommandEnd::NotRun("timed out".into()),
        CommandEnd::Unstarted("spawn: gone".into()),
    ] {
        let error = ReadError::Fetch(CommandError {
            program: "git",
            argument: "fetch".into(),
            end,
        });
        assert_eq!(next(&error), DRY_RUN_AGAIN);
        assert_eq!(
            read_again(&write, &selected(), &error),
            "git -C /repos/widget fetch origin --prune"
        );
    }
}

#[test]
fn a_fetch_that_git_never_answered_is_run_again_as_git() {
    for cause in ["timed out", "No such file or directory"] {
        let error = ReadError::Fetch(CommandError {
            program: "git",
            argument: "fetch".into(),
            end: CommandEnd::NotRun(cause.into()),
        });
        assert_eq!(error.to_string(), format!("git: {cause}"));
        assert_eq!(next(&error), DRY_RUN_AGAIN);
    }
}

#[test]
fn an_interrupted_fetch_is_its_own_end_and_is_run_again_as_git() {
    let error = ReadError::Fetch(CommandError {
        program: "git",
        argument: "fetch".into(),
        end: ReadFailure::Interrupted.into(),
    });
    assert!(matches!(
        &error,
        ReadError::Fetch(CommandError {
            end: CommandEnd::Interrupted,
            ..
        })
    ));
    assert_eq!(error.to_string(), "git: interrupted");
    assert_eq!(next(&error), DRY_RUN_AGAIN);
}

#[test]
fn a_failed_read_keeps_its_cause() {
    let end = CommandEnd::from(ReadFailure::Failed("interrupted".into()));
    assert!(matches!(end, CommandEnd::NotRun(cause) if cause == "interrupted"));
}

#[test]
fn a_gh_operation_lists_the_pull_requests_and_the_others_run_dry() {
    let run = |operation| ForgeError::Run {
        operation,
        detail: "exit 1: no".into(),
    };
    let gh = run(Operation::GhPrList);
    assert_eq!(
        next(&ReadError::Forge(&gh)),
        "(cd /repos/widget && gh pr list --state all --limit 5)"
    );
    let remote = parse_remote("nothing").expect_err("no remote");
    let others = [
        run(Operation::GitConfig),
        run(Operation::GitRemote),
        run(Operation::ForgejoPullList),
        remote,
    ];
    for error in &others {
        assert_eq!(
            next(&ReadError::Forge(error)),
            "greenlift programme stranded --dry-run --repo widget",
            "{error}"
        );
    }
}

#[test]
fn only_a_merge_after_gh_could_not_view_names_its_own_command() {
    let looked = |operation| ForgeError::MergeAfter {
        repo: "acme/widget".into(),
        number: 9,
        candidate: None,
        cause: Box::new(ForgeError::Run {
            operation,
            detail: "exit 1: no".into(),
        }),
    };
    assert_eq!(
        looked_up(&looked(Operation::GhPrView)).as_deref(),
        Some("gh pr view 9 --repo acme/widget --json state")
    );
    assert_eq!(looked_up(&looked(Operation::ForgejoPull)), None);
    let nowhere = ForgeError::Repository {
        name: "a/..".into(),
    };
    assert_eq!(looked_up(&nowhere), None);
}

fn hold<'a>(
    said: &'a RefCell<BTreeSet<String>>,
    dir: &Path,
    primary: Result<Option<Primary>, String>,
) -> FleetHold<'a> {
    FleetHold {
        primary,
        state_dir: dir.to_path_buf(),
        name: "alpha".into(),
        repo_key: "path-key".into(),
        seen: RefCell::new(BTreeMap::new()),
        launches: RefCell::new(BTreeMap::new()),
        said,
    }
}

/// A tick launch of ticket `t1` of programme `p`.
fn launch(session: &str, at: i64) -> record::LaunchRecord {
    record::LaunchRecord {
        version: 1,
        repo: "alpha".into(),
        repo_key: "path-key".into(),
        slug: "p".into(),
        ticket: "t1".into(),
        session: session.into(),
        driver: "d".into(),
        pid: None,
        started: None,
        launcher_pid: None,
        launched_at: at,
        launched_at_ms: None,
        actor: false,
        resume: None,
        heartbeat: None,
        claimed_at: None,
        cluster: false,
        charged: Vec::new(),
        by_tick: true,
    }
}

/// What `said` holds, in order.
fn lines(said: &RefCell<BTreeSet<String>>) -> Vec<String> {
    said.borrow().iter().cloned().collect()
}

#[test]
fn a_skipped_launch_record_is_said_beside_an_unchanged_answer() {
    let dir = greenlift_core::test_support::short_temp_dir("stranded-lines");
    let launches = record::launches_dir(&dir);
    record::write(&launches, &launch("aa01", 100)).expect("record");
    let said = RefCell::default();
    assert_eq!(hold(&said, &dir, Ok(None)).holds("prog/p/t1"), Some(false));
    assert_eq!(lines(&said), Vec::<String>::new());

    let broken = launches.join("bb02.launch.json");
    std::fs::write(&broken, "not json").expect("broken");
    let skipped = format!(
        "skipped launch record {}: not read: expected ident at line 1 \
         column 2; a ticket with no readable record waits",
        broken.display()
    );
    // Beside the ticket's readable record, then alone.
    assert_eq!(hold(&said, &dir, Ok(None)).holds("prog/p/t1"), Some(false));
    assert_eq!(lines(&said), std::slice::from_ref(&skipped));
    let said = RefCell::default();
    assert_eq!(hold(&said, &dir, Ok(None)).holds("prog/p/t2"), None);
    assert_eq!(lines(&said), [skipped]);
}

#[cfg(unix)]
#[test]
fn a_fence_marker_that_cannot_be_read_is_said() {
    let dir = greenlift_core::test_support::short_temp_dir("stranded-marker");
    record::write(&record::launches_dir(&dir), &launch("aa01", 100)).expect("record");
    let own = programme_dir(&dir, "path-key", "p");
    std::fs::create_dir_all(own.parent().expect("parent")).expect("dirs");
    // A file where the programme's directory belongs.
    std::fs::write(&own, "").expect("file");
    let said = RefCell::default();
    assert_eq!(hold(&said, &dir, Ok(None)).holds("prog/p/t1"), None);
    let wanted = format!(
        "fence marker not read: {}: Not a directory (os error 20); \
         its ticket branch waits",
        own.join("fenced-aa01").display()
    );
    assert_eq!(lines(&said), [wanted]);
}

#[test]
fn a_branch_whose_latest_session_was_fenced_here_is_held_after_the_release() {
    let dir = greenlift_core::test_support::short_temp_dir("stranded-fenced");
    let launches = record::launches_dir(&dir);
    record::write(&launches, &launch("aa01", 100)).expect("record");
    let own = greenlift_programme::programme::drive::programme_dir(&dir, "path-key", "p");
    std::fs::create_dir_all(&own).expect("dir");
    std::fs::write(own.join("fenced-aa01"), "t1\nhomelab\n").expect("marker");
    let said = RefCell::default();
    let local = hold(&said, &dir, Ok(None));
    assert_eq!(local.holds("prog/p/t1"), Some(true));
    assert_eq!(local.holds("prog/p/t2"), Some(false));
    assert_eq!(local.holds("feature"), Some(false));
    assert!(!local.shared_primary());

    // A programme's records are read once: only a later pass meets this file.
    let unreadable = launches.join("aa03.launch.json");
    std::fs::write(&unreadable, "not json").expect("record");
    assert_eq!(local.holds("prog/p/t3"), Some(false));
    assert_eq!(hold(&said, &dir, Ok(None)).holds("prog/p/t3"), None);
    std::fs::remove_file(&unreadable).expect("remove");

    // The ticket came back here: its new session's branch is free again.
    record::write(&launches, &launch("aa02", 200)).expect("record");
    assert_eq!(hold(&said, &dir, Ok(None)).holds("prog/p/t1"), Some(false));
}

#[test]
fn an_unopened_primary_leaves_every_prog_branch_unknown_and_unrebased() {
    let dir = greenlift_core::test_support::short_temp_dir("stranded-unread");
    let said = RefCell::default();
    let unread = hold(&said, &dir, Err("no route".into()));
    assert_eq!(unread.holds("prog/p/t1"), None);
    assert_eq!(unread.holds("feature"), Some(false));
    assert!(unread.shared_primary());
}

#[test]
fn a_row_another_node_launched_holds_the_branch() {
    use greenlift::shared_state::fake::FakeState;
    use greenlift::shared_state::{
        FleetRecord, Launched, Principal, RowState, TicketAnswer, TicketRequest,
    };
    let dir = greenlift_core::test_support::short_temp_dir("stranded-taken");
    let fake = Arc::new(FakeState::new());
    let TicketAnswer::Granted(lease) = fake
        .claim_ticket(&TicketRequest {
            repo_key: "owner:alpha".into(),
            slug: "p".into(),
            id: "t1".into(),
            holder: Principal::operator("peer"),
            contest: greenlift_programme::programme::claim::Contest::Refuse,
        })
        .expect("claim")
    else {
        panic!("granted");
    };
    let record = FleetRecord {
        node: "homelab".into(),
        session: Some("peer".into()),
        launched: Launched::Tick,
        state: RowState::Running,
        report: None,
        attempts: 0,
        cluster_failed_on: None,
    };
    fake.write_fleet_row(&lease, &record).expect("write");
    let state: Arc<dyn SharedState> = fake;
    let said = RefCell::default();
    let shared = hold(
        &said,
        &dir,
        Ok(Some(Primary {
            state,
            node: "mac".into(),
            repo_key: Some("owner:alpha".into()),
        })),
    );
    assert_eq!(shared.holds("prog/p/t1"), Some(true));
    assert_eq!(shared.holds("prog/p/t2"), Some(false));
    assert!(shared.shared_primary());
}

#[test]
fn every_line_of_a_pulls_note_keeps_the_head() {
    assert_eq!(
        pulls_note_lines("widget", "pulls cache /state/first\nsecond\r\nthird"),
        [
            "greenlift: stranded: widget: pulls cache /state/first",
            "greenlift: stranded: widget: second",
            "greenlift: stranded: widget: third"
        ]
    );
}

#[test]
fn a_cause_line_is_one_line_whatever_its_names_hold() {
    let odd = "al\npha\r\u{1b}";
    let shown = "al\\npha\\r\\u{1b}";
    let cause = ForgeError::Interrupted;
    assert_eq!(
        said_line(&cause_line(odd, odd, &cause)),
        format!("greenlift: stranded: {shown} {shown}: {cause}")
    );
}

#[test]
fn lines_that_print_alike_are_told_apart() {
    let dir = greenlift_core::test_support::short_temp_dir("stranded-alike");
    let said = RefCell::default();
    let once = hold(&said, &dir, Ok(None));
    for line in ["a\nb", "a\\nb", "a\nb"] {
        once.say_once(line.to_string());
    }
    assert_eq!(lines(&said), ["a\nb", "a\\nb"]);
}

/// A scratch directory with an empty repository at `repo` in it.
#[cfg(unix)]
fn scratch_repo(name: &str) -> (greenlift_core::test_support::TempDir, std::path::PathBuf) {
    let scratch = greenlift_core::test_support::short_temp_dir(name);
    let repo = scratch.join("repo");
    std::fs::create_dir_all(&repo).expect("dir");
    let out = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .output()
        .expect("git");
    assert!(out.status.success(), "git init");
    (scratch, repo)
}

/// A lock from before the fetch.
#[cfg(unix)]
fn old_lock(path: &std::path::Path) {
    let old = std::fs::File::create(path).expect("old lock");
    old.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .expect("backdated");
}

/// `fetch_board` of `program` in `repo`, under `effects`.
#[cfg(unix)]
fn fetch_in(
    repo: &std::path::Path,
    effects: Effects,
    program: &std::path::Path,
) -> Result<(), CommandError> {
    fetch_board(
        &Context {
            effects,
            ..context()
        },
        &Selected {
            dir: repo.to_path_buf(),
            ..selected()
        },
        (
            Box::leak(program.display().to_string().into_boxed_str()),
            &["fetch"],
        ),
        Duration::from_secs(3),
    )
}

/// Runs a board fetch that takes `locks` and ignores SIGTERM: only the wall's
/// kill ends it.
#[cfg(unix)]
fn fetch_past_its_wall(
    scratch: &std::path::Path,
    repo: &std::path::Path,
    effects: Effects,
    locks: &[&std::path::Path],
) {
    use std::os::unix::fs::PermissionsExt;
    // The command is a stub, passed by path.
    let bin = scratch.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let stub = bin.join("git");
    let take: String = locks
        .iter()
        .map(|lock| format!("touch '{}'\n", lock.display()))
        .collect();
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\nset -e\n{take}echo taken > '{}'\ntrap '' TERM\nwhile :; do sleep 1; done\n",
            scratch.join("taken").display()
        ),
    )
    .expect("stub");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let started = std::time::Instant::now();
    let error = fetch_in(repo, effects, &stub).expect_err("it hangs");
    assert!(matches!(error.end, CommandEnd::NotRun(_)), "{error}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(scratch.join("taken").exists(), "the stub ran to its wait");
}

#[cfg(unix)]
#[test]
fn a_fetch_past_its_wall_leaves_no_ref_lock() {
    let (scratch, repo) = scratch_repo("board-fetch-wall");
    let locks = repo.join(".git/refs/remotes/origin");
    std::fs::create_dir_all(&locks).expect("refs");
    // A lock from before the fetch is not the fetch's: it stays.
    old_lock(&locks.join("old.lock"));
    fetch_past_its_wall(
        &scratch,
        &repo,
        Effects::DryRun,
        &[&locks.join("chore.lock")],
    );
    assert!(!locks.join("chore.lock").exists());
    assert!(locks.join("old.lock").exists());
}

#[cfg(unix)]
#[test]
fn a_fetch_past_its_wall_leaves_no_reftable_lock() {
    let (scratch, repo) = scratch_repo("board-fetch-reftable");
    let reftable = repo.join(".git/reftable");
    std::fs::create_dir_all(&reftable).expect("reftable");
    old_lock(&reftable.join("old.lock"));
    let lock = reftable.join("tables.list.lock");
    fetch_past_its_wall(&scratch, &repo, Effects::DryRun, &[&lock]);
    assert!(!lock.exists());
    assert!(reftable.join("old.lock").exists());
}

#[cfg(unix)]
#[test]
fn a_fetch_past_its_wall_leaves_no_shallow_lock() {
    let (scratch, repo) = scratch_repo("board-fetch-shallow");
    let lock = repo.join(".git/shallow.lock");
    fetch_past_its_wall(&scratch, &repo, Effects::DryRun, &[&lock]);
    assert!(!lock.exists());
}

#[cfg(unix)]
#[test]
fn a_shallow_lock_from_before_the_fetch_stays() {
    let (scratch, repo) = scratch_repo("board-fetch-old-shallow");
    let lock = repo.join(".git/shallow.lock");
    old_lock(&lock);
    fetch_past_its_wall(&scratch, &repo, Effects::DryRun, &[]);
    assert!(lock.exists());
}

/// Runs a stopped fetch under `effects` that took both packed-refs files: which
/// of them stay.
#[cfg(unix)]
fn packed_refs_files_that_stay(name: &str, effects: Effects) -> [bool; 2] {
    let (scratch, repo) = scratch_repo(name);
    let files = ["packed-refs.lock", "packed-refs.new"].map(|file| repo.join(".git").join(file));
    fetch_past_its_wall(&scratch, &repo, effects, &[&files[0], &files[1]]);
    files.map(|file| file.exists())
}

#[cfg(unix)]
#[test]
fn a_pruning_fetch_past_its_wall_leaves_no_packed_refs_file() {
    let stay = packed_refs_files_that_stay("board-fetch-packed", Effects::Write);
    assert_eq!(stay, [false, false]);
}

#[cfg(unix)]
#[test]
fn a_dry_run_fetch_past_its_wall_leaves_the_packed_refs_files() {
    let stay = packed_refs_files_that_stay("board-fetch-packed-dry", Effects::DryRun);
    assert_eq!(stay, [true, true]);
}

#[cfg(unix)]
#[test]
fn a_fetch_that_cannot_be_spawned_sweeps_nothing() {
    let (scratch, repo) = scratch_repo("board-fetch-unstarted");
    let git_dir = repo.join(".git");
    std::fs::create_dir_all(git_dir.join("refs/remotes/origin")).expect("refs");
    let locks = [
        "refs/remotes/origin/chore.lock",
        "packed-refs.lock",
        "shallow.lock",
    ]
    .map(|lock| git_dir.join(lock));
    for lock in &locks {
        std::fs::write(lock, "").expect("lock");
    }
    let error =
        fetch_in(&repo, Effects::Write, &scratch.join("no-such-git")).expect_err("nothing to run");
    assert!(matches!(error.end, CommandEnd::Unstarted(_)), "{error}");
    for lock in &locks {
        assert!(lock.exists(), "{}", lock.display());
    }
}
