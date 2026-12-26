//! The greenbelay steps: ticket-owner records and `denyAgents` globs, each on
//! the scratch home of [`super::world`].

use super::super::journal::Glob;
use super::*;

const WORKER: &str = "relais:relais-worker-haiku-*";
const NEW_WORKER: &str = "greenlift:greenlift-worker-haiku-*";
const KEY: &str = "greenbelay.Raw-Rule.denyagents";

fn config_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(path, text).expect("config");
}

fn deny(values: &[&str]) -> String {
    let lines: String = values
        .iter()
        .map(|value| format!("\tdenyAgents = \"{value}\"\n"))
        .collect();
    format!("[greenbelay \"Raw-Rule\"]\n{lines}")
}

/// The `denyAgents` values git answers for `file` alone, sorted.
fn values(w: &World, file: &Path) -> Vec<String> {
    let mut values: Vec<String> = globs::read(file, &w.home)
        .expect("readable")
        .into_iter()
        .map(|(_, value)| value)
        .collect();
    values.sort();
    values
}

fn gitconfig(w: &World) -> PathBuf {
    w.home.join(".gitconfig")
}

fn ticket(w: &World) -> PathBuf {
    w.layout.owners.clone()
}

fn record(w: &World, name: &str) -> PathBuf {
    let dir = ticket(w).join(name).join("p");
    std::fs::create_dir_all(&dir).expect("owners");
    let path = dir.join("t.json");
    std::fs::write(&path, format!("{{\"by\":\"{name}\"}}")).expect("record");
    path
}

fn glob_step(file: &Path) -> String {
    Step::DenyAgents(file.to_path_buf()).name()
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).expect("read")
}

/// The command each line quotes after `run `, run as printed.
fn run_printed(w: &World, lines: &[String]) {
    let commands: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.split("run `").nth(1)?.split('`').next())
        .collect();
    assert!(!commands.is_empty(), "no command in {lines:?}");
    for command in commands {
        let status = Command::new("sh")
            .args(["-c", command])
            .env("HOME", &w.home)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .expect("sh runs");
        assert!(status.success(), "{command}");
    }
}

/// Runs `act` when a line starting with `at` is printed: another program
/// acting between two steps.
struct Meanwhile<F: FnMut()> {
    at: &'static str,
    act: F,
    lines: Lines,
}

impl<F: FnMut()> Sink for Meanwhile<F> {
    fn out(&mut self, line: &str) {
        if line.starts_with(self.at) {
            (self.act)();
        }
        self.lines.out(line);
    }
    fn err(&mut self, line: &str) {
        self.lines.err(line);
    }
}

fn run_meanwhile(w: &World, action: Action, at: &'static str, act: impl FnMut()) -> (Ended, Lines) {
    let mut sink = Meanwhile {
        at,
        act,
        lines: Lines::default(),
    };
    let request = Request {
        mode: Mode::Apply,
        action,
    };
    let ended = run(&w.layout, &request, &no_env, &mut sink);
    (ended, sink.lines)
}

#[test]
fn owner_records_are_read_under_the_new_name_and_a_revert_restores_them() {
    let w = world();
    let old = record(&w, "relais");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    let new = ticket(&w).join("greenlift/p/t.json");
    assert_eq!(text(&new), "{\"by\":\"relais\"}");
    assert_eq!(text(&old), "{\"by\":\"relais\"}");
    assert!(steps::is_symlink(&ticket(&w).join("relais")));
    assert!(lines.out.iter().any(|line| line == "  chezmoi update"));

    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(steps::is_real_dir(&ticket(&w).join("relais")));
    assert!(!ticket(&w).join("greenlift").exists());
    assert_eq!(text(&old), "{\"by\":\"relais\"}");
}

#[test]
fn globs_are_rewritten_in_every_included_file_and_a_revert_restores_them() {
    let w = world();
    let main = gitconfig(&w);
    let relative = w.home.join("relative.gitconfig");
    let tilde = w.home.join("tilde.gitconfig");
    let conditional = w.home.join("sub/conditional.gitconfig");
    let xdg = w.home.join(".config/git/config");
    config_file(
        &main,
        &format!(
            "[include]\n\tpath = relative.gitconfig\n\tpath = ~/tilde.gitconfig\n\tpath = missing.gitconfig\n\
             [includeIf \"gitdir:/nowhere/\"]\n\tpath = {}\n{}",
            conditional.display(),
            deny(&[WORKER, "relaisx:*", "my-relais-*"])
        ),
    );
    // A cycle back to the first file.
    config_file(
        &relative,
        &format!("[include]\n\tpath = .gitconfig\n{}", deny(&["relais*"])),
    );
    config_file(&tilde, &deny(&["relais-*"]));
    config_file(&conditional, &deny(&["relais:other"]));
    config_file(&xdg, &deny(&[WORKER]));

    let change = format!("  {KEY}: {WORKER} -> {NEW_WORKER}");
    let (ended, lines) = w.migrate(Mode::DryRun);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(lines.out.contains(&change), "{:?}", lines.out);
    assert!(text(&main).contains(WORKER), "a dry run writes nothing");

    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(lines.out.contains(&change), "{:?}", lines.out);
    assert_eq!(values(&w, &main), [NEW_WORKER, "my-relais-*", "relaisx:*"]);
    assert_eq!(values(&w, &relative), ["greenlift*"]);
    assert_eq!(values(&w, &tilde), ["greenlift-*"]);
    assert_eq!(values(&w, &conditional), ["greenlift:other"]);
    assert_eq!(values(&w, &xdg), [NEW_WORKER]);
    assert!(not_ready(&w.layout).is_empty());

    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    let undone = format!("  {KEY}: {NEW_WORKER} -> {WORKER}");
    assert!(lines.out.contains(&undone), "{:?}", lines.out);
    assert_eq!(values(&w, &main), ["my-relais-*", WORKER, "relaisx:*"]);
    assert_eq!(values(&w, &relative), ["relais*"]);
    assert_eq!(values(&w, &tilde), ["relais-*"]);
    assert_eq!(values(&w, &conditional), ["relais:other"]);
    assert_eq!(values(&w, &xdg), [WORKER]);
}

#[test]
fn a_value_in_both_spellings_leaves_one_and_its_revert_leaves_both() {
    let w = world();
    config_file(&gitconfig(&w), &deny(&[WORKER, NEW_WORKER]));
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    let removed = format!("  {KEY}: {WORKER} removed, {NEW_WORKER} already there");
    assert!(lines.out.contains(&removed), "{:?}", lines.out);
    assert_eq!(values(&w, &gitconfig(&w)), [NEW_WORKER]);
    assert_eq!(w.revert(&[], Mode::Apply).0, Ended::Done);
    assert_eq!(values(&w, &gitconfig(&w)), [NEW_WORKER, WORKER]);
}

#[test]
fn a_home_with_no_glob_or_no_git_config_has_nothing_to_move() {
    let w = world();
    let lists_no_glob = |w: &World| {
        let (ended, lines) = w.migrate(Mode::DryRun);
        assert_eq!(ended, Ended::Done, "{:?}", lines.err);
        assert!(!lines.out.iter().any(|line| line.contains("deny-agents")));
    };
    lists_no_glob(&w);
    config_file(&gitconfig(&w), &deny(&["relaisx:*"]));
    lists_no_glob(&w);
}

#[test]
fn an_interrupted_deny_agents_is_finished_by_a_rerun_and_undone_by_a_revert() {
    // One of two values replaced, the intent journalled.
    let interrupted = || {
        let w = world();
        let file = gitconfig(&w);
        config_file(&file, &deny(&[NEW_WORKER, "relais-*"]));
        let mut journal = Journal::default();
        journal.set(&glob_step(&file), EntryState::Intended, None);
        let records = [WORKER, "relais-*"].map(|old| Glob {
            key: KEY.into(),
            old: old.into(),
            new_present: false,
        });
        journal.record(&glob_step(&file), records.to_vec());
        std::fs::create_dir_all(w.layout.journal.parent().expect("parent")).expect("dir");
        journal.save(&w.layout.journal).expect("journal");
        w
    };
    let w = interrupted();
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(values(&w, &gitconfig(&w)), ["greenlift-*", NEW_WORKER]);
    assert_eq!(w.revert(&[], Mode::Apply).0, Ended::Done);
    assert_eq!(values(&w, &gitconfig(&w)), ["relais-*", WORKER]);

    let w = interrupted();
    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(values(&w, &gitconfig(&w)), ["relais-*", WORKER]);
}

#[test]
fn a_value_removed_before_the_revert_stays_removed() {
    let w = world();
    let file = gitconfig(&w);
    config_file(&file, &deny(&[WORKER, "relais-*"]));
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    config_file(&file, &deny(&["greenlift-*"]));
    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    let left = format!("  {KEY}: {WORKER} left removed");
    assert!(lines.out.contains(&left), "{:?}", lines.out);
    assert_eq!(values(&w, &file), ["relais-*"]);
}

/// The owner records made again between the plan and their move: the move
/// fails and keeps its journal entry, and the next run prints the way out.
#[test]
fn a_directory_made_again_mid_move_fails_the_step_and_the_printed_command_clears_it() {
    let w = world();
    record(&w, "relais");
    let action = Action::Migrate { repos: Vec::new() };
    let (ended, lines) = run_meanwhile(&w, action, "moved launchd", || {
        record(&w, "greenlift");
    });
    assert_eq!(ended, Ended::StepFailed, "{:?}", lines.out);
    assert!(has_line(&w.layout, "unfinished at owner-records:"));

    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused, "{:?}", lines.out);
    assert!(steps::is_real_dir(&ticket(&w).join("relais")));
    // Copied first, as the line asks.
    std::fs::write(ticket(&w).join("greenlift/p/kept.json"), "{}").expect("copied");
    run_printed(&w, &lines.err);
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(w.revert(&[], Mode::Apply).0, Ended::Done);
    assert!(ticket(&w).join("relais/p/kept.json").is_file());
    assert!(ticket(&w).join("relais.aside/p/t.json").is_file());
}

#[test]
fn a_directory_made_again_mid_revert_fails_it_and_the_printed_command_clears_it() {
    let w = world();
    record(&w, "relais");
    config_file(&gitconfig(&w), &deny(&[WORKER]));
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    let back = ticket(&w).join("relais");
    let action = Action::Revert { steps: Vec::new() };
    let (ended, lines) = run_meanwhile(&w, action, "reverted deny-agents", || {
        std::fs::remove_file(&back).expect("symlink");
        record(&w, "relais");
    });
    assert_eq!(ended, Ended::StepFailed, "{:?}", lines.out);
    assert!(has_line(&w.layout, "unfinished at owner-records:"));

    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Refused, "{:?}", lines.out);
    run_printed(&w, &lines.err);
    let (ended, lines) = w.revert(&[], Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(back.join("p/t.json").is_file());
    assert!(ticket(&w).join("relais.aside/p/t.json").is_file());
}

#[test]
fn a_greenlift_owner_directory_already_there_is_refused_until_moved_aside() {
    let w = world();
    record(&w, "relais");
    record(&w, "greenlift");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines
            .err
            .iter()
            .any(|line| line.contains("greenbelay may have written")
                && line.contains("copy its records into")
                && !line.contains("remove it")),
        "{:?}",
        lines.err
    );
    assert!(!w.layout.journal.exists() && steps::is_real_dir(&w.layout.old_state));
    run_printed(&w, &lines.err);
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
}

#[test]
fn an_old_name_back_after_the_move_is_refused_with_a_command_that_clears_it() {
    let w = world();
    record(&w, "relais");
    let file = w.home.join("git configs/it's");
    config_file(
        &gitconfig(&w),
        &format!("[include]\n\tpath = \"{}\"\n", file.display()),
    );
    config_file(&file, &deny(&[WORKER, "relais-*"]));
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);

    std::fs::remove_file(ticket(&w).join("relais")).expect("symlink");
    record(&w, "relais");
    std::fs::remove_file(&w.layout.old_config).expect("symlink");
    std::fs::create_dir_all(&w.layout.old_config).expect("config back");
    // One new spelling is still there, one is not.
    config_file(&file, &deny(&[WORKER, "relais-*", "greenlift-*"]));
    let back = not_ready(&w.layout);
    assert_eq!(back.len(), 4, "{back:?}");
    assert!(back
        .iter()
        .all(|line| line.starts_with("an old name is back")));

    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused, "{:?}", lines.out);
    assert_eq!(values(&w, &file), ["greenlift-*", "relais-*", WORKER]);
    assert!(
        lines.err.iter().any(|line| line.contains("--unset-all")),
        "{:?}",
        lines.err
    );
    run_printed(&w, &lines.err);
    assert_eq!(values(&w, &file), ["greenlift-*", NEW_WORKER]);
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert_eq!(lines.out, ["nothing to move"]);
    assert!(not_ready(&w.layout).is_empty());
}

#[test]
fn an_unreadable_git_config_is_refused_until_fixed() {
    let w = world();
    config_file(&gitconfig(&w), "[greenbelay\n");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused);
    assert!(
        lines.err.iter().any(|line| line.contains("cannot be read")
            && line.contains("bad config")
            && line.contains(&format!("fix {}", gitconfig(&w).display()))),
        "{:?}",
        lines.err
    );
    assert!(!w.layout.journal.exists() && steps::is_real_dir(&w.layout.old_state));
    assert!(has_line(&w.layout, "cannot be read"));
    config_file(&gitconfig(&w), &deny(&[WORKER]));
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
}

#[test]
fn doctor_names_each_unmigrated_leftover() {
    let w = world();
    record(&w, "relais");
    config_file(&gitconfig(&w), &deny(&[WORKER]));
    let lines = not_ready(&w.layout);
    // Config directory, state directory, owner records and one git config.
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines.iter().all(|line| {
        line.starts_with("relais state not migrated") && line.contains("`greenlift migrate`")
    }));
    assert!(lines.iter().any(|line| line.contains("denyAgents globs")));
}

#[test]
fn the_rename_rule_touches_only_relais_agents() {
    for (old, new) in [
        (WORKER, Some(NEW_WORKER)),
        ("relais*", Some("greenlift*")),
        ("relais-worker-*", Some("greenlift-worker-*")),
        ("relais:other", Some("greenlift:other")),
        ("relaisx:*", None),
        ("my-relais-*", None),
        ("relais", None),
    ] {
        assert_eq!(globs::renamed(old).as_deref(), new, "{old}");
    }
}

#[test]
fn the_environment_moves_the_owner_directory_and_the_git_configs() {
    let layout = Layout::under(Path::new("/scratch"));
    assert!(layout.owners.starts_with("/scratch/.claude"));
    let env = |name: &str| match name {
        "CLAUDE_CONFIG_DIR" => Some(OsString::from("/claude")),
        "XDG_CONFIG_HOME" => Some(OsString::from("/xdg")),
        _ => None,
    };
    let moved = layout.clone().with_env(&env);
    assert_eq!(moved.owners, Path::new("/claude/greenbelay/owners/ticket"));
    assert_eq!(
        moved.git_configs,
        [
            PathBuf::from("/scratch/.gitconfig"),
            PathBuf::from("/xdg/git/config")
        ]
    );
    let global = |name: &str| (name == "GIT_CONFIG_GLOBAL").then(|| OsString::from("/g"));
    assert_eq!(layout.with_env(&global).git_configs, [PathBuf::from("/g")]);
}

#[test]
fn a_done_directory_back_with_the_new_one_missing_is_refused_with_doctors_command() {
    let w = world();
    record(&w, "relais");
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    std::fs::remove_file(ticket(&w).join("relais")).expect("symlink");
    std::fs::rename(ticket(&w).join("greenlift"), ticket(&w).join("relais")).expect("back");
    let step = Step::OwnerRecords(ticket(&w)).name();
    let command = format!("`greenlift migrate --revert {}`", shell_word(&step));
    assert!(has_line(&w.layout, &command), "{:?}", not_ready(&w.layout));

    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused, "{:?}", lines.out);
    assert!(
        lines.err.iter().any(|line| line.contains(&command)),
        "{:?}",
        lines.err
    );
    assert!(lines.out.is_empty(), "{:?}", lines.out);

    assert_eq!(w.revert(&[step], Mode::Apply).0, Ended::Done);
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    assert!(ticket(&w).join("greenlift/p/t.json").is_file());
}

#[test]
fn a_home_that_never_had_relais_state_is_not_checked_for_relais_at_work() {
    let w = world();
    std::fs::remove_dir_all(&w.layout.old_state).expect("no state");
    std::fs::remove_dir_all(&w.layout.old_config).expect("no config");
    std::fs::remove_file(&w.layout.plist).expect("no job");
    // greenlift's own state, its orchestrator not stopped.
    std::fs::create_dir_all(&w.layout.new_state).expect("greenlift state");
    record(&w, "relais");
    config_file(&gitconfig(&w), &deny(&[WORKER]));
    let (ended, lines) = w.run(Request::default());
    assert_eq!(ended, Ended::Done, "{:?}", lines.err);
    assert!(!lines
        .err
        .iter()
        .any(|line| line.contains("orchestrator stop")));
    assert_eq!(values(&w, &gitconfig(&w)), [NEW_WORKER]);
}

#[test]
fn a_failing_git_config_write_fails_the_step_and_a_rerun_finishes_it() {
    let w = world();
    config_file(&gitconfig(&w), &deny(&[WORKER]));
    let lock = w.home.join(".gitconfig.lock");
    std::fs::write(&lock, "").expect("lock");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::StepFailed, "{:?}", lines.out);
    assert_eq!(values(&w, &gitconfig(&w)), [WORKER]);
    assert!(has_line(&w.layout, "unfinished at deny-agents:"));
    std::fs::remove_file(&lock).expect("unlock");
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    assert_eq!(values(&w, &gitconfig(&w)), [NEW_WORKER]);
}

fn owner_step(w: &World) -> String {
    Step::OwnerRecords(w.layout.owners.clone()).name()
}

#[test]
fn a_revert_with_nothing_left_to_move_says_so() {
    let w = world();
    record(&w, "relais");
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    std::fs::remove_dir_all(ticket(&w).join("greenlift")).expect("gone");
    let step = owner_step(&w);
    for (mode, verb) in [(Mode::DryRun, "would revert"), (Mode::Apply, "reverted")] {
        let (ended, lines) = w.revert(std::slice::from_ref(&step), mode);
        assert_eq!(ended, Ended::Done, "{:?}", lines.err);
        assert_eq!(lines.out, [format!("{verb} {step}: nothing to move back")]);
    }
}

#[test]
fn a_config_gone_after_it_was_journalled_fails_the_step() {
    let w = world();
    let file = gitconfig(&w);
    config_file(&file, &deny(&[WORKER]));
    let lock = w.home.join(".gitconfig.lock");
    std::fs::write(&lock, "").expect("lock");
    assert_eq!(w.migrate(Mode::Apply).0, Ended::StepFailed);
    std::fs::remove_file(&lock).expect("unlock");
    std::fs::remove_file(&file).expect("gone");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_ne!(ended, Ended::Done, "{:?}", lines.out);
}

#[test]
fn a_relais_glob_that_is_not_utf8_is_refused_and_left_alone() {
    let w = world();
    let file = gitconfig(&w);
    let mut bytes = deny(&[]).into_bytes();
    bytes.extend_from_slice(b"\tdenyAgents = relais:relais-\xff*\n");
    std::fs::write(&file, &bytes).expect("config");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused, "{:?}", lines.out);
    assert_eq!(std::fs::read(&file).expect("read"), bytes);
}

#[test]
fn a_revert_on_a_missing_or_unreadable_config_keeps_the_journal_entry() {
    let w = world();
    let file = gitconfig(&w);
    config_file(&file, &deny(&[WORKER]));
    assert_eq!(w.migrate(Mode::Apply).0, Ended::Done);
    let step = glob_step(&file);
    for broken in [None, Some("[greenbelay\n")] {
        match broken {
            Some(text) => config_file(&file, text),
            None => std::fs::remove_file(&file).expect("gone"),
        }
        let (ended, lines) = w.revert(std::slice::from_ref(&step), Mode::Apply);
        assert_eq!(ended, Ended::Refused, "{broken:?}: {:?}", lines.out);
        let journal = Journal::load(&w.layout.journal).expect("journal");
        assert!(journal.entry(&step).is_some(), "{broken:?}");
    }
}

#[test]
fn a_journal_with_an_unknown_glob_value_is_rejected() {
    let w = world();
    let step = glob_step(&gitconfig(&w));
    let mut journal = Journal::default();
    journal.set(&step, EntryState::Done, None);
    journal.record(
        &step,
        vec![Glob {
            key: KEY.into(),
            old: "relaisx:*".into(),
            new_present: false,
        }],
    );
    std::fs::create_dir_all(w.layout.journal.parent().expect("parent")).expect("dir");
    journal.save(&w.layout.journal).expect("journal");
    let error = Journal::load(&w.layout.journal).expect_err("unknown value");
    assert!(error.to_string().contains("unknown glob value `relaisx:*`"));
}

#[test]
fn an_included_path_that_is_not_utf8_is_refused() {
    let w = world();
    std::fs::write(gitconfig(&w), b"[include]\n\tpath = not-\xff-utf8\n").expect("config");
    let (ended, lines) = w.migrate(Mode::Apply);
    assert_eq!(ended, Ended::Refused, "{:?}", lines.out);
    assert!(
        lines.err.iter().any(|line| line.contains("not UTF-8")),
        "{:?}",
        lines.err
    );
    assert!(!w.layout.journal.exists());
}
