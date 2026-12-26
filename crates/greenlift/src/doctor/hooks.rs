//! How greenlift is wired into Claude Code: the plugin, the `PreToolUse`
//! hook recorded in every settings file Claude Code merges (exercised
//! live, its timeout checked against the machine's queue wait, its
//! wiring checked current), and the former `WorktreeCreate` hook's records.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Finding, Level};
use greenlift_core::paths;

/// The `hook-worktrees` finding: records the former `WorktreeCreate` hook
/// (before the greenlift plugin) kept of the default worktrees it made, which
/// nothing reads or cleans any more. None when the directory is absent.
pub(super) fn hook_worktrees_finding(state_dir: &Path) -> Option<Finding> {
    let dir = state_dir.join("hook-worktrees");
    dir.is_dir().then(|| Finding {
        component: "hook-worktrees",
        level: Level::Warn,
        detail: format!(
            "{} holds records of default worktrees greenlift's former WorktreeCreate hook \
             made; nothing reads them now. Remove the directory, and any leftover \
             `worktree-agent-*` worktree and branch (`git worktree list`, `git worktree \
             remove`, `git branch -D`) in the repositories they name",
            dir.display()
        ),
    })
}

/// The roots both hook findings scan. Resolved once here so the two
/// cannot disagree about which files the harness merges.
pub(super) fn merged_roots<'a>(
    repo_dir: &'a Path,
    home: Option<&'a Path>,
) -> crate::install::settings::MergedRoots<'a> {
    crate::install::settings::MergedRoots {
        project: Some(repo_dir),
        home,
    }
}

/// What exercising a recorded hook command found. `greenlift doctor`
/// distinguishes a case above this one — no command recorded at all —
/// before this type ever comes into it; these are what a command that IS
/// recorded can turn out to be, and [`HookHealth::RecordedButDidNotRefuse`]
/// is the dangerous one: a dead guard reads as enforcement to anyone who
/// has not gone looking.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HookHealth {
    /// The recorded command was spawned with a fixture spawn payload
    /// against a scratch environment configured to refuse when the
    /// coordinator is unreachable, and it did: exit 0, a deny on stdout.
    Refused,
    /// The recorded command ran, and did not print a deny — wired in and
    /// enforcing nothing. `how` is how it ended, because a hook that
    /// exits non-zero, times out or dies on a signal is a different
    /// defect from one that exits 0 with nothing to say, and reporting
    /// them as one sends a person looking in the wrong place.
    RecordedButDidNotRefuse { how: String },
    /// The exercise never happened: the scratch environment could not be
    /// staged, or the command could not be spawned at all (a recorded
    /// path that no longer exists is the common case). Kept apart from
    /// the case above on purpose — "it ran and enforced nothing" is a
    /// claim about the hook, and asserting it off a run that never
    /// happened is a lie doctor would be telling about the one thing it
    /// was asked to establish.
    CouldNotExercise { why: String },
}

/// The fixture `greenlift doctor` feeds the recorded hook on stdin: a
/// `PreToolUse` spawn of the Agent tool that names no run the scratch
/// coordinator (there is none reachable) could possibly know about,
/// so a working hook has something concrete to refuse.
fn hook_probe_payload() -> Vec<u8> {
    serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "greenlift-doctor-hook-probe",
        "tool_name": "Agent",
        "tool_use_id": "greenlift-doctor-hook-probe-1",
    })
    .to_string()
    .into_bytes()
}

/// Whether a process end amounts to a live refusal: it exited zero (a
/// non-zero exit from a hook corrupts the tool call it was watching, so
/// greenlift's own hook exits 0 on every path and a broken one often does
/// too — the payload is what actually distinguishes them) and it printed
/// the `permissionDecision` the whole payload shape hinges on.
///
/// Takes the whole end rather than a flag: how it ended is part of the
/// answer, and a bool would have thrown it away exactly where a person
/// reading the finding needs it.
fn hook_health_from_probe(end: &greenlift_core::procs::ProcessEnd) -> HookHealth {
    if end.ended.succeeded() && end.stdout.contains("\"permissionDecision\":\"deny\"") {
        return HookHealth::Refused;
    }
    HookHealth::RecordedButDidNotRefuse {
        how: end.ended.describe(),
    }
}

/// Spawn the exact command recorded in settings.json (never anything
/// this crate reconstructs) with the fixture payload on stdin, its
/// config and state directories redirected to a scratch directory of
/// their own so this exercise never touches the person's real hook
/// journal or reserves a seat in their real coordinator, and a
/// machine.toml there that refuses admission when the coordinator
/// cannot be reached — the scratch state directory holds no coordinator
/// socket, so it never can be.
fn probe_recorded_hook(command: &str) -> HookHealth {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "{}doctor-hook-probe-{}-{}",
        greenlift_core::paths::SCRATCH_PREFIX,
        std::process::id(),
        chrono::Utc::now().format("%Y%m%dT%H%M%S%f")
    )));
    let config_dir = scratch.0.join("config");
    let state_dir = scratch.0.join("state");
    stage_and_run(command, &config_dir, &state_dir)
}

/// The probe's scratch directory, removed when it drops.
///
/// A `Drop` and not a trailing `remove_dir_all`: this is the one place
/// `greenlift doctor` — production, running for a person — creates a
/// directory of this shape, and a trailing statement does not run if
/// anything above it panics. The tool that reports stranded scratch
/// directories should not be a source of them. It carries
/// `SCRATCH_PREFIX` so that if one does survive a kill, the same scan
/// counts it.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        // Best effort, and deliberately not reported: the probe's answer
        // is about the hook, and a directory that outlives it says
        // nothing about that answer.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Stage the scratch environment and run the command in it. Split out so
/// every way the staging can fail arrives as [`HookHealth::CouldNotExercise`]
/// carrying the reason, rather than being flattened into a verdict about
/// a hook that was never spawned.
fn stage_and_run(command: &str, config_dir: &Path, state_dir: &Path) -> HookHealth {
    for dir in [config_dir, state_dir] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            return HookHealth::CouldNotExercise {
                why: format!("could not create {}: {e}", dir.display()),
            };
        }
    }
    let machine_toml = config_dir.join("machine.toml");
    if let Err(e) = std::fs::write(
        &machine_toml,
        "schema_version = 1\n\n[admission]\non_coordinator_unreachable = \"refuse\"\n",
    ) {
        return HookHealth::CouldNotExercise {
            why: format!("could not write {}: {e}", machine_toml.display()),
        };
    }
    let mut process = shell_command(command);
    process.env(paths::CONFIG_DIR_ENV, config_dir);
    process.env(paths::STATE_DIR_ENV, state_dir);
    match greenlift_core::procs::run_with_timeout(
        process,
        Duration::from_secs(10),
        Some(hook_probe_payload()),
        None,
    ) {
        Ok(end) => hook_health_from_probe(&end),
        Err(e) => HookHealth::CouldNotExercise {
            why: format!("could not run it: {e}"),
        },
    }
}

/// A shell invocation of a recorded hook command string, the way Claude
/// Code itself launches one: `sh -c` on Unix, `cmd /C` on Windows.
#[cfg(unix)]
fn shell_command(command: &str) -> std::process::Command {
    let mut process = std::process::Command::new("sh");
    process.arg("-c").arg(command);
    process
}

#[cfg(windows)]
fn shell_command(command: &str) -> std::process::Command {
    let mut process = std::process::Command::new("cmd");
    process.args(["/C", command]);
    process
}

/// A settings file, among
/// [`crate::install::settings::settings_candidates`], that records a greenlift
/// `PreToolUse` command — carrying its text so both `hook-live` and
/// `hook-timeout` can read what they each need from it without a second
/// pass over the disk.
struct RecordedHook {
    label: &'static str,
    path: PathBuf,
    text: String,
}

/// What a scan of the merged settings files found — and what it could not
/// read. Kept apart because they answer different questions: `hooks` is
/// what is wired, `unreadable` is where that answer is incomplete, and
/// folding the second into "nothing wired" is the false absence this
/// finding exists to stop (#94).
struct RecordedScan {
    hooks: Vec<RecordedHook>,
    unreadable: Vec<(&'static str, PathBuf, String)>,
}

impl RecordedScan {
    /// What to append when a candidate could not be read. An absence
    /// concluded over a file nobody could open is not an absence — it is
    /// the false zero this scan exists to stop — so every finding that
    /// reports "nothing is wired" says this in the same breath.
    fn unreadable_note(&self) -> String {
        if self.unreadable.is_empty() {
            return String::new();
        }
        let listed: Vec<String> = self
            .unreadable
            .iter()
            .map(|(label, path, why)| format!("{} ({label}): {why}", path.display()))
            .collect();
        format!(
            " — but {} settings file(s) could not be read, so this is not a complete answer: {}",
            self.unreadable.len(),
            listed.join("; ")
        )
    }
}

/// Every candidate settings file that records a greenlift `PreToolUse`
/// command, in candidate order. Empty means nothing is wired; more than
/// one entry means Claude Code will run more than one handler on every
/// spawn — both findings below treat that as a case of its own rather
/// than silently picking the first.
fn recorded_hooks(roots: crate::install::settings::MergedRoots<'_>) -> RecordedScan {
    let mut hooks = Vec::new();
    let mut unreadable = Vec::new();
    for (label, path) in crate::install::settings::settings_candidates(roots) {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                if crate::install::settings::recorded_hook_command(&text).is_some() {
                    hooks.push(RecordedHook { label, path, text });
                }
            }
            // Absent is the ordinary case and records no hook.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            // Present and unreadable is NOT absent: it may record a hook
            // nobody can see, so it is carried rather than swallowed.
            Err(e) => unreadable.push((label, path, e.to_string())),
        }
    }
    RecordedScan { hooks, unreadable }
}

/// Names every settings file in `hooks`, for a finding detail that lets a
/// person see exactly which files to reconcile.
fn describe_hook_locations(hooks: &[RecordedHook]) -> String {
    hooks
        .iter()
        .map(|hook| format!("{} ({})", hook.path.display(), hook.label))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The hook cannot read its own handler timeout — nothing in a hook
/// payload carries it — so a hand-edited or stale settings.json silently
/// converts every capped spawn into a fail-open admission the moment the
/// recorded timeout stops covering the configured wait: the hook then
/// waits `queue_wait_secs` regardless, and the harness kills it before it
/// can withdraw and print, deciding nothing and running the agent anyway
/// (the false "expired hook fails open" SPEC §23 records). `doctor` is
/// the one place that CAN read both sides — the file and the machine
/// settings — so it is the one place that can catch it, as a FAILURE
/// rather than a warning: this is the one outcome the whole package
/// exists to prevent.
pub(super) fn hook_timeout_finding(
    roots: crate::install::settings::MergedRoots<'_>,
    admission: &greenlift_policy::policy::HookAdmissionSettings,
) -> Finding {
    let queue_wait = match admission.queue_behaviour() {
        greenlift_policy::policy::QueueBehaviour::RefuseImmediately => Duration::ZERO,
        greenlift_policy::policy::QueueBehaviour::WaitUpTo(wait) => wait,
    };
    let required = crate::install::settings::derived_pretooluse_timeout(queue_wait).as_secs();
    let scan = recorded_hooks(roots);
    match scan.hooks.as_slice() {
        [] => Finding {
            component: "hook-timeout",
            level: Level::Warn,
            detail: format!(
                "no greenlift command is recorded on PreToolUse in any settings file this \
                 repository can see, so there is no recorded timeout to check — see \
                 `hook-live`{}",
                scan.unreadable_note()
            ),
        },
        [hook] => {
            let timeout = crate::install::settings::recorded_pretooluse_timeout_secs(&hook.text)
                .expect("recorded_hooks only keeps files recorded_hook_command matched");
            match timeout {
                Some(timeout) if timeout >= required => Finding {
                    component: "hook-timeout",
                    level: Level::Ok,
                    detail: format!(
                        "{} records a PreToolUse timeout of {timeout}s, which covers the \
                         {required}s this machine's queue_wait_secs currently requires",
                        hook.path.display()
                    ),
                },
                Some(timeout) => Finding {
                    component: "hook-timeout",
                    level: Level::Fail,
                    detail: format!(
                        "{} records a PreToolUse timeout of {timeout}s, but this machine's \
                         queue_wait_secs now requires at least {required}s — an expired hook \
                         fails OPEN (SPEC §23), so a queued spawn can be admitted without \
                         greenlift ever deciding; run `greenlift install --claude --hooks --write` \
                         to correct it, or lower `queue_wait_secs` under `[admission]` in \
                         machine.toml",
                        hook.path.display()
                    ),
                },
                None => Finding {
                    component: "hook-timeout",
                    level: Level::Fail,
                    detail: format!(
                        "{} records a PreToolUse hook with no timeout field at all — Claude \
                         Code then waits for it indefinitely (300s measured, and nothing \
                         suggests that is a ceiling), which is worse than any recorded number; \
                         run `greenlift install --claude --hooks --write` to add one",
                        hook.path.display()
                    ),
                },
            }
        }
        many => Finding {
            component: "hook-timeout",
            level: Level::Warn,
            detail: format!(
                "a greenlift command is recorded on PreToolUse in more than one settings file — \
                 {} — see `hook-live`",
                describe_hook_locations(many)
            ),
        },
    }
}

/// Whether every settings file that records a greenlift hook wires the
/// current set: the tool matcher `Agent|Task` and no `WorktreeCreate`
/// handler. A file the greenlift that ran native workers through the hook
/// wrote still has the `SendMessage` matcher and a `WorktreeCreate`
/// handler with no code behind it, which breaks Claude Code's own
/// isolated agents; nothing is said when no file records a hook, because
/// `hook-live` already says so.
pub(super) fn hook_wiring_finding(
    roots: crate::install::settings::MergedRoots<'_>,
) -> Option<Finding> {
    let scan = recorded_hooks(roots);
    let stale: Vec<RecordedHook> = scan
        .hooks
        .into_iter()
        .filter(|hook| !crate::install::settings::wiring_is_current(&hook.text))
        .collect();
    if !stale.is_empty() {
        return Some(Finding {
            component: "hook-wiring",
            level: Level::Warn,
            detail: format!(
                "{} still has greenlift's SendMessage matcher or its WorktreeCreate entry, which \
                 the plugin replaced and which stops Claude Code's own isolated agents from \
                 getting their worktrees; run `greenlift install --claude --hooks --write`",
                describe_hook_locations(&stale)
            ),
        });
    }
    None
}

/// `greenlift doctor` exercising the live hook (SPEC criteria), checked
/// against every settings file Claude Code merges — see
/// [`crate::install::settings::settings_candidates`]. It spawns nothing but
/// the hook binary itself.
pub(super) fn hook_live_finding(roots: crate::install::settings::MergedRoots<'_>) -> Finding {
    let scan = recorded_hooks(roots);
    match scan.hooks.as_slice() {
        [] => Finding {
            component: "hook-live",
            level: Level::Warn,
            detail: format!(
                "no greenlift command is recorded on PreToolUse in any settings file this \
                 repository can see — wire it with \
                 `greenlift install --claude --hooks --write`{}",
                scan.unreadable_note()
            ),
        },
        [hook] => {
            let command = crate::install::settings::recorded_hook_command(&hook.text)
                .expect("recorded_hooks only keeps files recorded_hook_command matched");
            match probe_recorded_hook(&command) {
                HookHealth::Refused => Finding {
                    component: "hook-live",
                    level: Level::Ok,
                    detail: format!(
                        "recorded in {} and exercised: it refused a fixture spawn against an \
                         unreachable coordinator, as configured",
                        hook.path.display()
                    ),
                },
                HookHealth::RecordedButDidNotRefuse { how } => Finding {
                    component: "hook-live",
                    level: Level::Fail,
                    detail: format!(
                        "recorded in {} as `{command}`, but exercising it with a fixture spawn \
                         against an unreachable coordinator did not produce a deny ({how}) — \
                         this hook is wired in and enforces nothing",
                        hook.path.display()
                    ),
                },
                // Not a verdict on the hook: doctor could not run it, and
                // says so. Reporting this as "enforces nothing" would be a
                // claim about a run that never happened.
                HookHealth::CouldNotExercise { why } => Finding {
                    component: "hook-live",
                    level: Level::Warn,
                    detail: format!(
                        "recorded in {} as `{command}`, but it could not be exercised, so \
                         whether it refuses is unknown: {why}",
                        hook.path.display()
                    ),
                },
            }
        }
        many => Finding {
            component: "hook-live",
            level: Level::Fail,
            detail: format!(
                "a greenlift command is recorded on PreToolUse in more than one settings file — \
                 {} — Claude Code merges them and fires every one on every spawn, each asking \
                 the coordinator; remove all but one",
                describe_hook_locations(many)
            ),
        },
    }
}

/// Whether the greenlift plugin is installed in Claude Code, enabled, and at
/// this greenlift's version. The plugin is the only way a run starts, so an
/// absent, disabled or stale one is the first thing to fix. `listed` is
/// what `claude plugin list --json` said.
pub fn plugin_finding(
    listed: Result<crate::install::plugin::Installed, crate::install::plugin::PluginError>,
) -> Finding {
    use crate::install::plugin::{version, Installed, PLUGIN_ID};
    let fix = "run `greenlift install --claude --write`";
    let warn = |detail: String| (Level::Warn, detail);
    let (level, detail) = match listed {
        Err(e) => warn(format!("cannot tell whether {PLUGIN_ID} is installed: {e}")),
        Ok(Installed::No) => warn(format!(
            "{PLUGIN_ID} is not installed in Claude Code — {fix}"
        )),
        Ok(Installed::Yes { enabled: false, .. }) => {
            warn(format!("{PLUGIN_ID} is installed but disabled — {fix}"))
        }
        Ok(Installed::Yes {
            version: installed,
            enabled: true,
        }) => match installed == version() {
            true => (
                Level::Ok,
                format!("{PLUGIN_ID} {installed} is installed and enabled"),
            ),
            false => warn(format!(
                "{PLUGIN_ID} is at {installed}, this greenlift is {} — {fix}",
                version()
            )),
        },
    };
    Finding {
        component: "plugin",
        level,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A settings.json whose recorded timeout no longer covers the
    /// configured wait is a FAILURE, not a warning — the one outcome
    /// this whole package exists to prevent (SPEC §23: an expired hook
    /// fails open).
    #[test]
    fn hook_timeout_finding_fails_when_the_recorded_timeout_falls_short() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-timeout-short");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        std::fs::write(
            claude_dir.join("settings.json"),
            serde_json::json!({
                "hooks": {
                    "PreToolUse": [
                        {"matcher": "Agent|Task", "hooks": [
                            {"type": "command", "command": "/opt/greenlift/bin/greenlift hook", "timeout": 3}
                        ]}
                    ]
                }
            })
            .to_string(),
        )
        .expect("write");

        let admission = greenlift_policy::policy::HookAdmissionSettings {
            queue_wait_secs: 30,
            ..Default::default()
        };
        let finding = hook_timeout_finding(merged_roots(&dir, None), &admission);
        assert_eq!(finding.level, Level::Fail, "{}", finding.detail);
        assert!(finding.detail.contains("3s"), "{}", finding.detail);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A recorded timeout that covers the currently configured wait is
    /// `Ok`.
    #[test]
    fn hook_timeout_finding_is_ok_when_the_recorded_timeout_covers_the_wait() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-timeout-ok");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        let admission = greenlift_policy::policy::HookAdmissionSettings {
            queue_wait_secs: 2,
            ..Default::default()
        };
        let required = crate::install::settings::derived_pretooluse_timeout(
            match admission.queue_behaviour() {
                greenlift_policy::policy::QueueBehaviour::WaitUpTo(wait) => wait,
                greenlift_policy::policy::QueueBehaviour::RefuseImmediately => Duration::ZERO,
            },
        )
        .as_secs();
        std::fs::write(
            claude_dir.join("settings.json"),
            serde_json::json!({
                "hooks": {
                    "PreToolUse": [
                        {"matcher": "Agent|Task", "hooks": [
                            {"type": "command", "command": "/opt/greenlift/bin/greenlift hook", "timeout": required}
                        ]}
                    ]
                }
            })
            .to_string(),
        )
        .expect("write");

        let finding = hook_timeout_finding(merged_roots(&dir, None), &admission);
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A greenlift command recorded ONLY in `settings.local.json` — the file
    /// the old `find_map` over `.claude/settings.json` then `$HOME` could
    /// never see (issue #94) — is found and exercised exactly as one in
    /// the project's own `settings.json` would be.
    #[cfg(unix)]
    #[test]
    fn hook_live_finding_finds_and_exercises_a_hook_recorded_only_in_the_local_settings_file() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-live-local-only");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        let deny = serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": "no",
            }
        })
        .to_string();
        let deny_file = dir.join("deny.json");
        std::fs::write(&deny_file, &deny).expect("write deny fixture");
        let command = format!("cat {}; : hook", deny_file.display());
        std::fs::write(
            claude_dir.join("settings.local.json"),
            serde_json::json!({
                "hooks": {
                    "PreToolUse": [
                        {"matcher": "Agent|Task", "hooks": [
                            {"type": "command", "command": command}
                        ]}
                    ]
                }
            })
            .to_string(),
        )
        .expect("write");

        let finding = hook_live_finding(merged_roots(&dir, None));
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
        assert!(
            finding.detail.contains("settings.local.json"),
            "{}",
            finding.detail
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The same file, for the timeout check: a stale timeout recorded
    /// only in `settings.local.json` is still caught.
    #[test]
    fn hook_timeout_finding_reads_a_timeout_recorded_only_in_the_local_settings_file() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-timeout-local-only");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        std::fs::write(
            claude_dir.join("settings.local.json"),
            serde_json::json!({
                "hooks": {
                    "PreToolUse": [
                        {"matcher": "Agent|Task", "hooks": [
                            {"type": "command", "command": "/opt/greenlift/bin/greenlift hook", "timeout": 3}
                        ]}
                    ]
                }
            })
            .to_string(),
        )
        .expect("write");

        let admission = greenlift_policy::policy::HookAdmissionSettings {
            queue_wait_secs: 30,
            ..Default::default()
        };
        let finding = hook_timeout_finding(merged_roots(&dir, None), &admission);
        assert_eq!(finding.level, Level::Fail, "{}", finding.detail);
        assert!(
            finding.detail.contains("settings.local.json"),
            "{}",
            finding.detail
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Two settings files recording a greenlift command is a finding of its
    /// own, not a silent pass on the first one found: Claude Code merges
    /// them and runs both on every spawn.
    #[test]
    fn hook_live_finding_fails_when_more_than_one_settings_file_records_a_hook() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-live-duplicate");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        let entry = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": "/opt/greenlift/bin/greenlift hook"}
                    ]}
                ]
            }
        })
        .to_string();
        std::fs::write(claude_dir.join("settings.json"), &entry).expect("write");
        std::fs::write(claude_dir.join("settings.local.json"), &entry).expect("write");

        let finding = hook_live_finding(merged_roots(&dir, None));
        assert_eq!(finding.level, Level::Fail, "{}", finding.detail);
        assert!(
            finding.detail.contains("settings.json"),
            "{}",
            finding.detail
        );
        assert!(
            finding.detail.contains("settings.local.json"),
            "{}",
            finding.detail
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Same duplicate, from the timeout side: it defers to `hook-live`
    /// rather than picking one of the two files to check.
    #[test]
    fn hook_timeout_finding_warns_when_more_than_one_settings_file_records_a_hook() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-timeout-duplicate");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        let entry = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": "/opt/greenlift/bin/greenlift hook", "timeout": 60}
                    ]}
                ]
            }
        })
        .to_string();
        std::fs::write(claude_dir.join("settings.json"), &entry).expect("write");
        std::fs::write(claude_dir.join("settings.local.json"), &entry).expect("write");

        let admission = greenlift_policy::policy::HookAdmissionSettings::default();
        let finding = hook_timeout_finding(merged_roots(&dir, None), &admission);
        assert_eq!(finding.level, Level::Warn, "{}", finding.detail);
        assert!(
            finding.detail.contains("more than one"),
            "{}",
            finding.detail
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hook_wiring_finding_flags_the_native_hook_wiring_and_accepts_the_current_set() {
        let dir = greenlift_core::test_support::temp_dir("doctor-hook-wiring");
        let claude_dir = dir.join(".claude");
        std::fs::create_dir_all(&claude_dir).expect("mkdir");
        let settings = claude_dir.join("settings.json");
        let command = "/opt/greenlift/bin/greenlift hook";
        let greenlift = serde_json::json!([{"type": "command", "command": command}]);
        let stale = [
            // The SendMessage matcher of the hook-side native path.
            serde_json::json!({"hooks": {
                "PreToolUse": [{"matcher": "Agent|Task|SendMessage", "hooks": greenlift}]
            }}),
            // The current matcher with greenlift's WorktreeCreate entry left.
            serde_json::json!({"hooks": {
                "PreToolUse": [{"matcher": "Agent|Task", "hooks": greenlift}],
                "WorktreeCreate": [{"hooks": greenlift}]
            }}),
        ];
        for old in stale {
            std::fs::write(&settings, old.to_string()).expect("write");
            let finding = hook_wiring_finding(merged_roots(&dir, None)).expect("a finding");
            assert_eq!(finding.level, Level::Warn, "{}", finding.detail);
            assert!(
                finding.detail.contains("greenlift install --claude"),
                "{}",
                finding.detail
            );
        }

        let mut current = serde_json::json!({});
        crate::install::settings::apply_hooks(
            &mut current,
            std::path::Path::new("/opt/greenlift/bin/greenlift"),
            Duration::from_secs(2),
        );
        std::fs::write(&settings, current.to_string()).expect("write");
        assert!(hook_wiring_finding(merged_roots(&dir, None)).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn probe_end(
        ended: greenlift_core::procs::Ended,
        stdout: &str,
    ) -> greenlift_core::procs::ProcessEnd {
        greenlift_core::procs::ProcessEnd {
            ended,
            stdout: stdout.to_string(),
            stderr: String::new(),
            group: greenlift_core::procs::GroupKill::NothingLeft,
            captured: greenlift_core::procs::Captured::Complete,
        }
    }

    /// The outcomes doctor must tell apart: exit non-zero is never read
    /// as a refusal (a broken hook and a refusing hook must not look the
    /// same), a zero exit with no deny payload is the dead guard rather
    /// than a pass, and each non-refusal carries HOW it ended, because
    /// "timed out" and "exit 0, said nothing" send a person to different
    /// places.
    #[test]
    fn hook_health_from_probe_requires_both_a_clean_exit_and_a_deny_payload() {
        use greenlift_core::procs::Ended;

        let deny = serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": "no",
            }
        })
        .to_string();
        assert_eq!(
            hook_health_from_probe(&probe_end(Ended::Exited(0), &deny)),
            HookHealth::Refused
        );
        assert_eq!(
            hook_health_from_probe(&probe_end(Ended::Exited(1), &deny)),
            HookHealth::RecordedButDidNotRefuse {
                how: "exit 1".to_string()
            },
            "a non-zero exit is never read as a refusal"
        );
        assert_eq!(
            hook_health_from_probe(&probe_end(Ended::Exited(0), "")),
            HookHealth::RecordedButDidNotRefuse {
                how: "exit 0".to_string()
            },
            "exit zero with nothing printed is a dead guard, not a pass"
        );
        assert_eq!(
            hook_health_from_probe(&probe_end(Ended::TimedOut, &deny)),
            HookHealth::RecordedButDidNotRefuse {
                how: "timed out".to_string()
            },
            "a hook that hung is reported as having hung, not as having said nothing"
        );
    }

    /// An exercise that could not be staged is `CouldNotExercise`, never
    /// the dead-guard verdict: doctor may only report what the hook did
    /// when the hook actually ran. Staged deterministically by putting a
    /// FILE where the scratch config directory has to go, so
    /// `create_dir_all` cannot succeed.
    #[test]
    fn an_exercise_that_could_not_be_staged_is_not_reported_as_a_dead_guard() {
        let base = greenlift_core::test_support::temp_dir("doctor-hook-unstageable");
        let blocked = base.join("config");
        std::fs::write(&blocked, "not a directory").expect("write");

        let health = stage_and_run("true", &blocked, &base.join("state"));
        match &health {
            HookHealth::CouldNotExercise { why } => {
                assert!(why.contains("could not create"), "{why}");
            }
            other => panic!("staging failed, so nothing ran: {other:?}"),
        }
        std::fs::remove_dir_all(&base).ok();
    }

    /// A recorded command that does not exist must not come back
    /// `Refused`. A shell reports it as exit 127 rather than a spawn
    /// failure, so which of the two remaining outcomes it lands in is a
    /// fact about the platform's shell; what is asserted here is the part
    /// that is greenlift's promise — it never reads as a working guard.
    #[test]
    fn a_command_that_does_not_exist_never_reads_as_a_refusal() {
        let health = probe_recorded_hook("/nonexistent/greenlift-does-not-exist hook");
        assert_ne!(
            health,
            HookHealth::Refused,
            "a command that does not exist cannot have refused anything"
        );
    }

    #[test]
    fn leftover_hook_worktree_records_are_named_and_none_when_absent() {
        let dir = std::env::temp_dir().join(format!("greenlift-hookwt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        assert!(hook_worktrees_finding(&dir).is_none());
        std::fs::create_dir_all(dir.join("hook-worktrees").join("session-1")).expect("records");
        let finding = hook_worktrees_finding(&dir).expect("a finding");
        assert_eq!(finding.component, "hook-worktrees");
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("worktree-agent-*"),
            "{}",
            finding.detail
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn plugin_listed(version: &str, enabled: bool) -> crate::install::plugin::Installed {
        crate::install::plugin::Installed::Yes {
            version: version.to_string(),
            enabled,
        }
    }

    #[test]
    fn the_plugin_is_ok_when_enabled_at_this_greenlift_version() {
        let finding = plugin_finding(Ok(plugin_listed(crate::install::plugin::version(), true)));
        assert_eq!(finding.component, "plugin");
        assert_eq!(finding.level, Level::Ok);
        assert!(
            finding.detail.contains("greenlift@greenlift-local"),
            "{finding:?}"
        );
    }

    #[test]
    fn the_plugin_warns_with_the_fix_when_absent_disabled_or_stale() {
        use crate::install::plugin::{Installed, PluginError};
        let current = crate::install::plugin::version();
        for (listed, says) in [
            (Ok(Installed::No), "not installed"),
            (Ok(plugin_listed(current, false)), "disabled"),
            (Ok(plugin_listed("0.0.1", true)), "is at 0.0.1"),
            (
                Err(PluginError::Unreadable("nope".into())),
                "cannot tell whether",
            ),
        ] {
            let finding = plugin_finding(listed);
            assert_eq!(finding.level, Level::Warn, "{says}: {finding:?}");
            assert!(finding.detail.contains(says), "{says}: {finding:?}");
            assert!(
                finding.detail.contains("greenlift install --claude")
                    || says == "cannot tell whether",
                "{says}: {finding:?}"
            );
        }
    }
}
