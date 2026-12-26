//! `greenlift install` and `greenlift uninstall`: what they plan, apply and print.

mod git;

use super::ctx::hook_admission_settings_from;
use super::ctx::open_ledger;
use super::ctx::out_line;
use super::ctx::project_dir;
use super::outcome::operational;
use super::outcome::CliError;
use super::outcome::CliOutcome;
use greenlift::install::InstallReport;
use greenlift::install::InstallRequest;
use greenlift::install::Mode;
use greenlift::install::Scope;
use greenlift_core::paths;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

/// The shared state an install writes and reads through, built once per
/// install (an-t29), and only when a step needs one. A state that could not
/// be built is kept as its error: each settings write says it was not
/// recorded, and the hooks step reads the defaults.
type InstallState = Result<Arc<dyn greenlift::shared_state::SharedState>, CliError>;
/// The request the two `--claude` commands share. `--write` is the only
/// thing that applies anything; `--user` is the only thing that leaves
/// the project.
pub(crate) fn install_request(write: bool, user: bool) -> Result<InstallRequest, CliError> {
    Ok(InstallRequest {
        scope: match user {
            true => Scope::User,
            false => Scope::Project(project_dir()?),
        },
        mode: match write {
            true => Mode::Apply,
            false => Mode::Preview,
        },
    })
}

/// The home directory an install request needs. Only the user scope
/// reads one; a project install must not be refused on a machine without
/// a home directory, so the project scope passes its own root (which
/// `InstallRequest::root` ignores) rather than resolving `HOME`.
pub(crate) fn install_home(scope: &Scope) -> Result<PathBuf, CliError> {
    match scope {
        Scope::User => paths::home_dir().map_err(CliError::Home),
        Scope::Project(dir) => Ok(dir.clone()),
    }
}

/// Print a plan and what applying it did. Returns the outcome: an apply
/// that could not carry out part of its plan exits non-zero and names the
/// files, rather than reporting "applied 0 change(s)" and 0 (C9).
pub(crate) fn render_install(
    verb: &str,
    request: &InstallRequest,
    report: &InstallReport,
    plugin: &greenlift::install::plugin::PluginReport,
) -> CliOutcome {
    out_line!(
        "greenlift {verb} --claude ({})\n{}{}",
        request.scope_label(),
        report.plan.render(),
        plugin.render()
    );
    let plugin_outcome = match &plugin.failure {
        None => CliOutcome::Accepted,
        Some(failure) => {
            eprintln!("greenlift {verb}: the plugin step failed — {failure}");
            CliOutcome::NotFullyApplied
        }
    };
    let files_outcome = match report.mode {
        Mode::Preview => {
            if report.plan.applicable_count() == 0 && plugin.steps.is_empty() {
                out_line!("nothing to do");
            } else {
                out_line!("preview only: re-run with --write to apply");
            }
            CliOutcome::Accepted
        }
        Mode::Apply => {
            out_line!("applied {} change(s)", report.applied.len());
            for action in &report.not_applied {
                eprintln!(
                    "greenlift {verb}: could not apply {} — it changed between the preview and \
                     --write; re-run to see what it is now",
                    action.relative().display()
                );
            }
            match report.not_applied.is_empty() {
                true => CliOutcome::Accepted,
                false => CliOutcome::NotFullyApplied,
            }
        }
    };
    worse_outcome(files_outcome, plugin_outcome)
}

/// The directory marketplace the plugin is installed from.
pub(crate) fn marketplace_dir() -> Result<PathBuf, CliError> {
    paths::claude_marketplace_dir().map_err(CliError::Home)
}

/// What an `install`/`uninstall --claude` invocation is aimed at. Not a
/// flag: `settings.json` is a file a person maintains by hand, so
/// touching it is a different target rather than a modifier of the same
/// one, and the two cases read as what they are at every call site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Targets {
    /// The owned files under `.claude/` and the plugin.
    OwnedFiles,
    /// The owned files and the plugin, and then the hook wiring in
    /// `settings.json`.
    OwnedFilesAndHooks,
}

impl Targets {
    /// `--hooks` names the second target. The flag lives in the CLI
    /// surface, where clap parses it; nothing below this line takes a
    /// bool that means "and also do the other thing".
    pub(crate) fn from_flag(hooks: bool) -> Self {
        match hooks {
            true => Targets::OwnedFilesAndHooks,
            false => Targets::OwnedFiles,
        }
    }
}

pub(crate) fn install_command(
    write: bool,
    user: bool,
    targets: Targets,
) -> Result<CliOutcome, CliError> {
    let request = install_request(write, user)?;
    let home = install_home(&request.scope)?;
    let report = operational(greenlift::install::install(&request, &home), "install")?;
    let plugin = greenlift::install::plugin::install(request.mode, &marketplace_dir()?);
    let outcome = render_install("install", &request, &report, &plugin);
    // The one state of this install, built when a step first needs it: a
    // preview without `--hooks` builds none.
    let shared = std::cell::LazyCell::new(super::ctx::shared_state);
    if request.mode == Mode::Apply && plugin.failure.is_none() {
        install_routing_envelope(&shared);
        install_learning_envelope(&shared);
    }
    match targets {
        Targets::OwnedFiles => Ok(outcome),
        Targets::OwnedFilesAndHooks => Ok(worse_outcome(
            outcome,
            install_hooks_target(&request, &home, &shared)?,
        )),
    }
}

/// One of the installer's settings writes, its failures as one sentence
/// (the callers say what was not recorded and carry on).
fn write_settings_for_install(
    shared: &InstallState,
    edit: &greenlift::shared_state::SettingsEdit,
) -> Result<greenlift::shared_state::SettingsWrite, String> {
    let state = shared.as_ref().map_err(|e| e.to_string())?;
    super::ctx::write_settings_of(&**state, edit)
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Installing the plugin is the person's authorization to route the
/// session (plan, decision 1, R1b): record the envelope when machine.toml
/// has neither one nor an `off` tombstone, and say how to turn it off. A
/// failure here is said and does not fail the install: routing then stays
/// in shadow.
pub(crate) fn install_routing_envelope(shared: &InstallState) {
    let envelope = greenlift_policy::policy::RoutingEnvelope {
        granted_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        by: "greenlift install".to_string(),
        epsilon_max: 0.1,
        source: greenlift_routing::router::Source::Install
            .as_str()
            .to_string(),
    };
    let edit = greenlift::shared_state::SettingsEdit::SetRoutingEnvelope {
        envelope: envelope.clone(),
        when: greenlift::shared_state::SettingsWhen::IfAbsent,
    };
    match write_settings_for_install(shared, &edit) {
        Ok(done) if done.written => {
            let recorded = open_ledger().and_then(|ledger| {
                operational(
                    ledger.record_router_provenance(
                        &greenlift_ledger::RouterProvenance::Envelope {
                            by: envelope.by.clone(),
                            epsilon_max: envelope.epsilon_max,
                            source: envelope.source.clone(),
                            at: envelope.granted_at.clone(),
                        },
                    ),
                    "recording the envelope in the ledger",
                )
            });
            if let Err(e) = recorded {
                eprintln!(
                    "greenlift install: warning: the ledger did not record the envelope ({e})"
                );
            }
            // A notice of a side effect, not the install's report: stderr
            // (`cli::decision_record::refusal_streams` states the rule).
            eprintln!(
                "session routing is on; turn it off with /greenlift-routing off or GREENLIFT_SESSION_ROUTING=off"
            );
        }
        Ok(_) => {}
        Err(e) => eprintln!("greenlift install: session routing not recorded: {e}"),
    }
}

/// Installing the plugin is also the person's authorization for automatic
/// promotion of a task artifact that passed every gate (greenlift ADR-0003):
/// record the grant when machine.toml has neither one nor an `off`
/// tombstone, and say how to turn it off. A failure is said and does not
/// fail the install: the cycle then stops at `awaiting_promotion`.
pub(crate) fn install_learning_envelope(shared: &InstallState) {
    let grant = greenlift_policy::policy::AutoPromote {
        granted_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        by: "greenlift install".to_string(),
        source: greenlift_routing::router::Source::Install
            .as_str()
            .to_string(),
    };
    let edit = greenlift::shared_state::SettingsEdit::SetAutoPromote {
        grant: grant.clone(),
        when: greenlift::shared_state::SettingsWhen::IfAbsent,
    };
    match write_settings_for_install(shared, &edit) {
        Ok(done) if done.written => {
            eprintln!("automatic promotion is on; turn it off with /greenlift-learning off")
        }
        Ok(_) => {}
        Err(e) => eprintln!("greenlift install: automatic promotion not recorded: {e}"),
    }
}

/// The settings.json half of `install --claude --hooks`, on its own so
/// the function above stays one thing: the owned files, then whatever
/// else was named.
pub(crate) fn install_hooks_target(
    request: &InstallRequest,
    home: &Path,
    shared: &InstallState,
) -> Result<CliOutcome, CliError> {
    let greenlift_binary = operational(std::env::current_exe(), "install --hooks")?;
    let root = request.root(home);
    let queue_wait = admission_queue_wait(shared);
    // Both roots the harness merges, regardless of which one this install
    // writes to: a `--user` install still has to see the project's files,
    // or it writes the second handler issue #94 is about. The project is
    // the directory the command was run in; `home` here is the install
    // scope's root, which for a project install is the project itself, so
    // the real home is resolved separately.
    let project = operational(std::env::current_dir(), "install --hooks")?;
    let real_home = greenlift_core::paths::home_dir().ok();
    let roots = greenlift::install::settings::MergedRoots {
        project: Some(project.as_path()),
        home: real_home.as_deref(),
    };
    match request.mode {
        Mode::Preview => Ok(render_hooks_preview(operational(
            root.plan_hooks(&greenlift_binary, queue_wait, roots),
            "install --hooks",
        )?)),
        Mode::Apply => {
            let applied = operational(
                root.apply_hooks(&greenlift_binary, queue_wait, roots),
                "install --hooks",
            )?;
            Ok(render_hooks_applied(applied))
        }
    }
}

/// The admission wait the installer must size the `PreToolUse` handler
/// timeout for — a missing or unreadable machine.toml is exactly the
/// default this crate ships (`hook_admission_settings_from` reads the same
/// way), never an error install itself should stop over. A state that could
/// not be built reads through `LocalState`, as the hook itself does
/// (`shared_state_for_hook`).
pub(crate) fn admission_queue_wait(shared: &InstallState) -> std::time::Duration {
    let local: Arc<dyn greenlift::shared_state::SharedState>;
    let state = match shared {
        Ok(state) => state,
        Err(_) => {
            local = Arc::new(greenlift::shared_state::LocalState::new());
            &local
        }
    };
    match hook_admission_settings_from(state).queue_behaviour() {
        greenlift_policy::policy::QueueBehaviour::RefuseImmediately => std::time::Duration::ZERO,
        greenlift_policy::policy::QueueBehaviour::WaitUpTo(wait) => wait,
    }
}

pub(crate) fn uninstall_command(
    write: bool,
    user: bool,
    targets: Targets,
) -> Result<CliOutcome, CliError> {
    let request = install_request(write, user)?;
    let home = install_home(&request.scope)?;
    let report = operational(greenlift::install::uninstall(&request, &home), "uninstall")?;
    let plugin = greenlift::install::plugin::uninstall(request.mode, &marketplace_dir()?);
    let outcome = render_install("uninstall", &request, &report, &plugin);
    match targets {
        Targets::OwnedFiles => Ok(outcome),
        Targets::OwnedFilesAndHooks => Ok(worse_outcome(
            outcome,
            uninstall_hooks_target(&request, &home)?,
        )),
    }
}

/// The settings.json half of `uninstall --claude --hooks`.
pub(crate) fn uninstall_hooks_target(
    request: &InstallRequest,
    home: &Path,
) -> Result<CliOutcome, CliError> {
    let greenlift_binary = operational(std::env::current_exe(), "uninstall --hooks")?;
    let root = request.root(home);
    match request.mode {
        Mode::Preview => Ok(render_hooks_removal_preview(operational(
            root.plan_hooks_removal(&greenlift_binary),
            "uninstall --hooks",
        )?)),
        Mode::Apply => {
            let removed = operational(
                root.apply_hooks_removal(&greenlift_binary),
                "uninstall --hooks",
            )?;
            Ok(render_hooks_removed(removed))
        }
    }
}

/// The worse of two outcomes from one combined `--claude --hooks`
/// invocation, so a hooks refusal is never masked by an otherwise clean
/// file install (or the reverse). `Accepted` is the only outcome neither
/// side reports as a problem, so anything else wins.
pub(crate) fn worse_outcome(a: CliOutcome, b: CliOutcome) -> CliOutcome {
    if a == CliOutcome::Accepted {
        b
    } else {
        a
    }
}

/// Print what wiring the hook would do, in preview mode.
pub(crate) fn render_hooks_preview(plan: greenlift::install::HooksPlan) -> CliOutcome {
    match plan {
        greenlift::install::HooksPlan::Ready { events } => {
            out_line!("greenlift install --claude --hooks (settings.json)");
            for event in &events {
                out_line!(
                    "  {:<8} {}",
                    match event.action {
                        greenlift::install::HookEventAction::Current => "keep",
                        greenlift::install::HookEventAction::CorrectTimeout => "retime",
                        greenlift::install::HookEventAction::UpdatePath => "repoint",
                        greenlift::install::HookEventAction::MigrateMatcher => "migrate",
                        greenlift::install::HookEventAction::RemoveRetired => "remove",
                        greenlift::install::HookEventAction::JoinExisting => "join",
                        greenlift::install::HookEventAction::NewEntry => "add",
                    },
                    event.event
                );
            }
            if events.iter().any(|e| e.action.changes_anything()) {
                out_line!("preview only: re-run with --write to apply");
            } else {
                out_line!("nothing to do");
            }
            CliOutcome::Accepted
        }
        greenlift::install::HooksPlan::Unrenderable {
            reason,
            paste_block,
        } => print_unrenderable("install", &reason, &paste_block),
    }
}

pub(crate) fn render_hooks_applied(applied: greenlift::install::HooksApplied) -> CliOutcome {
    match applied {
        greenlift::install::HooksApplied::AlreadyCurrent => {
            out_line!("greenlift install --claude --hooks: settings.json is already current");
            CliOutcome::Accepted
        }
        greenlift::install::HooksApplied::Applied(events) => {
            out_line!(
                "greenlift install --claude --hooks: wired {} event(s): {}",
                events.len(),
                events.join(", ")
            );
            CliOutcome::Accepted
        }
        greenlift::install::HooksApplied::Refused {
            reason,
            paste_block,
        } => print_unrenderable("install", &reason, &paste_block),
    }
}

pub(crate) fn render_hooks_removal_preview(
    plan: greenlift::install::settings::HooksRemovalPlan,
) -> CliOutcome {
    match plan {
        greenlift::install::settings::HooksRemovalPlan::Ready { events } => {
            out_line!("greenlift uninstall --claude --hooks (settings.json)");
            for event in &events {
                out_line!(
                    "  {:<8} {}",
                    match event.action {
                        greenlift::install::settings::HookRemovalAction::WouldRemove => "remove",
                        greenlift::install::settings::HookRemovalAction::NotPresent => "keep",
                    },
                    event.event
                );
            }
            if events
                .iter()
                .any(|e| e.action == greenlift::install::settings::HookRemovalAction::WouldRemove)
            {
                out_line!("preview only: re-run with --write to apply");
            } else {
                out_line!("nothing to do");
            }
            CliOutcome::Accepted
        }
        greenlift::install::settings::HooksRemovalPlan::Unrenderable { reason } => {
            eprintln!("greenlift uninstall --hooks: refused — {reason}");
            CliOutcome::Blocked
        }
    }
}

pub(crate) fn render_hooks_removed(removed: greenlift::install::HooksRemoved) -> CliOutcome {
    match removed {
        greenlift::install::HooksRemoved::AlreadyAbsent => {
            out_line!(
                "greenlift uninstall --claude --hooks: nothing of greenlift's was on settings.json"
            );
            CliOutcome::Accepted
        }
        greenlift::install::HooksRemoved::Removed(events) => {
            out_line!(
                "greenlift uninstall --claude --hooks: removed {} event(s): {}",
                events.len(),
                events.join(", ")
            );
            CliOutcome::Accepted
        }
        greenlift::install::HooksRemoved::Refused { reason } => {
            eprintln!("greenlift uninstall --hooks: refused — {reason}");
            CliOutcome::Blocked
        }
    }
}

/// A settings.json that failed the round-trip check: nothing was
/// written, so the exit is `NotFullyApplied` rather than `Blocked` —
/// the file install half of a combined `--claude --hooks` run may well
/// have succeeded, and this is "part of the plan could not be applied",
/// not "nothing ran at all".
pub(crate) fn print_unrenderable(verb: &str, reason: &str, paste_block: &str) -> CliOutcome {
    eprintln!("greenlift {verb} --hooks: refused — {reason}");
    // Nothing to paste when the reason already says what to change by hand.
    if !paste_block.is_empty() {
        out_line!("paste this into settings.json's \"hooks\" key by hand:\n{paste_block}");
    }
    CliOutcome::NotFullyApplied
}

/// What `greenlift install` or `greenlift uninstall` was asked for. `claude` and
/// `watcher` name the targets; `write` and `user` are the Claude target's
/// own flags (the watcher's job is always the user's).
pub(crate) struct InstallArgs {
    pub(crate) claude: bool,
    pub(crate) git: bool,
    pub(crate) watcher: bool,
    pub(crate) write: bool,
    pub(crate) user: bool,
    pub(crate) targets: Targets,
}

impl InstallArgs {
    fn mode(&self) -> Mode {
        match self.write {
            true => Mode::Apply,
            false => Mode::Preview,
        }
    }
}

/// `greenlift install` with its targets: the Claude integration, the watcher's
/// job, or both.
pub(crate) fn install_targets(args: &InstallArgs) -> Result<CliOutcome, CliError> {
    if !args.claude && !args.watcher && !args.git {
        return Err(CliError::Usage {
            detail: "install: name what to install (--claude, --watcher, --git)".into(),
        });
    }
    let mut outcome = CliOutcome::Accepted;
    if args.git {
        outcome = worse_outcome(outcome, git::install_git_command(args.mode())?);
    }
    if args.claude {
        outcome = worse_outcome(
            outcome,
            install_command(args.write, args.user, args.targets)?,
        );
    }
    if args.watcher {
        outcome = worse_outcome(outcome, install_watcher_command(args.mode())?);
    }
    Ok(outcome)
}

/// `greenlift uninstall` with its targets, as [`install_targets`].
pub(crate) fn uninstall_targets(args: &InstallArgs) -> Result<CliOutcome, CliError> {
    if !args.claude && !args.watcher {
        return Err(CliError::Usage {
            detail: "uninstall: name what to remove (--claude, --watcher)".into(),
        });
    }
    let mut outcome = CliOutcome::Accepted;
    if args.claude {
        outcome = worse_outcome(
            outcome,
            uninstall_command(args.write, args.user, args.targets)?,
        );
    }
    if args.watcher {
        outcome = worse_outcome(outcome, uninstall_watcher_command(args.mode())?);
    }
    Ok(outcome)
}

// holds-until: 2027-01-14 — function length over the greenspotter-size limit of 100 lines, until this function is split into one helper per output section
/// `greenlift install --watcher` (drive-only t22): the launchd job that runs
/// `greenlift programme tick` every minute: the watch, then the drive. Preview
/// first; `--write` writes the plist and reloads the job. A plist that is
/// not greenlift's is left alone (exit 3); a failed load exits 1.
pub(crate) fn install_watcher_command(mode: Mode) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    use greenlift::install::watcher;
    if !cfg!(target_os = "macos") {
        eprintln!(
            "greenlift install --watcher: launchd is macOS only; schedule `greenlift {}` every {} s with cron or a systemd timer",
            watcher::TICK_ARGS.join(" "),
            watcher::INTERVAL_SECS
        );
        return Ok(CliOutcome::InvalidInput);
    }
    let home = paths::home_dir().map_err(CliError::Home)?;
    let machine_toml = paths::machine_settings_path().map_err(CliError::Home)?;
    match watcher::tick_mode(&machine_toml) {
        Ok(greenlift_policy::policy::TickMode::Launchd) => {}
        Ok(greenlift_policy::policy::TickMode::Pane) => {
            eprintln!(
                "greenlift install --watcher: {} sets tick = \"pane\": a launchd tick cannot reach the LAN API proxy (macOS Local Network privacy), so its sessions fail. Run `greenlift programme tick` in a pane loop, or remove the setting to install the watcher",
                machine_toml.display()
            );
            return Ok(CliOutcome::InvalidInput);
        }
        Err(why) => {
            eprintln!(
                "greenlift install --watcher: {}: {why}",
                machine_toml.display()
            );
            return Ok(CliOutcome::InvalidInput);
        }
    }
    let state = paths::state_dir().map_err(CliError::Home)?;
    let greenlift = match watcher::choose_greenlift(
        std::env::var_os("PATH").as_deref(),
        std::env::current_exe().ok(),
    ) {
        Ok(greenlift) => greenlift,
        Err(why) => {
            eprintln!("greenlift install --watcher: {why}");
            return Ok(CliOutcome::InvalidInput);
        }
    };
    let mut job = watcher::Job::from_environment(greenlift, &state);
    // launchd starts the tick in `/`, where no repository is: the root the
    // tick searches for maps is fixed now, from where the install runs.
    // A relative root would resolve against `/` under launchd.
    let cwd = std::env::current_dir().map_err(CliError::Cwd)?;
    for (name, value) in &mut job.env {
        if name == "GREENLIFT_PROGRAMME_ROOT" && std::path::Path::new(value.as_str()).is_relative()
        {
            *value = cwd.join(value.as_str()).to_string_lossy().into_owned();
        }
    }
    if !job
        .env
        .iter()
        .any(|(name, _)| name == "GREENLIFT_PROGRAMME_ROOT")
    {
        let root = crate::cli::programme::default_root(gate)?;
        eprintln!(
            "greenlift install --watcher: the tick drives the maps under {} (set GREENLIFT_PROGRAMME_ROOT to choose another)",
            root.display()
        );
        job.env.push((
            "GREENLIFT_PROGRAMME_ROOT".to_string(),
            root.to_string_lossy().into_owned(),
        ));
    }
    let plist = watcher::plist_path(&home);
    if watcher::present(&plist) == watcher::Present::Foreign {
        eprintln!(
            "greenlift install --watcher: {} exists and is not greenlift's (no `{}` line); left alone",
            plist.display(),
            watcher::OWNED_MARK
        );
        return Ok(CliOutcome::Blocked);
    }
    let text = watcher::render(&job);
    let domain = watcher::domain();
    let bootout = watcher::bootout_args(&domain);
    let bootstrap = watcher::bootstrap_args(&domain, &plist);
    let launchctl = watcher::launchctl();
    let shown = |args: &[String]| format!("{} {}", launchctl.display(), args.join(" "));
    if mode == Mode::Preview {
        out_line!(
            "greenlift install --watcher (launchd)\nwould write {}:\n{text}then run:\n  {}\n  {}\nto apply, run: greenlift install --watcher --write",
            plist.display(),
            shown(&bootout),
            shown(&bootstrap)
        );
        return Ok(CliOutcome::Accepted);
    }
    let watch_dir = greenlift_programme::programme::watch::resume::watch_dir(&state);
    operational(std::fs::create_dir_all(&watch_dir), "install --watcher")?;
    operational(watcher::write(&plist, &text), "install --watcher")?;
    eprintln!("wrote {}", plist.display());
    // Not loaded (113) is the usual answer of a first install.
    let _unloaded = watcher::run_launchctl(&bootout);
    match watcher::run_launchctl(&bootstrap) {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            eprintln!(
                "greenlift install --watcher: `{}` failed: {}",
                shown(&bootstrap),
                String::from_utf8_lossy(&out.stderr).trim()
            );
            return Ok(CliOutcome::OperationalFailure);
        }
        Err(error) => {
            eprintln!(
                "greenlift install --watcher: `{}` did not run: {error}",
                shown(&bootstrap)
            );
            return Ok(CliOutcome::OperationalFailure);
        }
    }
    eprintln!(
        "loaded {}: every {} s, {}",
        watcher::LABEL,
        watcher::INTERVAL_SECS,
        job.command_line()
    );
    eprintln!(
        "actions: tail -f {}",
        greenlift_programme::programme::watch::resume::log_path(&watch_dir).display()
    );
    eprintln!("errors: {}", job.stderr.display());
    eprintln!(
        "opt a driver out: touch {}/no-resume/<session>",
        watch_dir.display()
    );
    Ok(CliOutcome::Accepted)
}

/// `greenlift uninstall --watcher`: unloads the job and removes its plist when
/// it is greenlift's. Preview first.
pub(crate) fn uninstall_watcher_command(mode: Mode) -> Result<CliOutcome, CliError> {
    use greenlift::install::watcher;
    let home = paths::home_dir().map_err(CliError::Home)?;
    let plist = watcher::plist_path(&home);
    match watcher::present(&plist) {
        watcher::Present::Missing => {
            eprintln!("nothing to do: {} is not installed", plist.display());
            return Ok(CliOutcome::Accepted);
        }
        watcher::Present::Foreign => {
            eprintln!(
                "greenlift uninstall --watcher: {} is not greenlift's (no `{}` line); left alone",
                plist.display(),
                watcher::OWNED_MARK
            );
            return Ok(CliOutcome::Blocked);
        }
        watcher::Present::Ours(_) => {}
    }
    let bootout = watcher::bootout_args(&watcher::domain());
    let shown = format!("{} {}", watcher::launchctl().display(), bootout.join(" "));
    if mode == Mode::Preview {
        out_line!(
            "greenlift uninstall --watcher (launchd)\nwould run:\n  {shown}\nand remove {}\nto apply, run: greenlift uninstall --watcher --write",
            plist.display()
        );
        return Ok(CliOutcome::Accepted);
    }
    // Not loaded is fine: the file goes either way.
    let _unloaded = watcher::run_launchctl(&bootout);
    operational(std::fs::remove_file(&plist), "uninstall --watcher")?;
    eprintln!(
        "unloaded {} and removed {}",
        watcher::LABEL,
        plist.display()
    );
    Ok(CliOutcome::Accepted)
}
