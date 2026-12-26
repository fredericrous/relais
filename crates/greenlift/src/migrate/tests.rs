use super::*;
use greenlift_programme::programme::orchestrator::{self, Source, Stop};
use std::process::Command;

#[derive(Default)]
struct Lines {
    out: Vec<String>,
    err: Vec<String>,
}

impl Sink for Lines {
    fn out(&mut self, line: &str) {
        self.out.push(line.to_string());
    }
    fn err(&mut self, line: &str) {
        self.err.push(line.to_string());
    }
}

/// A scratch home holding what relais 0.125.0 leaves on a machine: its
/// config and state directories (a ledger, a stopped orchestrator), a
/// checkout with run refs, and its launchd plist. `launchctl` is a stub
/// that records its arguments.
struct World {
    _dir: greenlift_core::test_support::TempDir,
    home: PathBuf,
    repo: PathBuf,
    layout: Layout,
    calls: PathBuf,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        // The machine's global hooks (a commit-message gate) are not this test's.
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@x")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@x")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn world() -> World {
    let dir = greenlift_core::test_support::temp_dir("migrate");
    let home = dir.join("home");
    let mut layout = Layout::under(&home);
    std::fs::create_dir_all(&layout.old_config).expect("config");
    std::fs::write(layout.old_config.join("machine.toml"), "[trust]\n").expect("machine.toml");
    std::fs::create_dir_all(&layout.old_state).expect("state");
    greenlift_ledger::Ledger::open(&layout.old_state.join(greenlift_core::paths::LEDGER_FILE))
        .expect("ledger");
    orchestrator::write_stop(
        &layout.old_state,
        &Stop {
            source: Source::Person,
            reason: "the machine switches to greenlift".into(),
            at: "2026-12-26T00:00:00Z".into(),
            day: "2026-12-26".into(),
            spend_micros: None,
            ceiling_micros: None,
        },
    )
    .expect("stop");
    std::fs::create_dir_all(layout.old_state.join("runs/run-1")).expect("runs");
    std::fs::write(layout.old_state.join("runs/run-1/receipt.json"), "{}").expect("receipt");
    std::fs::write(layout.old_state.join(steps::OLD_SOCKET), "").expect("stale socket");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(
        &repo,
        &["update-ref", "refs/relais/candidates/run-1/final", &head],
    );
    git(&repo, &["update-ref", "refs/relais/starts/run-1", &head]);
    std::fs::create_dir_all(layout.plist.parent().expect("agents")).expect("agents");
    std::fs::write(&layout.plist, "<plist/>").expect("plist");
    let calls = dir.join("launchctl.calls");
    let stub = dir.join("launchctl");
    std::fs::write(
        &stub,
        format!("#!/bin/sh\necho \"$@\" >> '{}'\n", calls.display()),
    )
    .expect("stub");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    greenlift_core::test_support::prime_script(&stub);
    layout.launchctl = stub;
    layout.domain = "gui/501".into();
    World {
        _dir: dir,
        home,
        repo,
        layout,
        calls,
    }
}

fn no_env(_: &str) -> Option<OsString> {
    None
}

impl World {
    fn run(&self, request: Request) -> (Ended, Lines) {
        let mut lines = Lines::default();
        let ended = run(
            &self.layout,
            &Request {
                repos: vec![self.repo.clone()],
                ..request
            },
            &no_env,
            &mut lines,
        );
        (ended, lines)
    }

    fn refs(&self, prefix: &str) -> String {
        git(&self.repo, &["for-each-ref", "--format=%(refname)", prefix])
    }
}

#[test]
fn a_dry_run_lists_every_step_and_moves_nothing() {
    let w = world();
    let (ended, lines) = w.run(Request {
        dry_run: true,
        ..Request::default()
    });
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    let names: Vec<&str> = lines
        .out
        .iter()
        .filter_map(|line| line.strip_prefix("would move ")?.split(':').next())
        .collect();
    assert_eq!(
        names,
        ["config-dir", "state-dir", "socket", "refs", "launchd"]
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
    assert!(!w.layout.new_state.exists());
    assert!(!w.layout.journal.exists());
    assert_eq!(w.refs("refs/greenlift/"), "");
}

#[test]
fn migrate_moves_everything_and_revert_puts_it_back() {
    let w = world();
    assert!(
        not_ready(&w.layout).is_some_and(|why| why.contains("relais state not migrated")),
        "doctor names an unmigrated machine"
    );
    let (ended, lines) = w.run(Request::default());
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);

    // The directories moved, each with a symlink at the old path.
    assert!(steps::is_symlink(&w.layout.old_config) && steps::is_real_dir(&w.layout.new_config));
    assert!(steps::is_symlink(&w.layout.old_state) && steps::is_real_dir(&w.layout.new_state));
    assert_eq!(
        std::fs::read_to_string(w.layout.new_config.join("machine.toml")).expect("moved"),
        "[trust]\n"
    );
    assert!(w.layout.new_state.join("runs/run-1/receipt.json").is_file());
    assert!(!w.layout.new_state.join(steps::OLD_SOCKET).exists());
    // The refs moved, and only them.
    assert_eq!(w.refs("refs/relais/"), "");
    assert_eq!(
        w.refs("refs/greenlift/"),
        "refs/greenlift/candidates/run-1/final\nrefs/greenlift/starts/run-1"
    );
    // The job was booted out and its plist set aside.
    assert!(!w.layout.plist.exists() && w.layout.saved_plist.is_file());
    assert!(std::fs::read_to_string(&w.calls)
        .expect("calls")
        .contains("bootout gui/501/relais.programme-watch"));
    assert!(lines
        .out
        .last()
        .expect("after")
        .starts_with("not done by migrate"));

    // A second migrate has nothing to move.
    let (again, lines) = w.run(Request::default());
    assert_eq!(again, Ended::Done, "{:?}", lines.err);
    assert_eq!(lines.out, ["nothing to move"]);
    assert_eq!(not_ready(&w.layout), None);

    // The revert restores the relais layout.
    let (reverted, lines) = w.run(Request {
        revert: Some(Vec::new()),
        ..Request::default()
    });
    assert_eq!(reverted, Ended::Done, "{:?}", lines.err);
    assert!(steps::is_real_dir(&w.layout.old_config) && !w.layout.new_config.exists());
    assert!(steps::is_real_dir(&w.layout.old_state) && !w.layout.new_state.exists());
    assert!(w.layout.old_state.join("runs/run-1/receipt.json").is_file());
    assert_eq!(
        w.refs("refs/relais/"),
        "refs/relais/candidates/run-1/final\nrefs/relais/starts/run-1"
    );
    assert_eq!(w.refs("refs/greenlift/"), "");
    assert!(w.layout.plist.is_file() && !w.layout.saved_plist.exists());
    assert!(std::fs::read_to_string(&w.calls)
        .expect("calls")
        .contains("bootstrap gui/501"));
    assert!(!w.layout.journal.exists());
    assert!(lines
        .out
        .iter()
        .any(|line| line.contains("a stale socket holds nothing")));
}

#[test]
fn a_named_revert_undoes_only_that_step() {
    let w = world();
    assert_eq!(w.run(Request::default()).0, Ended::Done);
    let refs = Step::Refs(w.repo.clone()).name();
    let (ended, lines) = w.run(Request {
        revert: Some(vec![refs]),
        ..Request::default()
    });
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(w.refs("refs/greenlift/"), "");
    assert!(
        steps::is_symlink(&w.layout.old_state),
        "the state directory stays moved"
    );
}

#[test]
fn an_unknown_step_is_a_usage_error_naming_the_recorded_ones() {
    let w = world();
    assert_eq!(w.run(Request::default()).0, Ended::Done);
    let (ended, lines) = w.run(Request {
        revert: Some(vec!["nope".into()]),
        ..Request::default()
    });
    assert_eq!(ended, Ended::Usage);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("recorded steps: config-dir")),
        "{:?}",
        lines.err
    );
}

#[test]
fn a_running_orchestrator_is_refused_and_nothing_moves() {
    let w = world();
    orchestrator::remove_stop(&w.layout.old_state).expect("start");
    let (ended, lines) = w.run(Request::default());
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("`relais orchestrator stop`")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state) && !w.layout.new_state.exists());
    assert!(!w.layout.journal.exists());
}

#[test]
fn a_greenlift_directory_already_holding_files_is_refused() {
    let w = world();
    std::fs::create_dir_all(&w.layout.new_state).expect("dir");
    std::fs::write(w.layout.new_state.join("hook_journal.jsonl"), "").expect("file");
    let (ended, lines) = w.run(Request::default());
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("move") && line.contains("aside")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
}

#[test]
fn a_relocating_variable_is_refused() {
    let w = world();
    let mut lines = Lines::default();
    let env = |name: &str| (name == "GREENLIFT_STATE_DIR").then(|| OsString::from("/tmp/x"));
    let ended = run(&w.layout, &Request::default(), &env, &mut lines);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines.err[0].contains("unset GREENLIFT_STATE_DIR"),
        "{:?}",
        lines.err
    );
}

#[test]
fn an_inplace_marker_is_refused() {
    let w = world();
    let markers = w.repo.join(".git/relais-inplace");
    std::fs::create_dir_all(&markers).expect("dir");
    std::fs::write(markers.join("run-9.json"), "{}").expect("marker");
    let (ended, lines) = w.run(Request::default());
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("in-place run's marker")),
        "{:?}",
        lines.err
    );
}

#[test]
fn a_migrate_stopped_between_the_rename_and_the_symlink_is_finished() {
    let w = world();
    // What a kill after `rename` and before `symlink` leaves.
    std::fs::rename(&w.layout.old_state, &w.layout.new_state).expect("rename");
    let mut journal = Journal::default();
    journal.set("config-dir", EntryState::Done, None);
    journal.set("state-dir", EntryState::Intended, None);
    steps::move_dir(&w.layout.old_config, &w.layout.new_config).expect("config moved");
    journal.save(&w.layout.journal).expect("journal");
    assert!(not_ready(&w.layout).is_some_and(|why| why.contains("unfinished at state-dir")));

    let (ended, lines) = w.run(Request::default());
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(steps::is_symlink(&w.layout.old_state) && steps::is_real_dir(&w.layout.new_state));
    assert_eq!(not_ready(&w.layout), None);
    assert!(w.home.join(".local/state/greenlift-migrate.json").is_file());
}

#[test]
fn a_ledger_checkout_that_is_gone_is_skipped_with_a_line() {
    let w = world();
    let mut lines = Lines::default();
    let gone = w.home.join("gone");
    let found = checkouts(None, &[], &mut lines, &mut Vec::new());
    assert!(found.is_empty());
    let mut refusals = Vec::new();
    let found = checkouts(None, &[gone.clone()], &mut lines, &mut refusals);
    assert!(found.is_empty());
    assert!(refusals[0].cause.contains("does not exist"), "{refusals:?}");
    // Two paths into one checkout are one.
    let found = checkouts(
        None,
        &[w.repo.clone(), w.repo.join(".")],
        &mut lines,
        &mut Vec::new(),
    );
    assert_eq!(found, [w.repo.clone()]);
}
