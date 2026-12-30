use super::plan::checkouts;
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
/// config and state directories (a ledger, a stopped orchestrator, a stale
/// socket), a checkout with run refs, and its launchd plist with the job
/// loaded. `launchctl` is a stub that records its arguments and keeps the
/// job's loaded state in a file: `print` succeeds while it exists.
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
        // The machine's git config is not this test's to read.
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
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
            shared: false,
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
    let repo = repo.canonicalize().expect("canonical");
    std::fs::create_dir_all(layout.plist.parent().expect("agents")).expect("agents");
    std::fs::write(&layout.plist, "<plist/>").expect("plist");
    let calls = dir.join("launchctl.calls");
    let loaded = dir.join("launchctl.loaded");
    std::fs::write(&loaded, "").expect("loaded");
    let stub = dir.join("launchctl");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{calls}'\ncase \"$1\" in\n  print) [ -f '{loaded}' ] ;;\n  bootout) rm -f '{loaded}' ;;\n  bootstrap) : > '{loaded}' ;;\nesac\n",
            calls = calls.display(),
            loaded = loaded.display()
        ),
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

fn has_line(layout: &Layout, part: &str) -> bool {
    not_ready(layout).iter().any(|line| line.contains(part))
}

fn no_env(_: &str) -> Option<OsString> {
    None
}

impl World {
    fn run(&self, request: Request) -> (Ended, Lines) {
        let mut lines = Lines::default();
        let ended = run(&self.layout, &request, &no_env, &mut lines);
        (ended, lines)
    }

    fn migrate(&self, mode: Mode) -> (Ended, Lines) {
        self.run(Request {
            mode,
            action: Action::Migrate {
                repos: vec![self.repo.clone()],
            },
        })
    }

    fn revert(&self, steps: &[String], mode: Mode) -> (Ended, Lines) {
        self.run(Request {
            mode,
            action: Action::Revert {
                steps: steps.to_vec(),
            },
        })
    }

    fn refs(&self, prefix: &str) -> String {
        git(&self.repo, &["for-each-ref", "--format=%(refname)", prefix])
    }

    /// The refs step's name: it is keyed by the checkout's git common
    /// directory, which every worktree of it shares.
    fn refs_step(&self) -> String {
        Step::Refs(steps::common_dir(&self.repo).expect("common dir")).name()
    }
}

#[test]
fn a_dry_run_lists_every_step_and_moves_nothing() {
    let w = world();
    let (ended, lines) = w.migrate(Mode::DryRun);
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
        has_line(&w.layout, "relais state not migrated"),
        "doctor names an unmigrated machine"
    );
    let (ended, lines) = w.migrate(Mode::Apply);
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
        .iter()
        .any(|line| line == "next, not done by migrate:"));

    // A second migrate has nothing to move.
    let (again, lines) = w.migrate(Mode::Apply);
    assert_eq!(again, Ended::Done, "{:?}", lines.err);
    assert_eq!(lines.out, ["nothing to move"]);
    assert!(not_ready(&w.layout).is_empty());

    // The revert dry run says what it would undo, in the revert's terms.
    let (dry, lines) = w.revert(&[], Mode::DryRun);
    assert_eq!(dry, Ended::Done, "{:?}", lines.err);
    assert!(lines
        .out
        .iter()
        .any(|line| line.starts_with("would revert launchd:") && line.contains("bootstrapped")));
    assert!(lines
        .err
        .iter()
        .any(|line| line.contains("safe only before greenlift's first run")));
    assert!(
        steps::is_symlink(&w.layout.old_state),
        "a dry run moves nothing"
    );

    // The revert restores the relais layout.
    let (reverted, lines) = w.revert(&[], Mode::Apply);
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
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    let (ended, lines) = w.revert(&[w.refs_step()], Mode::Apply);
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
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    let (ended, lines) = w.revert(&["nope".into()], Mode::Apply);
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
fn a_journal_naming_an_unknown_step_is_unreadable_not_a_panic() {
    let w = world();
    std::fs::create_dir_all(w.layout.journal.parent().expect("parent")).expect("dir");
    std::fs::write(
        &w.layout.journal,
        r#"{"entries":[{"step":"teleport","state":"done"}]}"#,
    )
    .expect("journal");
    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::StepFailed);
    assert!(
        lines.err[0].contains("unknown step `teleport`"),
        "{:?}",
        lines.err
    );
    assert!(has_line(&w.layout, "cannot be read"));
}

#[test]
fn a_running_orchestrator_is_refused_and_nothing_moves() {
    let w = world();
    orchestrator::remove_stop(&w.layout.old_state).expect("start");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("greenlift orchestrator stop")
                && line.contains("GREENLIFT_STATE_DIR=")),
        "{:?}",
        lines.err
    );
    assert!(
        lines.out.is_empty(),
        "a refused run prints no plan on stdout"
    );
    assert!(steps::is_real_dir(&w.layout.old_state) && !w.layout.new_state.exists());
    assert!(!w.layout.journal.exists());
}

#[test]
fn a_greenlift_directory_already_holding_files_is_refused() {
    let w = world();
    std::fs::create_dir_all(&w.layout.new_state).expect("dir");
    std::fs::write(w.layout.new_state.join("hook_journal.jsonl"), "").expect("file");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines.err.iter().any(|line| line.contains("move it aside")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
    assert!(has_line(&w.layout, "move that aside first"));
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
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("in-place run's marker")),
        "{:?}",
        lines.err
    );
    // The remedy works with any binary: a hand step, not a `resume` that the
    // greenlift binary would not apply to `relais-inplace/`.
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("delete") && line.contains("run-9.json")),
        "{:?}",
        lines.err
    );
}

#[test]
fn refs_that_differ_under_both_prefixes_are_refused() {
    let w = world();
    git(&w.repo, &["commit", "-q", "--allow-empty", "-m", "other"]);
    let other = git(&w.repo, &["rev-parse", "HEAD"]);
    git(
        &w.repo,
        &["update-ref", "refs/greenlift/starts/run-1", &other],
    );
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines.err.iter().any(|line| line.contains("differ in")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
}

#[test]
fn a_ref_already_under_both_prefixes_at_one_commit_moves() {
    let w = world();
    let head = git(&w.repo, &["rev-parse", "refs/relais/starts/run-1"]);
    git(
        &w.repo,
        &["update-ref", "refs/greenlift/starts/run-1", &head],
    );
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(w.refs("refs/relais/"), "");
    assert_eq!(
        w.refs("refs/greenlift/"),
        "refs/greenlift/candidates/run-1/final\nrefs/greenlift/starts/run-1"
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
    assert!(has_line(&w.layout, "unfinished at state-dir"));

    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(steps::is_symlink(&w.layout.old_state) && steps::is_real_dir(&w.layout.new_state));
    assert!(not_ready(&w.layout).is_empty());
    assert!(w.home.join(".local/state/greenlift-migrate.json").is_file());
}

/// A kill after the ref transaction and before the journal's `Done`: the
/// intent already holds every name, so a revert still moves them back.
#[test]
fn a_migrate_stopped_after_the_ref_transaction_still_reverts_the_refs() {
    let w = world();
    let refs = w.refs_step();
    let names = steps::old_ref_names(&w.repo).expect("names");
    let mut journal = Journal::default();
    journal.set(&refs, EntryState::Intended, Some(names.clone()));
    journal.save(&w.layout.journal).expect("journal");
    steps::migrate_refs(&w.repo, &names).expect("moved");
    assert_eq!(w.refs("refs/relais/"), "");

    // The rerun finishes the step without losing the names.
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    let (reverted, lines) = w.revert(&[refs], Mode::Apply);
    assert_eq!(reverted, Ended::Done, "{:?}", lines.err);
    assert_eq!(
        w.refs("refs/relais/"),
        "refs/relais/candidates/run-1/final\nrefs/relais/starts/run-1"
    );
}

/// A ledger names checkouts by absolute path; one removed since is skipped
/// with a line, and two paths into one checkout are one.
#[test]
fn a_ledger_checkout_that_is_gone_is_skipped_and_one_checkout_is_counted_once() {
    let w = world();
    let mut lines = Lines::default();
    let gone = w.home.join("gone");
    let (found, refusals) = checkouts(
        &w.layout.old_state.join(greenlift_core::paths::LEDGER_FILE),
        &[gone, w.repo.clone(), w.repo.join(".")],
        &mut lines,
    );
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!(found, [steps::common_dir(&w.repo).expect("common dir")]);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("no longer exists")),
        "{:?}",
        lines.err
    );
}

#[test]
fn a_missing_repo_argument_is_refused() {
    let w = world();
    let (ended, lines) = w.run(Request {
        mode: Mode::Apply,
        action: Action::Migrate {
            repos: vec![w.home.join("nowhere")],
        },
    });
    assert_eq!(ended, Ended::Refused);
    assert!(lines.err[0].contains("--repo"), "{:?}", lines.err);
}

/// Once the machine is migrated, greenlift's own orchestrator runs on the
/// moved state: a second migrate has nothing to move and does not read
/// that as relais at work.
#[test]
fn a_second_migrate_beside_a_running_greenlift_has_nothing_to_move() {
    let w = world();
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    orchestrator::remove_stop(&w.layout.new_state).expect("greenlift orchestrator start");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(lines.out, ["nothing to move"]);
}

/// A migrate stopped after the state directory moved still finds relais at
/// work through the symlink, and refuses.
#[test]
fn a_resumed_migrate_checks_the_moved_state_for_live_work() {
    let w = world();
    std::fs::rename(&w.layout.old_state, &w.layout.new_state).expect("rename");
    let mut journal = Journal::default();
    journal.set("state-dir", EntryState::Intended, None);
    journal.save(&w.layout.journal).expect("journal");
    orchestrator::remove_stop(&w.layout.new_state).expect("relais started again");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("greenlift orchestrator stop")
                && line.contains("GREENLIFT_STATE_DIR=")),
        "{:?}",
        lines.err
    );
}

/// A journalled refs step whose checkout was deleted since is forgotten by
/// a migrate and skipped by a revert, never left unfinished for ever.
#[test]
fn a_journalled_checkout_that_vanished_is_forgotten() {
    let w = world();
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    let gone = Step::Refs(w.home.join("gone")).name();
    let mut journal = Journal::load(&w.layout.journal).expect("journal");
    journal.set(
        &gone,
        EntryState::Intended,
        Some(vec!["starts/run-1".into()]),
    );
    journal.save(&w.layout.journal).expect("save");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(
        lines.err.iter().any(|line| line.contains("forgot refs:")),
        "{:?}",
        lines.err
    );
    assert!(not_ready(&w.layout).is_empty());

    let mut journal = Journal::load(&w.layout.journal).expect("journal");
    journal.set(&gone, EntryState::Done, Some(vec!["starts/run-1".into()]));
    journal.save(&w.layout.journal).expect("save");
    let (reverted, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(reverted, Ended::Done, "{:?}", lines.err);
    assert!(
        lines.err.iter().any(|line| line.contains("skipped refs:")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
}

/// A `launchctl` that cannot run is an error, never a "not loaded": the
/// plist stays and the step fails, to be finished by a rerun.
#[test]
fn a_launchctl_that_cannot_run_fails_the_launchd_step() {
    let mut w = world();
    w.layout.launchctl = w.home.join("no-such-launchctl");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::StepFailed, "{:?}", lines.out);
    assert!(
        lines.err.iter().any(|line| line.contains("launchd failed")),
        "{:?}",
        lines.err
    );
    assert!(
        w.layout.plist.is_file(),
        "the plist stays while the job may run"
    );
    assert!(has_line(&w.layout, "unfinished at launchd"));
}

#[test]
fn a_step_name_is_quoted_only_when_the_shell_needs_it() {
    assert_eq!(shell_word("refs:/tmp/repo"), "refs:/tmp/repo");
    assert_eq!(shell_word("refs:/tmp/my repo"), "'refs:/tmp/my repo'");
    assert_eq!(shell_word("refs:/tmp/it's"), "'refs:/tmp/it'\\''s'");
}

/// A linked worktree the ledger named is removed after the migration: its
/// refs live in the checkout's common directory, so the revert still finds
/// and moves them back.
#[test]
fn refs_moved_through_a_removed_worktree_still_revert() {
    let w = world();
    let linked = w.home.join("linked");
    git(
        &w.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &linked.to_string_lossy(),
        ],
    );
    let (ended, lines) = w.run(Request {
        mode: Mode::Apply,
        action: Action::Migrate {
            repos: vec![linked.clone()],
        },
    });
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(w.refs("refs/relais/"), "");
    git(
        &w.repo,
        &["worktree", "remove", "--force", &linked.to_string_lossy()],
    );
    let (reverted, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(reverted, Ended::Done, "{:?}", lines.err);
    assert_eq!(
        w.refs("refs/relais/"),
        "refs/relais/candidates/run-1/final\nrefs/relais/starts/run-1"
    );
}

mod greenbelay;

/// What a greenlift binary built from the tree leaves in its state
/// directory when it runs before the migration: a drive pass's empty
/// locks, and a ledger `doctor` opened, holding only its schema.
fn stray_state(w: &World) -> PathBuf {
    let new = w.layout.new_state.clone();
    std::fs::create_dir_all(new.join("drive")).expect("drive");
    std::fs::write(new.join("drive/0a380a6b1639-follow-ups.lock"), "").expect("lock");
    greenlift_ledger::Ledger::open(&new.join(greenlift_core::paths::LEDGER_FILE)).expect("ledger");
    new
}

fn aside_of(w: &World, suffix: &str) -> PathBuf {
    let mut name = w.layout.new_state.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

#[test]
fn a_stray_greenlift_state_is_set_aside_and_relais_state_moves() {
    let w = world();
    stray_state(&w);
    let aside = aside_of(&w, ".before-migrate");
    assert!(!has_line(&w.layout, "move that aside first"));

    let (ended, lines) = w.migrate(Mode::DryRun);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(
        lines
            .out
            .iter()
            .any(|line| line.starts_with("would set aside ")
                && line.contains(&aside.display().to_string())),
        "{:?}",
        lines.out
    );
    assert!(!aside.exists());

    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(
        lines
            .out
            .iter()
            .any(|line| line.starts_with("set aside ")
                && line.contains(&aside.display().to_string())),
        "{:?}",
        lines.out
    );
    assert!(aside.join("drive/0a380a6b1639-follow-ups.lock").is_file());
    assert!(steps::is_symlink(&w.layout.old_state));
    assert!(w.layout.new_state.join("runs/run-1/receipt.json").is_file());

    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(steps::is_real_dir(&w.layout.old_state));
    assert!(aside.join("drive").is_dir(), "the aside is left as it is");
}

#[test]
fn a_taken_aside_name_is_numbered() {
    let w = world();
    stray_state(&w);
    std::fs::create_dir_all(aside_of(&w, ".before-migrate")).expect("taken");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(aside_of(&w, ".before-migrate-2").join("drive").is_dir());
}

#[test]
fn a_greenlift_state_holding_more_than_a_stray_run_is_refused() {
    for spoil in ["lock bytes", "a run row"] {
        let w = world();
        let new = stray_state(&w);
        match spoil {
            "lock bytes" => {
                std::fs::write(new.join("drive/0a380a6b1639-follow-ups.lock"), "42").expect("pid")
            }
            _ => {
                let ledger =
                    rusqlite::Connection::open(new.join(greenlift_core::paths::LEDGER_FILE))
                        .expect("ledger");
                // Any table but the schema's counts: a bare row in one of them.
                ledger
                    .execute_batch("CREATE TABLE kept (x); INSERT INTO kept VALUES (1);")
                    .expect("row");
            }
        }
        let (ended, lines) = w.migrate(Mode::Apply);
        assert_eq!(ended, Ended::Refused, "{spoil}");
        assert!(
            lines.err.iter().any(|line| line.contains("move it aside")),
            "{spoil}: {:?}",
            lines.err
        );
        assert!(steps::is_real_dir(&w.layout.old_state), "{spoil}");
        assert!(!aside_of(&w, ".before-migrate").exists(), "{spoil}");
    }
}

#[test]
fn a_held_drive_lock_waits_for_its_run() {
    let w = world();
    let new = stray_state(&w);
    let lock = new.join("drive/0a380a6b1639-follow-ups.lock");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock")
        .expect("free");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("a greenlift run still holds") && !line.contains("remove")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
    assert!(!aside_of(&w, ".before-migrate").exists());
}

/// A stop after the set-aside and before the journal: the next migrate
/// finds an ordinary machine. A stray state made again after the step was
/// journalled is set aside on the rerun too.
#[test]
fn a_rerun_after_a_stop_around_the_set_aside_migrates() {
    let w = world();
    let new = stray_state(&w);
    std::fs::rename(&new, aside_of(&w, ".before-migrate")).expect("set aside");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);

    let w = world();
    stray_state(&w);
    let mut journal = Journal::default();
    journal.set("state-dir", EntryState::Intended, None);
    journal.save(&w.layout.journal).expect("journal");
    assert!(!has_line(&w.layout, "an old name is back"));
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(aside_of(&w, ".before-migrate").join("drive").is_dir());
    assert!(steps::is_symlink(&w.layout.old_state));
}

#[test]
fn a_held_lock_is_reported_by_doctor_as_a_wait_not_a_move() {
    let w = world();
    let new = stray_state(&w);
    let lock = new.join("drive/0a380a6b1639-follow-ups.lock");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock")
        .expect("free");
    assert!(has_line(&w.layout, "a greenlift run still holds"));
    assert!(!has_line(&w.layout, "move that aside first"));
}

#[test]
fn a_rollback_journal_beside_the_ledger_is_still_scratch() {
    let w = world();
    let new = stray_state(&w);
    std::fs::write(new.join("ledger.sqlite-journal"), "").expect("journal");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
}

/// A refused tick under launchd leaves `watch/launchd.err`; an empty
/// `watch/` is as much scratch.
#[test]
fn a_watch_directory_holding_at_most_the_launchd_log_is_set_aside() {
    for log in [None, Some("greenlift: refused: programme tick\n")] {
        let w = world();
        let watch = w.layout.new_state.join("watch");
        std::fs::create_dir_all(&watch).expect("watch");
        if let Some(log) = log {
            std::fs::write(watch.join("launchd.err"), log).expect("log");
        }
        let (ended, lines) = w.migrate(Mode::Apply);
        assert_eq!(ended, Ended::Done, "{log:?}: {:?}", lines.err);
        assert!(aside_of(&w, ".before-migrate").join("watch").is_dir());
        assert!(steps::is_symlink(&w.layout.old_state), "{log:?}");
    }
}

#[test]
fn any_other_watch_entry_is_refused() {
    use std::os::unix::fs::symlink;
    for spoil in [
        "another file",
        "a symlinked watch",
        "a symlinked log",
        "a directory as the log",
    ] {
        let world_under_test = world();
        let new = world_under_test.layout.new_state.clone();
        let watch = new.join("watch");
        std::fs::create_dir_all(&new).expect("new");
        let elsewhere = new.with_file_name("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        std::fs::write(elsewhere.join("launchd.err"), "").expect("target");
        if spoil == "a symlinked watch" {
            symlink(&elsewhere, &watch).expect("link");
        } else {
            std::fs::create_dir(&watch).expect("watch");
        }
        match spoil {
            "another file" => std::fs::write(watch.join("last-tick"), "").expect("beat"),
            "a symlinked log" => {
                symlink(elsewhere.join("launchd.err"), watch.join("launchd.err")).expect("link")
            }
            "a directory as the log" => {
                std::fs::create_dir(watch.join("launchd.err")).expect("dir")
            }
            _ => {}
        }
        let (ended, lines) = world_under_test.migrate(Mode::Apply);
        assert_eq!(ended, Ended::Refused, "{spoil}");
        assert!(
            lines.err.iter().any(|line| line.contains("move it aside")),
            "{spoil}: {:?}",
            lines.err
        );
        assert!(
            steps::is_real_dir(&world_under_test.layout.old_state),
            "{spoil}"
        );
        assert!(
            !aside_of(&world_under_test, ".before-migrate").exists(),
            "{spoil}"
        );
    }
}

/// The recheck before the journal: a run that wrote to the stray state
/// since the plan fails the step with nothing renamed and nothing journalled.
#[test]
fn a_stray_state_spoiled_after_the_plan_fails_before_the_journal() {
    let w = world();
    let new = stray_state(&w);
    std::fs::write(new.join("hook_journal.jsonl"), "").expect("spoil");
    let mut lines = Lines::default();
    let set_aside_outcome = set_aside(
        &w.layout,
        &Step::StateDir,
        "greenlift migrate --repo r",
        &mut lines,
    );
    assert!(set_aside_outcome.is_err());
    assert!(steps::is_real_dir(&new));
    assert!(!aside_of(&w, ".before-migrate").exists());
    assert!(!w.layout.journal.exists());
}

#[test]
fn a_revert_of_an_unfinished_step_beside_a_stray_state_points_to_migrate() {
    let w = world();
    stray_state(&w);
    let mut journal = Journal::default();
    journal.set("state-dir", EntryState::Intended, None);
    journal.save(&w.layout.journal).expect("journal");
    let (ended, lines) = w.revert(&["state-dir".to_string()], Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("run `greenlift migrate` to finish the step")),
        "{:?}",
        lines.err
    );
    assert!(
        !lines
            .err
            .iter()
            .any(|line| line.contains("ln -s") || line.contains("orchestrator stop")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
    assert!(w.layout.new_state.join("drive").is_dir());
}

/// The recheck before the journal names a lock a run took since the plan.
#[test]
fn a_lock_taken_after_the_plan_fails_the_set_aside_naming_it() {
    let w = world();
    let new = stray_state(&w);
    let lock = new.join("drive/0a380a6b1639-follow-ups.lock");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock")
        .expect("free");
    let mut lines = Lines::default();
    let error = set_aside(
        &w.layout,
        &Step::StateDir,
        "greenlift migrate --repo r",
        &mut lines,
    )
    .expect_err("held");
    assert!(
        error.to_string().contains("a greenlift run still holds"),
        "{error}"
    );
    assert!(
        error.to_string().contains("`greenlift migrate --repo r`"),
        "{error}"
    );
    assert!(steps::is_real_dir(&new));
    assert!(!w.layout.journal.exists());
}

#[test]
fn a_revert_beside_a_held_stray_lock_waits_for_its_run() {
    let w = world();
    let new = stray_state(&w);
    let lock = new.join("drive/0a380a6b1639-follow-ups.lock");
    let _held = greenlift_core::procs::LockFile::try_acquire(&lock)
        .expect("lock")
        .expect("free");
    let mut journal = Journal::default();
    journal.set("state-dir", EntryState::Intended, None);
    journal.save(&w.layout.journal).expect("journal");
    let (ended, lines) = w.revert(&["state-dir".to_string()], Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("a greenlift run still holds")
                && line.contains("greenlift migrate --revert")),
        "{:?}",
        lines.err
    );
    assert!(
        !lines
            .err
            .iter()
            .any(|line| line.contains("orchestrator stop")),
        "{:?}",
        lines.err
    );
    assert!(steps::is_real_dir(&w.layout.old_state));
    assert!(new.join("drive").is_dir());
}

#[test]
fn a_revert_stopped_after_its_move_back_beside_a_stray_state_says_to_move_it() {
    let w = world();
    stray_state(&w);
    let mut journal = Journal::default();
    journal.set("state-dir", EntryState::RevertIntended, None);
    journal.save(&w.layout.journal).expect("journal");
    let (ended, lines) = w.revert(&["state-dir".to_string()], Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("aside, then run the revert again")),
        "{:?}",
        lines.err
    );
    assert!(
        !lines.err.iter().any(|line| line.contains("ln -s")),
        "{:?}",
        lines.err
    );
}
