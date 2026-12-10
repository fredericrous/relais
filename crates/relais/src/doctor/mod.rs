//! Environment diagnosis (SPEC §3: `relais doctor`).
//!
//! Checks the directories in effect, git, the Claude Code binary and its
//! capability report, the greentopo/amont/greenbelay integrations *at the
//! modes this repository declares*, policy files, the ledger, the
//! artifact registry and the coordinator socket. Findings distinguish
//! hard blockers from warnings; nothing here repairs anything by itself,
//! and a missing optional integration is reported, not counted as fine.
//!
//! Doctor is also where the product admits what it does not do: a turn
//! ceiling the installed harness cannot take, and the standing of the
//! `[trials]` envelope — off, or on with what it will and will not draw.

pub mod state_health;

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::runner::live_trial;
use greenlift_core::orchestration::PriceTable;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_policy::backend::Capabilities;
use greenlift_policy::catalog::{self, Admissible, EffortCatalog, EffortSet, Fact};
use greenlift_policy::policy::{
    Dependency, DependencyMode, EffortId, EffortSettings, MachineSettings, ModelProfile,
    RepoPolicy, TrialEnvelope,
};
use greenlift_routing::learn::drift::{alias_switches, AliasSwitch};

/// How bad one finding is. An enum rather than a string plus a parallel
/// `ok` flag: the two disagreed (an `ok: true` line at `warn`, an
/// `ok: false` one at `ok`), and `render` fell through `_ => "✗"` for
/// anything it did not recognise while `failed()` compared against the
/// literal `"fail"` — so a typo would have been rendered as a blocker and
/// counted as a pass (C5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Checked, and nothing to do.
    Ok,
    /// A gap worth seeing. Never counted as a pass, never a blocker.
    Warn,
    /// Execution is blocked until this is fixed.
    Fail,
}

impl Level {
    /// The mark `render` prints, one per variant.
    pub fn mark(self) -> &'static str {
        match self {
            Level::Ok => "✓",
            Level::Warn => "!",
            Level::Fail => "✗",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub component: &'static str,
    pub level: Level,
    pub detail: String,
}

impl Finding {
    /// Whether this finding is a passed check. Derived from `level`, not
    /// stored beside it: one of the two used to be wrong.
    pub fn ok(&self) -> bool {
        self.level == Level::Ok
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub findings: Vec<Finding>,
}

impl DoctorReport {
    pub fn failed(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.level == Level::Fail)
    }

    pub fn render(&self) -> String {
        let mut out = String::from("relais doctor\n");
        for finding in &self.findings {
            let mut lines = finding.detail.lines();
            out.push_str(&format!(
                " {} {:<12} {}\n",
                finding.level.mark(),
                finding.component,
                lines.next().unwrap_or_default()
            ));
            // A detail of several lines lines up under its first, so the
            // block reads as one finding and no line outgrows 80 columns.
            for line in lines {
                match line.is_empty() {
                    true => out.push('\n'),
                    false => out.push_str(&format!("{:16}{line}\n", "")),
                }
            }
        }
        if self.failed() {
            out.push_str("\nfix the ✗ findings before running tasks\n");
        }
        out
    }
}

/// One PATH lookup for the whole crate, so `doctor` agrees with the
/// backend's own discovery about what is installed — extension suffixes
/// on Windows included (audit C2).
fn binary_on_path(name: &str) -> Option<std::path::PathBuf> {
    greenlift_policy::tooling::which(name)
}

fn check_command(name: &str, args: &[&str], findings: &mut Vec<Finding>, component: &'static str) {
    match binary_on_path(name) {
        None => findings.push(Finding {
            component,
            level: Level::Fail,
            detail: format!("`{name}` is not on PATH"),
        }),
        Some(binary) => {
            let output = std::process::Command::new(&binary).args(args).output();
            match output {
                Ok(output) if output.status.success() => findings.push(Finding {
                    component,
                    level: Level::Ok,
                    detail: format!(
                        "`{}` — {}",
                        binary.to_string_lossy(),
                        String::from_utf8_lossy(&output.stdout).trim()
                    ),
                }),
                Ok(_) => findings.push(Finding {
                    component,
                    level: Level::Fail,
                    detail: format!("`{name}` exists but failed to run"),
                }),
                Err(e) => findings.push(Finding {
                    component,
                    level: Level::Fail,
                    detail: format!("`{name}` could not be launched: {e}"),
                }),
            }
        }
    }
}

/// One integration, judged at the mode the repository declared for it
/// (SPEC §5). A missing *required* integration blocks execution, so it
/// is a ✗; a missing *optional* one is a gap that appears explicitly and
/// is never counted as a passed check; `off` is not probed at all, and
/// the line says so rather than leaving the reader to guess.
///
/// `available`, `not_runnable` (the binary is found in some form but is
/// not a runnable file: a dangling link, a directory) and `version` are
/// injected so the rules are testable without a binary on PATH.
pub(crate) fn integration_finding(
    name: &str,
    component: &'static str,
    dependency: Option<&Dependency>,
    available: &dyn Fn(&str) -> bool,
    not_runnable: &dyn Fn(&str) -> Option<std::path::PathBuf>,
    version: &dyn Fn(&str) -> Option<String>,
) -> Finding {
    let Some(dependency) = dependency else {
        return Finding {
            component,
            level: Level::Ok,
            detail: format!("not declared in [integrations]; `{component}` is not checked"),
        };
    };
    let bin = dependency
        .bin()
        .map(str::to_string)
        .unwrap_or_else(|| greenlift_policy::tooling::default_bin(name).to_string());
    let mode = dependency.mode();
    let missing_name = format!("`{bin}`");
    // Installed, at whichever mode asked for it.
    let present = |mode: DependencyMode| Finding {
        component,
        level: Level::Ok,
        detail: match version(&bin) {
            Some(version) => format!("{} — `{bin}` {version}", mode_word(mode)),
            None => format!(
                "{} — `{bin}` is on PATH but would not answer `--version`",
                mode_word(mode)
            ),
        },
    };
    // Exhaustive over the mode: `off` is not probed at all, and the two
    // remaining modes differ only in what a missing binary means.
    match mode {
        DependencyMode::Off => Finding {
            component,
            level: Level::Ok,
            detail: format!("declared `off` in [integrations]; `{bin}` is not checked"),
        },
        DependencyMode::Required if available(&bin) => present(mode),
        // Found but not a runnable file (a dangling link, a directory): the
        // run's own blocker sentence, so the two never disagree.
        DependencyMode::Required => match not_runnable(&bin) {
            Some(found) => Finding {
                component,
                level: Level::Fail,
                detail: greenlift_policy::tooling::not_runnable_detail(name, &bin, &found),
            },
            None => Finding {
                component,
                level: Level::Fail,
                detail: format!(
                    "required by [integrations] and {missing_name} is not on PATH; every run \
                     is blocked on it: install {missing_name}, or set [integrations] {name} = \
                     \"optional\" in relais.toml"
                ),
            },
        },
        DependencyMode::Optional if available(&bin) => present(mode),
        // Reported as a gap, never as a pass.
        DependencyMode::Optional => Finding {
            component,
            level: Level::Warn,
            detail: match not_runnable(&bin) {
                Some(found) => format!(
                    "optional and {missing_name} is found at `{}` but it is not a runnable file; \
                     its checks are a reported gap, not a pass; reinstall {missing_name} to run them",
                    found.display()
                ),
                None => format!(
                    "optional and {missing_name} is not on PATH; its checks are a reported gap, \
                     not a pass"
                ),
            },
        },
    }
}

fn mode_word(mode: DependencyMode) -> &'static str {
    match mode {
        DependencyMode::Required => "required",
        DependencyMode::Optional => "optional",
        DependencyMode::Off => "off",
    }
}

/// The Claude Code line, including what the harness can and cannot
/// enforce. Split out so the capability text is testable against a fake
/// `--help`. A version outside the range the relais plugin is tested on is
/// a failure: `relais run` refuses it with the same words.
pub(crate) fn claude_code_finding(caps: &Capabilities) -> Finding {
    if let Some(refusal) = greenlift_core::native::unsupported_claude_code(caps.version.as_deref())
    {
        return Finding {
            component: "claude-code",
            level: Level::Fail,
            detail: format!("{refusal}; relais run refuses it"),
        };
    }
    let mut detail = format!("version {}", caps.version.as_deref().unwrap_or("?"));
    if !caps.supports_model {
        detail.push_str("; WARNING: --model not advertised in --help");
    }
    if !caps.supports_output_format_json {
        detail.push_str("; WARNING: --output-format json not advertised");
    }
    detail.push_str("; ");
    detail.push_str(caps.turn_ceiling().describe());
    Finding {
        component: "claude-code",
        level: if caps.supports_model {
            Level::Ok
        } else {
            Level::Warn
        },
        detail,
    }
}

/// Columns a finding's detail may use: `render` puts 16 of the 80 in
/// front of it.
pub(super) const DETAIL_COLUMNS: usize = 62;

/// Every model the repo policy names, once, in tier order.
pub fn policy_models(policy: &RepoPolicy) -> Vec<String> {
    let mut models: Vec<String> = Vec::new();
    for profile in policy.models.values() {
        if !models.contains(&profile.id) {
            models.push(profile.id.clone());
        }
    }
    models
}

/// What the `sandbox` finding says when machine.toml still has a
/// `[sandbox]` section: relais keeps no OS sandbox of its own, so the
/// section is parsed and ignored. One line, so the sentence reads whole.
const SANDBOX_NOT_READ: &str = "[sandbox] in machine.toml is no longer read: relais dispatches \
     run as native agents under Claude Code's own sandbox";

/// The `sandbox` finding for a machine.toml that has `[sandbox]`, and none
/// for one that does not.
pub(crate) fn sandbox_finding(settings: &MachineSettings) -> Option<Finding> {
    settings.sandbox.as_ref().map(|_| Finding {
        component: "sandbox",
        level: Level::Warn,
        detail: SANDBOX_NOT_READ.to_string(),
    })
}

/// The `hook-worktrees` finding: records the former `WorktreeCreate` hook
/// (before the relais plugin) kept of the default worktrees it made, which
/// nothing reads or cleans any more. None when the directory is absent.
pub(crate) fn hook_worktrees_finding(state_dir: &Path) -> Option<Finding> {
    let dir = state_dir.join("hook-worktrees");
    dir.is_dir().then(|| Finding {
        component: "hook-worktrees",
        level: Level::Warn,
        detail: format!(
            "{} holds records of default worktrees relais's former WorktreeCreate hook \
             made; nothing reads them now. Remove the directory, and any leftover \
             `worktree-agent-*` worktree and branch (`git worktree list`, `git worktree \
             remove`, `git branch -D`) in the repositories they name",
            dir.display()
        ),
    })
}

/// What the `permissions` finding says when machine.toml still has
/// `[permissions] allowed_tools`: a native agent uses the tools its agent
/// definition names, so the key is parsed and ignored.
const ALLOWED_TOOLS_NOT_READ: &str = "[permissions] allowed_tools in machine.toml is no longer \
     read: native agents use the tools their agent definition names and the session's permissions";

/// The `permissions` finding for a machine.toml that has `allowed_tools`,
/// and none for one that does not.
pub(crate) fn permissions_finding(settings: &MachineSettings) -> Option<Finding> {
    settings
        .permissions
        .allowed_tools
        .as_ref()
        .map(|_| Finding {
            component: "permissions",
            level: Level::Warn,
            detail: ALLOWED_TOOLS_NOT_READ.to_string(),
        })
}

/// Why a slot directory cannot be used: the two questions the run asks of
/// the slots crate before it queues (`verify::heavy`).
fn unusable_slot_dir(dir: &std::path::Path) -> Option<String> {
    if !greenharness_slots::SUPPORTED {
        return Some("host slots need flock, which this platform does not have".to_string());
    }
    greenharness_slots::safe_dir(dir).err()
}

/// The finding for host slots that are on by setting and cannot be used: an
/// unsupported platform or an unsafe slot directory, where heavy work runs
/// unqueued without anyone having chosen it. `problem` judges the directory
/// ([`unusable_slot_dir`]). A deliberate off (an environment
/// variable, git config, machine.toml `0`, or `shared_host_slots = "off"`)
/// gives none.
pub(crate) fn slots_unavailable_finding(
    settings: &MachineSettings,
    host: &greenharness_slots::host::HostSizing,
    problem: impl Fn(&std::path::Path) -> Option<String>,
) -> Option<Finding> {
    let plan = greenlift_verify::verify::host_plan(host, settings.resources.host_slots);
    plan.slots.sizing()?;
    let dir = match settings.resources.shared_host_slots.as_deref() {
        Some("off") => return None,
        Some(dir) => std::path::PathBuf::from(dir),
        None => greenharness_slots::dir(),
    };
    problem(&dir).map(|why| Finding {
        component: "heavy",
        level: Level::Warn,
        detail: format!(
            "host slots are on but cannot be used ({why}); heavy work runs unqueued behind \
             other jobs on this machine. Fix: make {} private to your user (mode 0700), or \
             set `shared_host_slots = \"off\"` to choose no host queue",
            dir.display()
        ),
    })
}

/// The `heavy` findings:
/// - how many heavy-command tokens the machine hands out
///   (`max_heavy_commands`, else a quarter of the logical cores, at least
///   one), and the host slots every heavy job queues on (greengate's
///   directory unless `[resources] shared_host_slots` names another or says
///   `"off"`): information;
/// - how many jobs a command of weight 1 runs at a time, in words, from the
///   same rule the admission applies ([`greenlift_verify::verify::host_share`]):
///   information;
/// - a `host_slots` in machine.toml, deprecated: a warning that says which
///   value is in effect;
/// - what the host key resolution found wrong, and `legacy` rows: warnings.
///
/// `legacy` is what [`legacy_host_rows`] read: the `amont.hostSlots` /
/// `amont.hostCores` rows greengate 4.0 no longer reads, or the failure of
/// that read (SPEC §23, greengate ADR-0021).
pub(crate) fn heavy_findings(
    settings: &MachineSettings,
    logical_cores: u32,
    host: &greenharness_slots::host::HostSizing,
    legacy: &Result<Vec<(String, String)>, LegacyReadError>,
) -> Vec<Finding> {
    use greenharness_slots::Sizing;
    use greenlift_verify::verify::{HostSlots, Placement};
    let configured = settings.concurrency.max_heavy_commands;
    let cap = greenlift_verify::verify::heavy_cap(configured, logical_cores);
    let plan = greenlift_verify::verify::host_plan(host, settings.resources.host_slots);
    let source = if configured.is_some() {
        "machine.toml"
    } else {
        "a quarter of the cores"
    };
    let shared = settings.resources.shared_host_slots.as_deref();
    let queue = match (shared, &plan.slots) {
        (Some("off"), _) => "no shared host slots (the coordinator queue only)".to_string(),
        (_, HostSlots::Off(by)) => format!(
            "no shared host slots: {} turns them off. Fix: {}",
            by.setting(),
            by.fix()
        ),
        (dir, HostSlots::On(sizing)) => format!(
            "shared host slots in {}, {}",
            dir.map_or_else(
                || greenharness_slots::dir().display().to_string(),
                str::to_string
            ),
            match sizing {
                Sizing::Fixed(n) => format!("{n} fixed"),
                Sizing::Auto => "sized from the load".to_string(),
            }
        ),
    };
    let placement = Placement::from_held(shared != Some("off") && plan.slots.sizing().is_some());
    let (shares, counted) =
        greenlift_verify::verify::host_share(plan.machine, plan.slots.sizing(), placement, cap);
    let jobs = greenlift_verify::verify::parallelism(1, plan.machine.cores, shares);
    let mut findings = vec![
        Finding {
            component: "heavy",
            level: Level::Ok,
            detail: format!("max_heavy_commands {cap} ({source}); {queue}"),
        },
        Finding {
            component: "heavy",
            level: Level::Ok,
            detail: format!(
                "a weight-1 command runs {jobs} job{} at a time: {} cores shared by {shares} {}",
                if jobs == 1 { "" } else { "s" },
                plan.machine.cores,
                match counted {
                    Placement::UnderHostSlot => "host slots",
                    Placement::CoordinatorOnly => "coordinator tokens",
                },
            ),
        },
    ];
    if let Some(n) = settings.resources.host_slots {
        use greenharness_slots::host::Source;
        let greengate = match host.slots.value {
            None => "off".to_string(),
            Some(Sizing::Auto) => "auto".to_string(),
            Some(Sizing::Fixed(m)) => m.to_string(),
        };
        let (relais_uses, note) = if host.slots.source == Source::Env {
            (
                greengate.clone(),
                format!("{} wins over it", greenharness_slots::host::SLOTS_ENV),
            )
        } else if n == 0 {
            ("off".to_string(), "it wins".to_string())
        } else {
            (n.to_string(), "it wins".to_string())
        };
        findings.push(Finding {
            component: "heavy",
            level: Level::Warn,
            detail: format!(
                "[resources] host_slots = {n} is deprecated ({note}): relais uses {relais_uses}, \
                 greengate uses {greengate}. Fix: remove host_slots from machine.toml"
            ),
        });
    }
    findings.extend(plan.warnings.iter().map(|warning| Finding {
        component: "heavy",
        level: Level::Warn,
        detail: warning.replace("\n  Fix:", ". Fix:"),
    }));
    match legacy {
        Ok(rows) => findings.extend(legacy_host_key_findings(rows)),
        Err(why) => findings.push(Finding {
            component: "heavy",
            level: Level::Warn,
            detail: format!(
                "the --global git config could not be read for old amont.host* keys: {why}. \
                 Fix: run git config --global --list to see the error"
            ),
        }),
    }
    findings
}

/// One warning per `amont.hostSlots` / `amont.hostCores` in `--global`
/// config, given as `(key, value)` rows with the key lowercased: greengate
/// 4.0 reads only the `greengate.*` names, and relais reads them through the
/// same crate, so the old rows are ignored until `greengate migrate
/// --global` moves them. The key is shown as a person spells it.
pub(crate) fn legacy_host_key_findings(rows: &[(String, String)]) -> Vec<Finding> {
    rows.iter()
        .filter_map(|(key, value)| {
            let (old, new) = match key.as_str() {
                "amont.hostslots" => ("amont.hostSlots", "greengate.hostSlots"),
                "amont.hostcores" => ("amont.hostCores", "greengate.hostCores"),
                _ => return None,
            };
            Some(Finding {
                component: "heavy",
                level: Level::Warn,
                detail: format!(
                    "{old} = {value} in git config --global is ignored: greengate 4.0 and relais \
                     read {new}. Fix: greengate migrate --global"
                ),
            })
        })
        .collect()
}

/// git could not answer for the `--global` config: its exit code (`None`
/// on a signal) and what it wrote on stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LegacyReadError {
    pub(crate) code: Option<i32>,
    pub(crate) stderr: String,
}

impl std::fmt::Display for LegacyReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.code {
            Some(code) => write!(f, "git exited {code} ({})", self.stderr),
            None => write!(f, "git exited on a signal ({})", self.stderr),
        }
    }
}

/// The `amont.hostSlots` / `amont.hostCores` rows of `--global` git config,
/// as `(key lowercased, value)`, from `git config --get-regexp`'s exit code
/// and output: 0 is rows, 1 is none set. Any other exit is an `Err` naming
/// it (an unreadable config would otherwise hide the keys). A missing `git`
/// is no rows, not a finding: relais runs without one.
fn legacy_host_rows() -> Result<Vec<(String, String)>, LegacyReadError> {
    let Ok(out) = std::process::Command::new("git")
        .args([
            "config",
            "--global",
            "--get-regexp",
            r"^amont\.host(slots|cores)$",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
    else {
        return Ok(Vec::new());
    };
    legacy_rows_from(out.status.code(), &out.stdout, &out.stderr)
}

/// [`legacy_host_rows`]'s reading of git's answer. Pure.
pub(crate) fn legacy_rows_from(
    code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<Vec<(String, String)>, LegacyReadError> {
    match code {
        Some(0) => Ok(String::from_utf8_lossy(stdout)
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(' ')?;
                Some((key.to_ascii_lowercase(), value.to_string()))
            })
            .collect()),
        Some(1) => Ok(Vec::new()),
        code => Err(LegacyReadError {
            code,
            stderr: String::from_utf8_lossy(stderr).trim().to_string(),
        }),
    }
}

/// The `disk` findings: one line per volume the run writes, with what is
/// available to this user, the floor and what running leases hold
/// (SPEC §23). A volume below the floor is a warning. Where the platform
/// cannot measure, one line says so and nothing ever blocks.
pub(crate) fn disk_findings(
    settings: &MachineSettings,
    probe: &dyn greenlift_core::disk::DiskProbe,
    paths: &[PathBuf],
    reserved: impl Fn(u64) -> u64,
) -> Vec<Finding> {
    let floor = settings.resources.min_free_bytes();
    let volumes = greenlift_core::disk::volumes(probe, paths);
    if volumes.is_empty() {
        return vec![Finding {
            component: "disk",
            level: Level::Ok,
            detail: format!(
                "unknown (no free-space measurement here); floor {}, never blocks",
                greenlift_core::disk::gib(floor)
            ),
        }];
    }
    volumes
        .iter()
        .map(|volume| {
            let held = reserved(volume.id);
            Finding {
                component: "disk",
                level: if volume.available.saturating_sub(held) < floor {
                    Level::Warn
                } else {
                    Level::Ok
                },
                detail: greenlift_core::disk::doctor_line(volume, floor, held),
            }
        })
        .collect()
}

/// Words wrapped to `width` columns; continuation lines start with
/// `indent`. A word longer than a line is broken across lines.
fn wrap(text: &str, width: usize, indent: &str) -> Vec<String> {
    let room = width.saturating_sub(indent.len()).max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if word.len() > room {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let chars: Vec<char> = word.chars().collect();
            for piece in chars.chunks(room) {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                if !lines.is_empty() {
                    current.push_str(indent);
                }
                current.extend(piece);
            }
            continue;
        }
        if !current.is_empty() && current.len() + 1 + word.len() > width {
            lines.push(std::mem::take(&mut current));
            current.push_str(indent);
        } else if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn fact_word(fact: &EffortSet) -> &'static str {
    match fact {
        Fact::Known(_) => "known",
        Fact::Unsupported => "unsupported",
        Fact::Unknown => "unknown",
    }
}

fn quoted_list(items: &[String]) -> String {
    items
        .iter()
        .map(|item| format!("\"{item}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `key = ["a", "b"]`, on one line when it fits and as a multi-line
/// array when it does not, each line prefixed with `prefix`.
fn list_lines(prefix: &str, key: &str, items: &[String]) -> Vec<String> {
    let one = format!("{prefix}{key} = [{}]", quoted_list(items));
    if one.len() <= DETAIL_COLUMNS {
        return vec![one];
    }
    let mut lines = vec![format!("{prefix}{key} = [")];
    let mut row = String::new();
    for item in items {
        let piece = format!("\"{item}\",");
        if !row.is_empty() && prefix.len() + 4 + row.len() + 1 + piece.len() > DETAIL_COLUMNS {
            lines.push(format!("{prefix}    {row}"));
            row.clear();
        }
        if !row.is_empty() {
            row.push(' ');
        }
        row.push_str(&piece);
    }
    if !row.is_empty() {
        lines.push(format!("{prefix}    {row}"));
    }
    lines.push(format!("{prefix}]"));
    lines
}

/// What probing the harness for its CLI-accepted efforts yielded: the
/// fact, and — when the harness could not be found or probed — why. A
/// failed probe's fact is `Unknown`, and says so instead of blaming a
/// `--help` that was never read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliEffortProbe {
    pub fact: EffortSet,
    pub failure: Option<String>,
}

impl CliEffortProbe {
    pub fn read(fact: EffortSet) -> Self {
        Self {
            fact,
            failure: None,
        }
    }

    pub fn failed(reason: String) -> Self {
        Self {
            fact: EffortSet::Unknown,
            failure: Some(reason),
        }
    }
}

/// Find and probe the installed Claude Code, once, for both `doctor` and
/// `--effort-template`: a harness that could not be found and one that
/// did not answer are both named by the reason.
fn probe_harness() -> Result<greenlift_policy::backend::Capabilities, String> {
    probe_harness_typed().map_err(|e| e.reason())
}

/// Why the harness could not be probed: not found, or probed and failed.
enum HarnessProbeError {
    Missing(String),
    Failed(crate::adapter::claude::ProbeFailure),
}

impl HarnessProbeError {
    fn reason(&self) -> String {
        match self {
            Self::Missing(reason) => reason.clone(),
            Self::Failed(failure) => failure.to_string(),
        }
    }
}

fn probe_harness_typed() -> Result<greenlift_policy::backend::Capabilities, HarnessProbeError> {
    let backend = crate::adapter::claude::ClaudeBackend::discover()
        .map_err(|e| HarnessProbeError::Missing(e.to_string()))?;
    backend.probe_report().map_err(HarnessProbeError::Failed)
}

/// The Claude Code line for a probe that failed. A probe that timed out
/// leaves the version unchecked, which is a warning: `relais run` warns
/// and goes on. Any other failure is one `relais run` refuses.
pub(crate) fn claude_code_probe_failure_finding(
    failure: &crate::adapter::claude::ProbeFailure,
) -> Finding {
    match failure {
        crate::adapter::claude::ProbeFailure::TimedOut { after, .. } => Finding {
            component: "claude-code",
            level: Level::Warn,
            detail: format!(
                "version unchecked (timed out after {}s) — runs will warn, not refuse",
                after.as_secs()
            ),
        },
        other => Finding {
            component: "claude-code",
            level: Level::Fail,
            detail: other.to_string(),
        },
    }
}

/// Find and probe the installed Claude Code for its `--effort` list.
fn probe_cli_efforts() -> CliEffortProbe {
    match probe_harness() {
        Err(reason) => CliEffortProbe::failed(reason),
        Ok(caps) => CliEffortProbe::read(caps.accepted_efforts),
    }
}

/// The CLI-accepted list as a doctor line, from `--help`; a harness that
/// could not be probed is named as that.
fn cli_line(probe: &CliEffortProbe) -> String {
    if let Some(failure) = &probe.failure {
        return format!("cli accepts: unknown (harness not probed: {failure})");
    }
    match &probe.fact {
        Fact::Known(list) => format!(
            "cli accepts: {}",
            list.iter()
                .map(EffortId::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Fact::Unsupported => "cli accepts: nothing (no --effort flag in --help)".into(),
        Fact::Unknown => "cli accepts: unknown (--effort has no list in --help)".into(),
    }
}

/// What the catalog says about one model, in a line.
fn model_effort_line(catalog: &EffortCatalog) -> String {
    let model = &catalog.model;
    match catalog.admissible() {
        Admissible::Set(set) if !set.is_empty() => format!(
            "{model}: {} (up to max_effort {})",
            set.iter()
                .map(EffortId::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            catalog.max_effort
        ),
        Admissible::Set(_) => {
            let unsupported = catalog.unsupported();
            if unsupported.is_empty() {
                format!(
                    "{model}: none admissible; max_effort {} authorizes none of what the cli \
                     and the model share",
                    catalog.max_effort
                )
            } else {
                let names: Vec<&str> = unsupported.iter().map(|name| name.as_str()).collect();
                format!(
                    "{model}: none admissible; unsupported: {}",
                    names.join(", ")
                )
            }
        }
        Admissible::Undetermined(_) => format!(
            "{model}: undetermined; cli-accepted {}, model support {}, order {}",
            fact_word(&catalog.cli),
            fact_word(&catalog.supported),
            fact_word(&catalog.order)
        ),
    }
}

/// The lines to paste into machine.toml: the headings live, every fact
/// commented out for the person to confirm. Nothing is asserted — the
/// candidate lists come from what `--help` printed, and the model-support
/// and order lines stay comments until someone has checked them.
fn template_body(models: &[String], cli: &EffortSet) -> Vec<String> {
    let candidates: Vec<String> = match cli {
        Fact::Known(list) => list.iter().map(|id| id.as_str().to_string()).collect(),
        Fact::Unsupported | Fact::Unknown => {
            vec!["<lowest>".into(), "...".into(), "<highest>".into()]
        }
    };
    let mut lines = vec![
        "# Confirm each commented line, then uncomment it.".to_string(),
        "[efforts]".to_string(),
        "# order, lowest first (the cli's listing is not an order):".to_string(),
    ];
    lines.extend(list_lines("# ", "order", &candidates));
    for model in models {
        lines.push(String::new());
        lines.push("[[efforts.models]]".into());
        lines.push(format!("ids = [\"{model}\"]"));
        lines.push("# efforts it supports; [] means no effort control:".into());
        lines.extend(list_lines("# ", "supported", &candidates));
    }
    lines
}

/// `relais doctor --effort-template`: the block to paste, with the
/// CLI-accepted list pre-filled from `--help`.
pub fn effort_template(models: &[String], probe: &CliEffortProbe) -> String {
    let mut lines: Vec<String> = wrap(&cli_line(probe), DETAIL_COLUMNS, "  ")
        .into_iter()
        .map(|line| format!("# {line}"))
        .collect();
    lines.extend(template_body(models, &probe.fact));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// The `effort` finding: for each model in the repo policy's tiers the
/// admissible set in order, or which fact is unknown or unsupported —
/// and, when any is unknown, the machine.toml block to fill in. A
/// configured effort on a CLI with no `--effort` flag is a warning of its
/// own: every run at it is refused by the adapter.
pub fn effort_finding(
    profiles: &[ModelProfile],
    probe: &CliEffortProbe,
    settings: &EffortSettings,
    max_effort: &EffortId,
) -> Finding {
    let mut models: Vec<String> = Vec::new();
    for profile in profiles {
        if !models.contains(&profile.id) {
            models.push(profile.id.clone());
        }
    }
    let catalogs: Vec<EffortCatalog> = models
        .iter()
        .map(|model| catalog::resolve(&probe.fact, settings, max_effort, model))
        .collect();
    let mut lines = wrap(&cli_line(probe), DETAIL_COLUMNS, "  ");
    for catalog in &catalogs {
        lines.extend(wrap(&model_effort_line(catalog), DETAIL_COLUMNS, "  "));
    }
    // A configured effort the adapter will refuse is a warning, whether
    // the cli has no --effort flag at all or lists levels without it.
    let mut blocked = false;
    for profile in profiles {
        let Some(effort) = &profile.effort else {
            continue;
        };
        let refusal = match &probe.fact {
            Fact::Unsupported => Some("the cli has no --effort flag".to_string()),
            Fact::Known(accepted) if !accepted.contains(effort) => Some(format!(
                "the cli does not accept it (accepts: {})",
                accepted
                    .iter()
                    .map(EffortId::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            Fact::Known(_) | Fact::Unknown => None,
        };
        if let Some(reason) = refusal {
            blocked = true;
            lines.extend(wrap(
                &format!(
                    "{}: effort {effort} is configured but {reason}; every run at it \
                     will be blocked (exit 3)",
                    profile.id
                ),
                DETAIL_COLUMNS,
                "  ",
            ));
        }
    }
    let undetermined = catalogs
        .iter()
        .any(|catalog| matches!(catalog.admissible(), Admissible::Undetermined(_)));
    if undetermined {
        lines.push("add to machine.toml, confirming each line:".into());
        lines.extend(template_body(&models, &probe.fact));
    }
    Finding {
        component: "effort",
        level: if undetermined || blocked {
            Level::Warn
        } else {
            Level::Ok
        },
        detail: lines.join("\n"),
    }
}

/// Whether THIS repository is trusted, and by which grant (ADR-0007).
///
/// A repository grant covers every policy of the repository. A legacy
/// grant is bound to the pair (declaration, repository), so a key that
/// does not match is not a broken grant — it is a grant for something
/// else, and saying which is the difference between "add a grant" and
/// "you already reviewed this, somewhere else" (P2).
pub(crate) fn trust_finding(
    policy: Option<&RepoPolicy>,
    settings: &MachineSettings,
    root: &std::path::Path,
) -> Finding {
    let Some(policy) = policy else {
        return Finding {
            component: "trust",
            level: Level::Warn,
            detail: "no readable relais.toml, so this repository has no declaration to grant"
                .into(),
        };
    };
    let identity = greenlift_verify::repo::identity(root);
    let key = greenlift_policy::policy::grant_key(&policy.authority_hash(), &identity);
    match greenlift_policy::policy::trust_status(settings, &identity, &key) {
        greenlift_policy::policy::TrustStatus::Repository => {
            let grant = &settings.trust_repos[&greenlift_policy::policy::repo_key(&identity)];
            Finding {
                component: "trust",
                level: Level::Ok,
                detail: format!(
                    "repository {identity} trusted by {} on {}",
                    grant.reviewed_by, grant.granted_at
                ),
            }
        }
        greenlift_policy::policy::TrustStatus::LegacyExact => {
            let grant = &settings.trust[&key];
            Finding {
                component: "trust",
                level: Level::Ok,
                detail: format!(
                    "granted for {identity} by {} on {} by a legacy grant for this exact \
                     declaration; `relais trust grant --reviewed-by <name>` trusts the \
                     repository once instead",
                    grant.reviewed_by, grant.granted_at
                ),
            }
        }
        greenlift_policy::policy::TrustStatus::Missing
        | greenlift_policy::policy::TrustStatus::BypassSession => {
            let others: Vec<String> = settings
                .trust
                .values()
                .chain(settings.trust_repos.values())
                .filter_map(|grant| grant.repo.clone())
                .collect();
            Finding {
                component: "trust",
                level: Level::Warn,
                detail: format!(
                    "{identity} is not trusted; review it with `relais trust show`, then run \
                     `relais trust grant --reviewed-by <name>` once. {}",
                    if others.is_empty() {
                        format!(
                            "{} grant(s) on this machine are for other repositories or \
                             declarations",
                            settings.trust.len() + settings.trust_repos.len()
                        )
                    } else {
                        format!("the grants on this machine are for: {}", others.join(", "))
                    }
                ),
            }
        }
    }
}

/// The days of runs the legacy-grant count looks back over.
const LEGACY_GRANT_DAYS: i64 = 30;

/// How many runs of the last [`LEGACY_GRANT_DAYS`] days a legacy `[trust]`
/// grant admitted: the evidence for retiring them (a later major, once
/// this says none).
pub(crate) fn legacy_grants_finding(ledger: Option<&Ledger>) -> Finding {
    let Some(ledger) = ledger else {
        return Finding {
            component: "legacy grants",
            level: Level::Ok,
            detail: "no ledger yet, so no run was admitted by a legacy grant".into(),
        };
    };
    let since = (chrono::Utc::now() - chrono::Duration::days(LEGACY_GRANT_DAYS))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    match ledger.legacy_grant_runs_since(&since) {
        Ok(count) => Finding {
            component: "legacy grants",
            level: Level::Ok,
            detail: format!(
                "{count} run(s) in the last {LEGACY_GRANT_DAYS} days were admitted by a legacy \
                 [trust] grant"
            ),
        },
        Err(e) => Finding {
            component: "legacy grants",
            level: Level::Warn,
            detail: format!("the count of runs admitted by a legacy grant could not be read: {e}"),
        },
    }
}

/// A ledger that exists but cannot be opened: neither the legacy-grant
/// count nor a pending command change can be read from it, and saying
/// "none" for either would be a claim the doctor cannot make.
pub(crate) fn ledger_unreadable_finding(error: &dyn std::fmt::Display) -> Finding {
    Finding {
        component: "legacy grants",
        level: Level::Warn,
        detail: format!(
            "the ledger could not be opened ({error}), so neither the runs admitted by a legacy \
             grant nor a pending command change could be read"
        ),
    }
}

/// A change to the repository's commands that no `relais run` has said
/// yet, read without consuming it. Nothing when there is none.
pub(crate) fn pending_commands_finding(
    policy: &RepoPolicy,
    root: &std::path::Path,
    ledger: Option<&Ledger>,
) -> Option<Finding> {
    let key = greenlift_policy::policy::repo_key(&greenlift_verify::repo::identity(root));
    let seen = match ledger {
        Some(ledger) => greenlift_routing::trust::observe(
            &greenlift_routing::trust::Reader(ledger),
            &key,
            policy,
        ),
        None => {
            greenlift_routing::trust::observe(&greenlift_routing::trust::NoHistory, &key, policy)
        }
    };
    match seen {
        Ok(Some(change)) => Some(Finding {
            component: "commands",
            level: Level::Warn,
            detail: format!("{} (the next `relais run` says it once)", change.text()),
        }),
        Ok(None) => None,
        Err(e) => Some(Finding {
            component: "commands",
            level: Level::Warn,
            detail: format!("the commands this repository last ran under could not be read: {e}"),
        }),
    }
}

/// A lockfile at the root and a profile with no setup step: the
/// profile's commands will run in a bare worktree, where the tree's own
/// dependencies MAY be missing — may, because a documentation profile
/// needs none, and relais cannot tell which kind this is. So the line is
/// a warning that names the block to declare, and never a failure, and
/// never something relais runs uninvited (SPEC §7). Nothing is said
/// without a lockfile: a Go or Rust repository has nothing to install,
/// and an "ok" line there would claim knowledge relais does not have.
/// Shared with `relais plan`, so the two say the same thing.
pub fn setup_finding(
    policy: &RepoPolicy,
    lockfiles: &[&greenlift_verify::repo::Ecosystem],
) -> Option<Finding> {
    if lockfiles.is_empty() {
        return None;
    }
    let present = lockfiles
        .iter()
        .map(|ecosystem| ecosystem.lockfile)
        .collect::<Vec<_>>()
        .join(", ");
    let without: Vec<&String> = policy
        .verification
        .profiles
        .iter()
        .filter(|(_, profile)| profile.setup.is_empty())
        .map(|(name, _)| name)
        .collect();
    if without.is_empty() {
        return Some(Finding {
            component: "setup",
            level: Level::Ok,
            detail: format!("{present} present; every profile declares a setup step"),
        });
    }
    let suggested = lockfiles
        .iter()
        .map(|ecosystem| {
            format!(
                "{} → [[verification.profiles.<name>.setup]] argv = [{}]",
                ecosystem.lockfile,
                ecosystem
                    .setup_argv
                    .iter()
                    .map(|arg| format!("{arg:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let names = without
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(Finding {
        component: "setup",
        level: Level::Warn,
        detail: format!(
            "{present} present, and profile {names} declares no setup step: its commands run \
             in a bare worktree where the tree's dependencies may be unavailable. If they need \
             them, declare the install step (executable authority; changes the policy hash): \
             {suggested}"
        ),
    })
}

/// The `[trials]` envelope as a status line (SPEC §28): off; or on, with
/// whether a seed is set, which candidates are admitted and which are
/// dropped and why, and today's used/max trial count and spend. `enabled`
/// without a seed is a failure: every task is then not eligible, and a
/// machine that believes it is experimenting is not.
pub(crate) fn trials_finding(
    settings: &MachineSettings,
    policy: Option<&RepoPolicy>,
    repo_dir: &Path,
) -> Finding {
    if !settings.trials.enabled {
        return Finding {
            component: "trials",
            level: Level::Ok,
            detail: "off".into(),
        };
    }
    let ledger = paths::ledger_path()
        .ok()
        .filter(|path| path.exists())
        .and_then(|path| Ledger::open(&path).ok());
    let identity = greenlift_verify::repo::identity(repo_dir);
    match live_trial::status(repo_dir, policy, settings, &identity, ledger.as_ref()) {
        Ok(status) => trials_status_line(&settings.trials, &status),
        Err(e) => Finding {
            component: "trials",
            level: Level::Warn,
            detail: format!("on, but today's usage could not be read: {e}"),
        },
    }
}

fn trials_status_line(envelope: &TrialEnvelope, status: &live_trial::Status) -> Finding {
    let seed = if status.seed_set {
        "seed set"
    } else {
        "NO SEED, so every task is not eligible; set `seed` in [trials]"
    };
    let admitted = status
        .admission
        .admitted
        .iter()
        .map(|candidate| candidate.path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let dropped = status
        .admission
        .dropped
        .iter()
        .map(|dropped| format!("{} ({})", dropped.path.display(), dropped.why))
        .collect::<Vec<_>>()
        .join("; ");
    Finding {
        component: "trials",
        level: if status.seed_set {
            Level::Ok
        } else {
            Level::Fail
        },
        detail: format!(
            "on; {seed}; candidates admitted {}{}, dropped {}{}; today {}/{} trials, {}/{} \
             micro-USD",
            status.admission.admitted.len(),
            if admitted.is_empty() {
                String::new()
            } else {
                format!(" [{admitted}]")
            },
            status.admission.dropped.len(),
            if dropped.is_empty() {
                String::new()
            } else {
                format!(" [{dropped}]")
            },
            status.usage.trials,
            envelope.max_daily_trials,
            status.usage.spend_micros,
            envelope.max_trial_cost_micros,
        ),
    }
}

/// Where the machine authority and the state actually live for this
/// invocation, and whether the environment moved them. An environment
/// that relocates `machine.toml` relocates the trust grants and the
/// spending ceilings with it, which is worth a `!` even when it is
/// exactly what the caller intended.
pub(crate) fn directory_findings() -> Vec<Finding> {
    let mut findings = Vec::new();
    match paths::home_dir() {
        Ok(_) => {}
        Err(e) => findings.push(Finding {
            component: "home",
            level: if paths::dir_override(paths::CONFIG_DIR_ENV).is_some()
                && paths::dir_override(paths::STATE_DIR_ENV).is_some()
            {
                // Both directories are given explicitly: nothing needs a
                // home directory, so this is informational.
                Level::Warn
            } else {
                Level::Fail
            },
            detail: e.to_string(),
        }),
    }
    // The resolver travels with its label, so the line can never name one
    // directory and print the other's path.
    type Resolve = fn() -> Result<std::path::PathBuf, paths::HomeUnset>;
    for (env, label, carries, resolve) in [
        (
            paths::CONFIG_DIR_ENV,
            "config",
            "the machine authority (trust grants, spending ceilings, permissions)",
            paths::config_dir as Resolve,
        ),
        (
            paths::STATE_DIR_ENV,
            "state",
            "the ledger, the artifact registry and every run's artifacts",
            paths::state_dir as Resolve,
        ),
    ] {
        let (level, detail) = match paths::dir_override(env) {
            Some(dir) => (
                Level::Warn,
                format!(
                    "{label} directory is {} — relocated by {env}, so {carries} come from there, \
                     not from the defaults under $HOME",
                    dir.display()
                ),
            ),
            None => (
                Level::Ok,
                match resolve() {
                    Ok(dir) => format!("{label} directory is {}", dir.display()),
                    // Reported once above as the `home` finding; here it
                    // is only the reason this line has no directory.
                    Err(_) => format!("{label} directory cannot be resolved without HOME"),
                },
            ),
        };
        findings.push(Finding {
            component: "directories",
            level,
            detail,
        });
    }
    findings
}

/// Probe the environment relative to one repository directory (the cwd in
/// practice) and the machine-owned settings.
/// The roots both hook findings scan. Resolved once here so the two
/// cannot disagree about which files the harness merges.
fn merged_roots<'a>(
    repo_dir: &'a Path,
    home: Option<&'a Path>,
) -> crate::install::settings::MergedRoots<'a> {
    crate::install::settings::MergedRoots {
        project: Some(repo_dir),
        home,
    }
}

/// Whether `git merge-tree --write-tree` is available: a `kind: verify`
/// run detects conflicts and builds its tree with it. A warning, not a
/// blocker: only a verify run needs it, and it says so when it is refused.
fn merge_tree_finding(support: Result<(), String>) -> Finding {
    match support {
        Ok(()) => Finding {
            component: "git merge-tree",
            level: Level::Ok,
            detail: format!(
                "git {}.{} or newer: `kind: verify` can apply a candidate",
                greenlift_admission::workspace::MERGE_TREE_MIN_GIT.0,
                greenlift_admission::workspace::MERGE_TREE_MIN_GIT.1
            ),
        },
        Err(detail) => Finding {
            component: "git merge-tree",
            level: Level::Warn,
            detail: format!("{detail}; `kind: verify` runs will be refused"),
        },
    }
}

/// An invalid machine.toml is a failure that names the offending key.
fn machine_invalid_finding(error: &dyn std::fmt::Display) -> Finding {
    Finding {
        component: "machine.toml",
        level: Level::Fail,
        detail: error.to_string(),
    }
}

/// `plugin` is the one `claude plugin list --json` reading of this run, so
/// the `plugin` finding and `doctor --json`'s integration object cannot
/// disagree.
pub fn doctor(
    repo_dir: &Path,
    plugin: Result<crate::install::plugin::Installed, crate::install::plugin::PluginError>,
) -> DoctorReport {
    // No home directory is a fact about the machine, not a doctor
    // failure: every finding that needs one reports its own absence, and
    // `paths::home_dir`'s error is already surfaced by the findings that
    // depend on it.
    let home = paths::home_dir().ok();
    let mut findings = directory_findings();
    if let Ok(state) = paths::state_dir() {
        findings.extend(hook_worktrees_finding(&state));
    }

    check_command("git", &["--version"], &mut findings, "git");
    findings.push(merge_tree_finding(
        greenlift_admission::workspace::merge_tree_supported(),
    ));

    // A probe that errored says so: "not found", "did not answer" and
    // "answered and refused" are different things to fix.
    let cli_probe = match probe_harness_typed() {
        Err(error) => {
            findings.push(match &error {
                HarnessProbeError::Failed(failure) => claude_code_probe_failure_finding(failure),
                HarnessProbeError::Missing(reason) => Finding {
                    component: "claude-code",
                    level: Level::Fail,
                    detail: reason.clone(),
                },
            });
            CliEffortProbe::failed(error.reason())
        }
        Ok(caps) => {
            findings.push(claude_code_finding(&caps));
            CliEffortProbe::read(caps.accepted_efforts)
        }
    };

    let policy_path = repo_dir.join("relais.toml");
    let policy = match std::fs::read_to_string(&policy_path) {
        Err(_) => {
            findings.push(Finding {
                component: "relais.toml",
                level: Level::Fail,
                detail: format!(
                    "no relais.toml in {} (searched upward to the repository root) — run `relais init` there",
                    repo_dir.display()
                ),
            });
            None
        }
        Ok(text) => match RepoPolicy::from_toml_str(&text) {
            Ok(policy) => {
                let models = policy
                    .models
                    .keys()
                    .map(|tier| tier.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                findings.push(Finding {
                    component: "relais.toml",
                    level: Level::Ok,
                    detail: format!(
                        "valid; models configured: {}",
                        if models.is_empty() { "none" } else { &models }
                    ),
                });
                if !policy.verification.profiles.is_empty() {
                    findings.push(Finding {
                        component: "verify",
                        level: Level::Ok,
                        detail: format!(
                            "{} verification profile(s): {}",
                            policy.verification.profiles.len(),
                            policy
                                .verification
                                .profiles
                                .keys()
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    });
                } else {
                    findings.push(Finding {
                        component: "verify",
                        level: Level::Fail,
                        detail: "no verification profiles; acceptance has nothing to run".into(),
                    });
                }
                if let Some(finding) =
                    setup_finding(&policy, &greenlift_verify::repo::lockfiles(repo_dir))
                {
                    findings.push(finding);
                }
                Some(policy)
            }
            Err(e) => {
                findings.push(Finding {
                    component: "relais.toml",
                    level: Level::Fail,
                    detail: e.to_string(),
                });
                None
            }
        },
    };

    // Integrations are judged at the declared modes, not probed blindly:
    // a repository that says `greentopo = "off"` is not broken for not
    // having greentopo installed (SPEC §5).
    match &policy {
        Some(policy) => {
            for (name, dependency) in policy.integrations.entries() {
                findings.push(integration_finding(
                    name,
                    greenlift_policy::tooling::default_bin(name),
                    dependency,
                    &|bin| greenlift_policy::tooling::binary_available(bin),
                    &|bin| greenlift_policy::tooling::not_runnable_on_path(bin),
                    &|bin| greenlift_policy::tooling::integration_version(bin),
                ));
            }
        }
        None => findings.push(Finding {
            component: "integrations",
            level: Level::Warn,
            detail: "no readable relais.toml, so the declared integration modes are unknown \
                     and nothing was probed"
                .into(),
        }),
    }

    // Without a home directory none of the machine-local paths resolve.
    // That is already the `home` finding above; here each dependent check
    // says it could not run rather than inventing a path.
    let mut pricing = PricingConfig::Unread;
    // What the catalog resolves from; a machine.toml that is absent or
    // invalid states no effort fact, which is how the finding reads it.
    let mut effort_settings = EffortSettings::default();
    let mut max_effort = greenlift_policy::policy::RoutingSettings::default().max_effort;
    let mut machine_workspace = greenlift_policy::policy::WorkspaceMode::default();
    match paths::machine_settings_path() {
        Err(e) => findings.push(Finding {
            component: "machine.toml",
            level: Level::Fail,
            detail: e.to_string(),
        }),
        Ok(machine_path) => match std::fs::read_to_string(&machine_path) {
            Err(_) => findings.push(Finding {
                component: "machine.toml",
                level: Level::Warn,
                detail: format!(
                    "{} does not exist; every run will be blocked on the missing trust grant",
                    machine_path.display()
                ),
            }),
            // `from_toml_str` validates the ceilings and every grant's
            // reviewer and date (P10), so an invalid grant is named here
            // rather than counted among the valid ones.
            Ok(text) => match MachineSettings::from_toml_str(&text) {
                Ok(settings) => {
                    findings.push(Finding {
                        component: "machine.toml",
                        level: Level::Ok,
                        detail: format!(
                            "valid; {} repository grant(s), {} legacy trust grant(s)",
                            settings.trust_repos.len(),
                            settings.trust.len()
                        ),
                    });
                    effort_settings = settings.efforts.clone();
                    machine_workspace = settings.workspace.mode;
                    max_effort = settings.routing.max_effort.clone();
                    findings.extend(sandbox_finding(&settings));
                    findings.extend(permissions_finding(&settings));
                    let host =
                        greenharness_slots::host::from_host(greenharness_slots::detect_cores());
                    findings.extend(heavy_findings(
                        &settings,
                        greenlift_verify::verify::logical_cores(),
                        &host,
                        &legacy_host_rows(),
                    ));
                    findings.extend(slots_unavailable_finding(
                        &settings,
                        &host,
                        unusable_slot_dir,
                    ));
                    let mut written = vec![repo_dir.to_path_buf(), std::env::temp_dir()];
                    written.extend(paths::state_dir().ok());
                    findings.extend(disk_findings(
                        &settings,
                        &greenlift_core::disk::StatvfsProbe,
                        &written,
                        |_| 0,
                    ));
                    pricing = match &settings.pricing {
                        Some(table) => PricingConfig::Table(table.clone()),
                        None => PricingConfig::Unconfigured,
                    };
                    findings.push(trust_finding(policy.as_ref(), &settings, repo_dir));
                    match paths::ledger_path()
                        .ok()
                        .filter(|path| path.exists())
                        .map(|path| Ledger::open(&path))
                        .transpose()
                    {
                        Ok(ledger) => {
                            findings.push(legacy_grants_finding(ledger.as_ref()));
                            findings.extend(policy.as_ref().and_then(|policy| {
                                pending_commands_finding(policy, repo_dir, ledger.as_ref())
                            }));
                        }
                        Err(e) => findings.push(ledger_unreadable_finding(&e)),
                    }
                    findings.push(trials_finding(&settings, policy.as_ref(), repo_dir));
                    findings.push(hook_timeout_finding(
                        merged_roots(repo_dir, home.as_deref()),
                        &settings.admission,
                    ));
                }
                Err(e) => findings.push(machine_invalid_finding(&e)),
            },
        },
    }

    if let Some(policy) = &policy {
        findings.push(effort_finding(
            &policy.models.values().cloned().collect::<Vec<_>>(),
            &cli_probe,
            &effort_settings,
            &max_effort,
        ));
    }
    findings.push(ledger_finding());
    findings.extend(model_findings(&pricing));
    findings.push(registry_finding());
    findings.push(worktrees_finding_on_disk());
    findings.push(workspace_finding_on_disk(
        repo_dir,
        machine_workspace,
        policy.as_ref(),
    ));
    findings.push(strays_finding_on_disk());
    findings.push(coordinator_finding());
    findings.push(plugin_finding(plugin));
    findings.push(hook_live_finding(merged_roots(repo_dir, home.as_deref())));
    findings.extend(hook_wiring_finding(merged_roots(repo_dir, home.as_deref())));

    DoctorReport { findings }
}

/// What a copy-on-write probe found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CowProbe {
    Ok,
    Unavailable(String),
    /// Nothing was tried, and why.
    NotProbed(String),
}

/// Everything the workspace finding decides from, gathered by the caller so
/// the finding itself reads no environment (ADR-0008).
pub(crate) struct WorkspaceFacts {
    pub machine: greenlift_policy::policy::WorkspaceMode,
    pub env_workspace: Option<String>,
    pub ci: Option<String>,
    pub repo_opts_out_of_in_place: bool,
    pub linked_worktree: Option<bool>,
}

/// Where a run started from here would work, why, whether copy-on-write
/// seeding is available, and any in-place run left unfinished. A left run
/// or a seed that cannot clone is a warning that names its fix.
/// The interrupted in-place runs found in the repository's worktrees, and
/// the places that could not be searched: a git directory that cannot be
/// read is not a clean one.
#[derive(Debug, Default)]
pub(crate) struct LeftoverScan {
    /// `(run, worktree)`.
    pub runs: Vec<(String, PathBuf)>,
    pub unreadable: Vec<String>,
}

/// A failing finding when `machine.toml` selects an external shared-state
/// layer and this build links no client (`client_linked`); `None`
/// otherwise, so a single node's report is unchanged. The commands that
/// read the machine settings refuse in that state, and this is where it is
/// explained.
pub fn shared_state_finding(machine_toml: &Path, client_linked: bool) -> Option<Finding> {
    use crate::shared_state::{selection_at, Selection, SharedStateError};
    if selection_at(machine_toml) != Selection::External || client_linked {
        return None;
    }
    Some(Finding {
        component: "shared_state",
        level: Level::Fail,
        detail: SharedStateError::ExternalAbsent {
            machine_toml: machine_toml.to_path_buf(),
        }
        .to_string(),
    })
}

pub(crate) fn workspace_finding(
    facts: &WorkspaceFacts,
    cow: &CowProbe,
    scan: &LeftoverScan,
) -> Finding {
    use greenlift_admission::workspace::reuse::{resolve, ModeInputs, ModeRefusal, Workspace};
    let inputs = ModeInputs {
        flag: None,
        env_workspace: facts.env_workspace.as_deref(),
        ci: facts.ci.as_deref(),
        machine: facts.machine,
        repo_opts_out_of_in_place: facts.repo_opts_out_of_in_place,
        linked_worktree: facts.linked_worktree,
    };
    let ci_on = facts
        .ci
        .as_deref()
        .is_some_and(|v| !matches!(v.trim(), "" | "0" | "false"));
    let mode = match resolve(inputs) {
        Ok(mode) => mode,
        Err(ModeRefusal::Unknown(value)) => {
            return Finding {
                component: "workspace",
                level: Level::Warn,
                detail: format!(
                    "RELAIS_WORKSPACE={value} is none of auto, fork, in-place, isolated; `relais run` refuses it"
                ),
            };
        }
        Err(other) => {
            return Finding {
                component: "workspace",
                level: Level::Warn,
                detail: format!("{other:?}"),
            };
        }
    };
    let why = if ci_on {
        "CI is set".to_string()
    } else if let Some(value) = facts.env_workspace.as_deref() {
        format!("RELAIS_WORKSPACE={value}")
    } else if facts.machine == greenlift_policy::policy::WorkspaceMode::Isolated {
        "machine.toml [workspace] mode".to_string()
    } else if mode == Workspace::InPlace {
        "a linked worktree".to_string()
    } else if facts.linked_worktree == Some(true) && facts.repo_opts_out_of_in_place {
        "this repository sets [workspace] in_place = false".to_string()
    } else {
        "a primary checkout".to_string()
    };
    let mut level = Level::Ok;
    let mut detail = format!("{} ({why})", mode.as_str());
    if mode == Workspace::Isolated {
        detail.push_str("; no dependencies are seeded");
    } else {
        match cow {
            CowProbe::Ok => detail.push_str("; copy-on-write ok"),
            CowProbe::Unavailable(reason) => {
                level = Level::Warn;
                detail.push_str(&format!(
                    "; copy-on-write unavailable ({reason}), so setup runs in full; put RELAIS_STATE_DIR on the repository's volume"
                ));
            }
            CowProbe::NotProbed(reason) => {
                detail.push_str(&format!("; copy-on-write not probed ({reason})"));
            }
        }
    }
    for (run, path) in &scan.runs {
        level = Level::Warn;
        detail.push_str(&format!(
            "\nrun {run} was interrupted in {}: relais resume --retire {run}",
            path.display()
        ));
    }
    for problem in &scan.unreadable {
        level = Level::Warn;
        detail.push_str(&format!("\ncould not look for interrupted runs: {problem}"));
    }
    Finding {
        component: "workspace",
        level,
        detail,
    }
}

/// The first regular file of the repository's top level: something to clone
/// when probing, since a probe clones one existing file and writes nothing
/// to the repository.
fn probe_sample(repo_dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(repo_dir)
        .ok()?
        .flatten()
        .find(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
}

/// Gather the facts from the machine and the repository, then decide.
fn workspace_finding_on_disk(
    repo_dir: &Path,
    machine: greenlift_policy::policy::WorkspaceMode,
    policy: Option<&RepoPolicy>,
) -> Finding {
    let cow = match paths::state_dir() {
        Err(e) => CowProbe::NotProbed(e.to_string()),
        Ok(state) if !state.is_dir() => {
            CowProbe::NotProbed("the state directory does not exist yet".into())
        }
        Ok(state) => match probe_sample(repo_dir) {
            None => CowProbe::NotProbed("the repository has no file at its top level".into()),
            Some(sample) => match greenlift_core::fsclone::probe(&sample, &state) {
                Ok(()) => CowProbe::Ok,
                Err(e) => CowProbe::Unavailable(e.to_string()),
            },
        },
    };
    let facts = WorkspaceFacts {
        machine,
        env_workspace: std::env::var("RELAIS_WORKSPACE").ok(),
        ci: std::env::var("CI").ok(),
        repo_opts_out_of_in_place: policy.is_some_and(|p| p.workspace.in_place == Some(false)),
        linked_worktree: greenlift_verify::repo::is_linked_worktree(repo_dir),
    };
    let mut scan = LeftoverScan::default();
    match greenlift_admission::workspace::worktree_paths(repo_dir) {
        Ok(paths) => {
            for path in paths {
                match greenlift_admission::workspace::inplace::git_dir(&path).and_then(|git_dir| {
                    greenlift_admission::workspace::inplace::leftover_markers(&git_dir)
                }) {
                    Ok(left) => {
                        scan.runs
                            .extend(left.markers.into_iter().map(|m| (m.run, path.clone())));
                        scan.unreadable
                            .extend(left.unreadable.into_iter().map(|bad| {
                                format!(
                                    "{}: marker cannot be read ({})",
                                    bad.path.display(),
                                    bad.why
                                )
                            }));
                    }
                    Err(e) => scan.unreadable.push(format!("{}: {e}", path.display())),
                }
            }
        }
        Err(e) => scan.unreadable.push(format!("{}: {e}", repo_dir.display())),
    }
    workspace_finding(&facts, &cow, &scan)
}

/// `relais doctor --effort-template`: the machine.toml block for this
/// repository's models, with the CLI-accepted list read from the installed
/// Claude Code's `--help`. A harness that cannot be probed leaves that
/// list unknown rather than guessed, and says why it could not be probed.
pub fn effort_template_for(policy: &RepoPolicy) -> String {
    effort_template(&policy_models(policy), &probe_cli_efforts())
}

/// What exercising a recorded hook command found. `relais doctor`
/// distinguishes a case above this one — no command recorded at all —
/// before this type ever comes into it; these are what a command that IS
/// recorded can turn out to be, and [`HookHealth::RecordedButDidNotRefuse`]
/// is the dangerous one: a dead guard reads as enforcement to anyone who
/// has not gone looking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HookHealth {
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

/// The fixture `relais doctor` feeds the recorded hook on stdin: a
/// `PreToolUse` spawn of the Agent tool that names no run the scratch
/// coordinator (there is none reachable) could possibly know about,
/// so a working hook has something concrete to refuse.
fn hook_probe_payload() -> Vec<u8> {
    serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "relais-doctor-hook-probe",
        "tool_name": "Agent",
        "tool_use_id": "relais-doctor-hook-probe-1",
    })
    .to_string()
    .into_bytes()
}

/// Whether a process end amounts to a live refusal: it exited zero (a
/// non-zero exit from a hook corrupts the tool call it was watching, so
/// relais's own hook exits 0 on every path and a broken one often does
/// too — the payload is what actually distinguishes them) and it printed
/// the `permissionDecision` the whole payload shape hinges on.
///
/// Takes the whole end rather than a flag: how it ended is part of the
/// answer, and a bool would have thrown it away exactly where a person
/// reading the finding needs it.
pub(crate) fn hook_health_from_probe(end: &greenlift_core::procs::ProcessEnd) -> HookHealth {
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
/// `relais doctor` — production, running for a person — creates a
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
/// [`crate::install::settings::settings_candidates`], that records a relais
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

struct RecordedScan {
    hooks: Vec<RecordedHook>,
    unreadable: Vec<(&'static str, PathBuf, String)>,
}

/// Every candidate settings file that records a relais `PreToolUse`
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
fn hook_timeout_finding(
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
                "no relais command is recorded on PreToolUse in any settings file this \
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
                         relais ever deciding; run `relais install --claude --hooks --write` \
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
                         run `relais install --claude --hooks --write` to add one",
                        hook.path.display()
                    ),
                },
            }
        }
        many => Finding {
            component: "hook-timeout",
            level: Level::Warn,
            detail: format!(
                "a relais command is recorded on PreToolUse in more than one settings file — \
                 {} — see `hook-live`",
                describe_hook_locations(many)
            ),
        },
    }
}

/// Whether every settings file that records a relais hook wires the
/// current set: the tool matcher `Agent|Task` and no `WorktreeCreate`
/// handler. A file the relais that ran native workers through the hook
/// wrote still has the `SendMessage` matcher and a `WorktreeCreate`
/// handler with no code behind it, which breaks Claude Code's own
/// isolated agents; nothing is said when no file records a hook, because
/// `hook-live` already says so.
fn hook_wiring_finding(roots: crate::install::settings::MergedRoots<'_>) -> Option<Finding> {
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
                "{} still has relais's SendMessage matcher or its WorktreeCreate entry, which \
                 the plugin replaced and which stops Claude Code's own isolated agents from \
                 getting their worktrees; run `relais install --claude --hooks --write`",
                describe_hook_locations(&stale)
            ),
        });
    }
    None
}

/// `relais doctor` exercising the live hook (SPEC criteria), checked
/// against every settings file Claude Code merges — see
/// [`crate::install::settings::settings_candidates`]. It spawns nothing but
/// the hook binary itself.
fn hook_live_finding(roots: crate::install::settings::MergedRoots<'_>) -> Finding {
    let scan = recorded_hooks(roots);
    match scan.hooks.as_slice() {
        [] => Finding {
            component: "hook-live",
            level: Level::Warn,
            detail: format!(
                "no relais command is recorded on PreToolUse in any settings file this \
                 repository can see — wire it with \
                 `relais install --claude --hooks --write`{}",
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
                "a relais command is recorded on PreToolUse in more than one settings file — \
                 {} — Claude Code merges them and fires every one on every spawn, each asking \
                 the coordinator; remove all but one",
                describe_hook_locations(many)
            ),
        },
    }
}

/// Whether the relais plugin is installed in Claude Code, enabled, and at
/// this relais's version. The plugin is the only way a run starts, so an
/// absent, disabled or stale one is the first thing to fix. `listed` is
/// what `claude plugin list --json` said.
pub fn plugin_finding(
    listed: Result<crate::install::plugin::Installed, crate::install::plugin::PluginError>,
) -> Finding {
    use crate::install::plugin::{version, Installed, PLUGIN_ID};
    let fix = "run `relais install --claude --write`";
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
                "{PLUGIN_ID} is at {installed}, this relais is {} — {fix}",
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

/// The ledger line. A ledger that opens but whose schema version cannot
/// be read is NOT a pass: relais writes every run through this database,
/// and "schema unreadable" means it could not tell whether the file it is
/// about to write is the shape it expects (C4).
fn ledger_finding() -> Finding {
    let path = match paths::ledger_path() {
        Ok(path) => path,
        Err(e) => {
            return Finding {
                component: "ledger",
                level: Level::Fail,
                detail: e.to_string(),
            }
        }
    };
    match Ledger::open(&path) {
        Err(e) => Finding {
            component: "ledger",
            level: Level::Fail,
            detail: e.to_string(),
        },
        Ok(ledger) => ledger_schema_finding(&path, ledger.schema_version()),
    }
}

/// The verdict on a ledger that opened, given what reading its schema
/// version said. Split out from the path lookup so the unreadable arm has
/// a test that needs no database on disk.
pub(crate) fn ledger_schema_finding(
    path: &Path,
    schema: Result<u64, greenlift_ledger::LedgerError>,
) -> Finding {
    match schema {
        Ok(version) => Finding {
            component: "ledger",
            level: Level::Ok,
            detail: format!("schema v{version} at {}", path.display()),
        },
        Err(e) => Finding {
            component: "ledger",
            level: Level::Fail,
            detail: format!(
                "the ledger at {} opened but its schema version could not be read: {e}",
                path.display()
            ),
        },
    }
}

/// How far back a model counts as "in use" for the pricing-gap warning.
const PRICING_WINDOW_DAYS: i64 = 30;

/// What `machine.toml` says about `[pricing]`, once it could be read.
enum PricingConfig {
    /// `machine.toml` is missing or invalid: that is its own finding, and
    /// says nothing about pricing.
    Unread,
    /// Readable, with no `[pricing]` block.
    Unconfigured,
    Table(PriceTable),
}

/// The `models` and `pricing` lines, from the ledger: alias drift over
/// everything recorded, and effective models in use during the last
/// [`PRICING_WINDOW_DAYS`] that `[pricing]` has no entry for.
fn model_findings(pricing: &PricingConfig) -> Vec<Finding> {
    let unreadable = |what: &str, e: &dyn std::fmt::Display| Finding {
        component: "models",
        level: Level::Warn,
        detail: format!("{what} could not be read from the ledger: {e}"),
    };
    let ledger = match paths::ledger_path() {
        Ok(path) if path.exists() => match Ledger::open(&path) {
            Ok(ledger) => ledger,
            Err(e) => return vec![unreadable("model usage", &e)],
        },
        // No ledger yet is the `ledger` finding's to report.
        Ok(_) | Err(_) => return Vec::new(),
    };
    let mut findings = match ledger.model_observations() {
        Ok(observations) => alias_drift_findings(&alias_switches(&observations)),
        Err(e) => vec![unreadable("alias usage", &e)],
    };
    let since = (chrono::Utc::now() - chrono::Duration::days(PRICING_WINDOW_DAYS)).to_rfc3339();
    match ledger.models_seen_since(&since) {
        Ok(models) => findings.extend(pricing_findings(&models, pricing)),
        Err(e) => findings.push(unreadable("the models in use", &e)),
    }
    findings
}

/// One warning per alias switch, or the all-clear. Everything measured
/// across a switch mixes two models, which is what the line says.
fn alias_drift_findings(switches: &[AliasSwitch]) -> Vec<Finding> {
    if switches.is_empty() {
        return vec![Finding {
            component: "models",
            level: Level::Ok,
            detail: "no alias drift".into(),
        }];
    }
    let minute = |at: &str| at.chars().take(16).collect::<String>();
    switches
        .iter()
        .map(|switch| Finding {
            component: "models",
            level: Level::Warn,
            detail: format!(
                "alias {} now runs {} (since {}); before: {} (until {}) — figures straddling \
                 the switch mix two models",
                switch.alias,
                switch.to,
                minute(&switch.first_to),
                switch.from,
                minute(&switch.last_from),
            ),
        })
        .collect()
}

/// A warning for each model in use that `[pricing]` has no entry for; one
/// line when there is no `[pricing]` table at all. It never suggests a
/// price: rates are the machine owner's to state (SPEC §11).
fn pricing_findings(models: &[String], pricing: &PricingConfig) -> Vec<Finding> {
    let table = match pricing {
        PricingConfig::Unread => return Vec::new(),
        PricingConfig::Unconfigured => {
            return vec![Finding {
                component: "pricing",
                level: Level::Warn,
                detail: "pricing is unconfigured: machine.toml has no [pricing] table, so \
                         orchestration usage prices as unknown"
                    .into(),
            }]
        }
        PricingConfig::Table(table) => table,
    };
    let unpriced: Vec<Finding> = models
        .iter()
        .filter(|model| {
            !table
                .models
                .iter()
                .any(|price| price.ids.iter().any(|id| id == *model))
        })
        .map(|model| Finding {
            component: "pricing",
            level: Level::Warn,
            detail: format!(
                "{model} has no [pricing] entry; orchestration usage on it prices as unknown"
            ),
        })
        .collect();
    if unpriced.is_empty() {
        return vec![Finding {
            component: "pricing",
            level: Level::Ok,
            detail: format!(
                "every model in use in the last {PRICING_WINDOW_DAYS} days has a [pricing] entry"
            ),
        }];
    }
    unpriced
}

/// The retained run worktrees under the state directory, read from disk.
fn worktrees_finding_on_disk() -> Finding {
    let state_dir = match paths::state_dir() {
        Ok(dir) => dir,
        Err(e) => {
            return Finding {
                component: "worktrees",
                level: Level::Fail,
                detail: e.to_string(),
            }
        }
    };
    worktrees_finding(greenlift_admission::workspace::retained_worktrees(
        &state_dir,
    ))
}

/// The verdict on the retained worktrees, given what the scan found.
///
/// A run's worktree is retired at its end (SPEC §8), so any still on
/// disk is an older release's, an interrupted run's, or a retirement
/// that failed — each a directory of build output nothing reads, and
/// one `git worktree list` entry in its repository. Never a blocker:
/// nothing about them stops a run. A scan that could not run is a
/// failure to say so, not a clean state.
pub(crate) fn worktrees_finding(
    retained: Result<
        Vec<greenlift_admission::workspace::RetainedWorktree>,
        greenlift_admission::workspace::WorkspaceError,
    >,
) -> Finding {
    match retained {
        Ok(retained) if retained.is_empty() => Finding {
            component: "worktrees",
            level: Level::Ok,
            detail: "no run worktree is retained".into(),
        },
        Ok(retained) => {
            let bytes: u64 = retained.iter().map(|worktree| worktree.bytes).sum();
            Finding {
                component: "worktrees",
                level: Level::Warn,
                detail: format!(
                    "{} run worktree(s) retained, {bytes} bytes; `relais resume --retire` \
                     names what no candidate holds and removes them",
                    retained.len()
                ),
            }
        }
        Err(e) => Finding {
            component: "worktrees",
            level: Level::Fail,
            detail: format!("the retained worktrees could not be listed: {e}"),
        },
    }
}

/// The scratch directories `test_support::short_temp_dir` and the
/// integration suites' own world types leave under `/tmp` when a test
/// run is killed before its guard can drop — the guard
/// (`temp-dir-lifetime`) stops new ones; it does nothing for the
/// thousands a machine this old already carries.
fn strays_finding_on_disk() -> Finding {
    // BOTH roots a test helper can strand a directory under:
    // `short_temp_dir` goes to `/tmp` (a socket path's 104-byte cap), and
    // `temp_dir` to `std::env::temp_dir()`, which on macOS is
    // `/var/folders/...` — scanning only `/tmp` reported a clean machine
    // while the other root filled up, which is the "believed zero" this
    // finding exists to prevent. The same root twice is counted once.
    let tmp = PathBuf::from("/tmp");
    let env_tmp = std::env::temp_dir();
    let mut roots = vec![tmp];
    if !roots.contains(&env_tmp) {
        roots.push(env_tmp);
    }
    strays_finding(count_strays_under(&roots))
}

/// The counts across several roots, folded. Any root that cannot be read
/// fails the whole scan rather than being skipped: a partial count
/// reported as a total is the shape of answer this finding must not give.
fn count_strays_under(roots: &[PathBuf]) -> std::io::Result<(u64, u64)> {
    let mut count = 0;
    let mut bytes = 0;
    for root in roots {
        let (c, b) = count_strays(root)?;
        count += c;
        bytes += b;
    }
    Ok((count, bytes))
}

/// The verdict on `/tmp/{SCRATCH_PREFIX}*`, given what the scan found.
/// Never a blocker: a stray only costs disk. A scan that could not run
/// is a failure to say so, not a clean state.
pub(crate) fn strays_finding(strays: std::io::Result<(u64, u64)>) -> Finding {
    match strays {
        Ok((0, _)) => Finding {
            component: "temp-strays",
            level: Level::Ok,
            detail: format!(
                "no /tmp/{}* directory or dangling link is left over",
                greenlift_core::paths::SCRATCH_PREFIX
            ),
        },
        Ok((count, bytes)) => Finding {
            component: "temp-strays",
            level: Level::Warn,
            detail: format!(
                "{count} /tmp/{}* {} left over (a killed test run's directory, or \
                 a TMPDIR link whose scratch is gone), {bytes} bytes; safe to \
                 remove by hand",
                greenlift_core::paths::SCRATCH_PREFIX,
                if count == 1 { "entry" } else { "entries" }
            ),
        },
        // A count of leftover scratch directories is information, never a
        // blocker: `DoctorReport::failed()` treats `Fail` as one, and
        // this finding's own text tells a person the strays are "safe to
        // remove by hand". Failing doctor because a shared, churning
        // `/tmp` could not be read would stop a run over something that
        // is not about the run at all.
        Err(e) => Finding {
            component: "temp-strays",
            level: Level::Warn,
            detail: format!("/tmp could not be scanned for leftover test directories: {e}"),
        },
    }
}

/// The count and total bytes of `{SCRATCH_PREFIX}*` directories directly
/// under `root`, plus `{SCRATCH_PREFIX}*` symlinks whose target is gone (a
/// sandboxed worker's TMPDIR link whose scratch is gone; one that still
/// resolves may be a running worker's, so it is not counted) — the one prefix `test_support::short_temp_dir`, the
/// integration suites' own world types and this scan all read from
/// [`greenlift_core::paths::SCRATCH_PREFIX`], so this counts exactly what
/// any of them can strand. `pub`, not `pub(crate)`: an integration suite
/// under `tests/` proves its own world is countable by calling this
/// directly. A root that does not exist (no `/tmp` on this platform)
/// counts as none, not a failure.
/// The prefix `short_temp_dir` wrote before `SCRATCH_PREFIX` unified it
/// with the integration suites'. Counted alongside the current one so a
/// machine that ran relais in between is not told it is clean.
const LEGACY_SCRATCH_PREFIX: &str = "relais-";

pub fn count_strays(root: &Path) -> std::io::Result<(u64, u64)> {
    if !root.is_dir() {
        return Ok((0, 0));
    }
    let mut count = 0u64;
    let mut bytes = 0u64;
    for entry in std::fs::read_dir(root)? {
        // Per-entry errors are SKIPPED, not propagated. `/tmp` is shared
        // with every process on the machine, so an entry can vanish
        // between the listing and the stat through no fault of this
        // scan; treating that as a failed scan would report nothing
        // about the thing being counted. Undercounting by one stray is
        // the right trade against that.
        let Ok(entry) = entry else { continue };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        // The current prefix AND the one `short_temp_dir` used before it
        // was unified: a machine that ran this suite in between carries
        // `relais-*` directories, and a scan that stopped counting them
        // the moment the prefix changed would tell that machine it was
        // clean — the same false zero this finding exists to prevent.
        // Droppable once no machine can still be carrying them.
        let stray = name.starts_with(greenlift_core::paths::SCRATCH_PREFIX)
            || name.starts_with(LEGACY_SCRATCH_PREFIX);
        if stray && file_type.is_dir() {
            count += 1;
            bytes += greenlift_admission::workspace::dir_size(&entry.path()).unwrap_or(0);
        } else if stray && file_type.is_symlink() && !entry.path().exists() {
            // A sandbox `TmpLink` a killed relais never removed: its scratch is gone.
            count += 1;
        }
    }
    Ok((count, bytes))
}

/// The learned-artifact registry. An absent directory is the cold start,
/// not a fault: routing abstains to the conservative baseline.
fn registry_finding() -> Finding {
    match paths::registry_dir() {
        Err(e) => Finding {
            component: "registry",
            level: Level::Fail,
            detail: e.to_string(),
        },
        Ok(registry) if registry.is_dir() => Finding {
            component: "registry",
            level: Level::Ok,
            detail: format!("{} artifacts directory present", registry.display()),
        },
        Ok(registry) => Finding {
            component: "registry",
            level: Level::Warn,
            detail: format!(
                "no artifacts at {} yet (learned routing will abstain to the conservative \
                 baseline)",
                registry.display()
            ),
        },
    }
}

/// The coordinator. Not running is normal — it starts on the first
/// managed dispatch — so an unanswered socket is a `!`, never a `✗`.
fn coordinator_finding() -> Finding {
    let socket = match crate::coordinator::socket_path() {
        Ok(socket) => socket,
        Err(e) => {
            return Finding {
                component: "coordinator",
                level: Level::Fail,
                detail: e.to_string(),
            }
        }
    };
    match crate::coordinator::Client::new(socket.clone()).ping() {
        Ok(pid) => Finding {
            component: "coordinator",
            level: Level::Ok,
            detail: format!("coordinator pid {pid} answers on {}", socket.display()),
        },
        Err(_) if socket.exists() => Finding {
            component: "coordinator",
            level: Level::Warn,
            detail: format!(
                "socket {} exists but nobody answers; the next managed dispatch takes it over",
                socket.display()
            ),
        },
        Err(_) => Finding {
            component: "coordinator",
            level: Level::Warn,
            detail: "no coordinator running; it starts lazily on the first managed dispatch"
                .to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::claude::capabilities_from_help;
    use std::path::PathBuf;

    /// A directory the shared scratch helper creates carries
    /// `SCRATCH_PREFIX`, so `count_strays` — reading the same constant —
    /// counts it. Proved against an isolated root rather than the real
    /// `/tmp`, which already carries whatever else this machine's test
    /// runs have stranded.
    #[test]
    fn a_directory_the_scratch_helper_makes_is_countable_by_the_scan() {
        let isolated_root = greenlift_core::test_support::temp_dir("scan-isolation");
        let world = isolated_root.join(format!(
            "{}scan-proof-{}",
            greenlift_core::paths::SCRATCH_PREFIX,
            std::process::id()
        ));
        std::fs::create_dir_all(&world).expect("make the stray");
        let (count, _) = count_strays(&isolated_root).expect("scan");
        assert_eq!(count, 1, "the directory just created must be counted");
        std::fs::remove_dir_all(&isolated_root).ok();
    }

    /// An older record carries no capabilities at all. Reporting that as
    /// a row of `false` would state, as measurement, that the harness
    /// lacks every capability — from a file that never looked.
    const HELP_2_1: &str = "usage: claude -p --model <model> --effort <level> \
         --output-format <format> --max-budget-usd <amount> \
         --disallowed-tools <tools...> --settings <file-or-json>";

    fn dependency(mode: &str) -> Dependency {
        toml::from_str::<std::collections::BTreeMap<String, Dependency>>(&format!(
            "d = \"{mode}\"\n"
        ))
        .expect("parses")
        .remove("d")
        .expect("d")
    }

    #[test]
    fn a_probe_that_timed_out_is_a_warning_and_any_other_failure_a_failure() {
        use crate::adapter::claude::ProbeFailure;
        let late = claude_code_probe_failure_finding(&ProbeFailure::TimedOut {
            args: "--version".into(),
            after: std::time::Duration::from_secs(30),
        });
        assert_eq!(late.level, Level::Warn);
        assert_eq!(
            late.detail,
            "version unchecked (timed out after 30s) — runs will warn, not refuse"
        );
        let refused = claude_code_probe_failure_finding(&ProbeFailure::Refused {
            args: "--version".into(),
            ended: "exit 1".into(),
        });
        assert_eq!(refused.level, Level::Fail);
    }

    #[test]
    fn the_turn_ceiling_line_reports_what_the_harness_can_take() {
        // The installed Claude Code: SPEC §11 promises a turn ceiling it
        // has no flag for, so doctor says which ceilings are real.
        let finding = claude_code_finding(&capabilities_from_help("2.1.292".into(), HELP_2_1));
        assert_eq!(finding.level, Level::Ok);
        assert!(
            finding.detail.contains(
                "turn ceiling: not available on this Claude Code — attempts and wall time \
                 are enforced by the runner, turns are not"
            ),
            "{}",
            finding.detail
        );
        let older = claude_code_finding(&capabilities_from_help(
            "2.1.291".into(),
            "--model --output-format --max-turns",
        ));
        assert!(
            older
                .detail
                .contains("turn ceiling: enforced by the harness"),
            "{}",
            older.detail
        );
    }

    /// A Claude Code outside the plugin's tested range fails doctor, in the
    /// words `relais run` refuses it with; so does one whose version cannot
    /// be read.
    #[test]
    fn a_claude_code_outside_the_supported_range_fails_doctor() {
        for outside in ["2.1.278", "2.2.0", "3.0.1"] {
            let finding = claude_code_finding(&capabilities_from_help(outside.into(), HELP_2_1));
            assert_eq!(finding.level, Level::Fail, "{outside}");
            assert!(
                finding
                    .detail
                    .contains(greenlift_core::native::SUPPORTED_CLAUDE_CODE),
                "{}",
                finding.detail
            );
            assert!(finding.detail.contains(outside), "{}", finding.detail);
        }
        let mut unread = capabilities_from_help("2.1.292".into(), HELP_2_1);
        unread.version = None;
        assert_eq!(claude_code_finding(&unread).level, Level::Fail);
        let inside = claude_code_finding(&capabilities_from_help("2.1.291".into(), HELP_2_1));
        assert_eq!(inside.level, Level::Ok);
    }

    #[test]
    fn integrations_are_judged_at_the_declared_mode() {
        let missing = |_: &str| false;
        let present = |_: &str| true;
        let no_version = |_: &str| None;
        let not_broken = |_: &str| None;
        let version = |_: &str| Some("1.2.3".to_string());

        let required_missing = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("required")),
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(required_missing.level, Level::Fail);
        assert_eq!(
            required_missing.detail,
            "required by [integrations] and `greentopo` is not on PATH; every run is blocked on \
             it: install `greentopo`, or set [integrations] greentopo = \"optional\" in relais.toml"
        );

        let optional_missing = integration_finding(
            "amont",
            "amont",
            Some(&dependency("optional")),
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(optional_missing.level, Level::Warn);
        assert!(
            optional_missing.detail.contains("not a pass"),
            "{}",
            optional_missing.detail
        );

        // `off` is not probed at all, and the line says so rather than
        // failing a repository that declared it does not use the tool.
        let off = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("off")),
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(off.level, Level::Ok);
        assert!(off.detail.contains("not checked"), "{}", off.detail);

        let undeclared = integration_finding(
            "amont_agent",
            "greenbelay",
            None,
            &missing,
            &not_broken,
            &no_version,
        );
        assert_eq!(undeclared.level, Level::Ok);
        assert!(
            undeclared.detail.contains("not declared"),
            "{}",
            undeclared.detail
        );

        let ok = integration_finding(
            "amont_agent",
            "greenbelay",
            Some(&dependency("required")),
            &present,
            &not_broken,
            &version,
        );
        assert_eq!(ok.level, Level::Ok);
        assert!(
            ok.detail.contains("`greenbelay` 1.2.3"),
            "the config key is amont_agent, the binary greenbelay: {}",
            ok.detail
        );
    }

    /// A dangling link where the binary should be is a broken install:
    /// doctor names it as found, with the run blocker's own sentence when
    /// it is required, and as a gap when it is optional.
    #[cfg(unix)]
    #[test]
    fn a_dangling_integration_binary_is_named_as_found() {
        let root = greenlift_core::test_support::temp_dir("doctor-dangling");
        let dir = root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("greentopo");
        std::os::unix::fs::symlink(root.join("gone"), &link).unwrap();
        let dirs = [dir.clone()];
        let missing = |_: &str| false;
        let no_version = |_: &str| None;
        let not_runnable =
            |bin: &str| greenlift_policy::tooling::not_runnable_in(bin, &dirs, &[String::new()]);

        let required = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("required")),
            &missing,
            &not_runnable,
            &no_version,
        );
        assert_eq!(required.level, Level::Fail);
        assert_eq!(
            required.detail,
            format!(
                "required integration `greentopo` is found at `{}` but it is not a runnable \
                 file; reinstall `greentopo`, or set [integrations] greentopo = \"optional\" in \
                 relais.toml",
                link.display()
            )
        );

        let optional = integration_finding(
            "greentopo",
            "greentopo",
            Some(&dependency("optional")),
            &missing,
            &not_runnable,
            &no_version,
        );
        assert_eq!(optional.level, Level::Warn);
        assert_eq!(
            optional.detail,
            format!(
                "optional and `greentopo` is found at `{}` but it is not a runnable file; its \
                 checks are a reported gap, not a pass; reinstall `greentopo` to run them",
                link.display()
            )
        );

        // Nothing of the name there: the absence lines, unchanged.
        let absent = integration_finding(
            "amont",
            "amont",
            Some(&dependency("required")),
            &missing,
            &not_runnable,
            &no_version,
        );
        assert!(
            absent.detail.contains("`amont` is not on PATH"),
            "{}",
            absent.detail
        );
    }

    /// A lockfile with no setup declared warns and names the block; a
    /// declared setup is reported as ok; no lockfile says nothing.
    #[test]
    fn a_lockfile_without_a_declared_setup_is_a_warning_not_a_failure() {
        let toml = "schema_version = 1\n\
                    [[verification.profiles.default.commands]]\n\
                    argv = [\"npm\", \"test\"]\n";
        let policy = RepoPolicy::from_toml_str(toml).expect("policy parses");
        assert!(
            setup_finding(&policy, &[]).is_none(),
            "a Cargo or Go repository has nothing to install and gets no line"
        );
        let npm = greenlift_verify::repo::ECOSYSTEMS
            .iter()
            .find(|e| e.lockfile == "package-lock.json")
            .expect("npm is an ecosystem");
        let finding = setup_finding(&policy, &[npm]).expect("a line");
        assert_eq!(finding.component, "setup");
        assert_eq!(
            finding.level,
            Level::Warn,
            "never a failure: a docs profile may need nothing"
        );
        assert!(
            finding.detail.contains("package-lock.json present"),
            "{}",
            finding.detail
        );
        assert!(finding.detail.contains("`default`"), "{}", finding.detail);
        assert!(
            finding.detail.contains("may be unavailable"),
            "{}",
            finding.detail
        );
        assert!(
            finding.detail.contains("argv = [\"npm\", \"ci\"]"),
            "{}",
            finding.detail
        );
        assert!(
            !finding.detail.contains('\n'),
            "one line: {}",
            finding.detail
        );

        let declared = RepoPolicy::from_toml_str(&format!(
            "schema_version = 1\n\
             [[verification.profiles.default.setup]]\n\
             argv = [\"npm\", \"ci\"]\n{}",
            toml.trim_start_matches("schema_version = 1\n")
        ))
        .expect("policy parses");
        let finding = setup_finding(&declared, &[npm]).expect("a line");
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
    }

    fn status(seed_set: bool, dropped: &[(&str, &str)]) -> live_trial::Status {
        live_trial::Status {
            seed_set,
            admission: live_trial::Admission {
                admitted: Vec::new(),
                dropped: dropped
                    .iter()
                    .map(|(path, why)| live_trial::Dropped {
                        path: PathBuf::from(path),
                        why: (*why).to_string(),
                    })
                    .collect(),
            },
            usage: greenlift_ledger::TrialUsage {
                trials: 2,
                spend_micros: 30,
            },
        }
    }

    #[test]
    fn the_trial_envelope_reads_off_when_it_is_off() {
        let settings =
            MachineSettings::from_toml_str("schema_version = 1\n").expect("machine parses");
        let finding = trials_finding(&settings, None, Path::new("."));
        assert_eq!(finding.level, Level::Ok);
        assert_eq!(finding.detail, "off");
    }

    #[test]
    fn an_enabled_seeded_envelope_reports_admission_and_todays_usage() {
        let envelope = TrialEnvelope {
            enabled: true,
            seed: Some(1),
            max_daily_trials: 5,
            max_trial_cost_micros: 100,
            ..TrialEnvelope::default()
        };
        let finding = trials_status_line(&envelope, &status(true, &[("c.toml", "inadmissible")]));
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
        for expected in [
            "seed set",
            "admitted 0",
            "dropped 1 [c.toml (inadmissible)]",
            "today 2/5 trials, 30/100 micro-USD",
        ] {
            assert!(finding.detail.contains(expected), "{}", finding.detail);
        }
    }

    #[test]
    fn an_enabled_envelope_without_a_seed_is_a_doctor_failure() {
        let envelope = TrialEnvelope {
            enabled: true,
            ..TrialEnvelope::default()
        };
        let finding = trials_status_line(&envelope, &status(false, &[]));
        assert_eq!(finding.level, Level::Fail);
        assert!(finding.detail.contains("NO SEED"), "{}", finding.detail);
    }

    #[test]
    fn relocated_directories_are_named_and_flagged() {
        let findings = directory_findings();
        let directories: Vec<&Finding> = findings
            .iter()
            .filter(|finding| finding.component == "directories")
            .collect();
        assert_eq!(directories.len(), 2, "config and state");
        for finding in directories {
            match paths::dir_override(paths::CONFIG_DIR_ENV).is_some()
                || paths::dir_override(paths::STATE_DIR_ENV).is_some()
            {
                // Under `cargo test` neither override is normally set;
                // the release scenarios set both, and then the line must
                // say the environment moved the machine authority.
                true if finding.level == Level::Warn => {
                    assert!(
                        finding.detail.contains("relocated by"),
                        "{}",
                        finding.detail
                    )
                }
                _ => assert!(
                    finding.detail.contains("directory is"),
                    "{}",
                    finding.detail
                ),
            }
        }
    }

    /// A ledger that opens but cannot say what schema it is was reported
    /// as `✓ ok` and exited 0 (C4): relais writes every run through this
    /// database, and "unreadable" is not a pass.
    #[test]
    fn an_unreadable_ledger_schema_is_a_failure_with_the_reason() {
        let path = Path::new("/somewhere/ledger.sqlite");
        let good = ledger_schema_finding(path, Ok(7));
        assert_eq!(good.level, Level::Ok);
        assert!(good.ok());
        assert!(good.detail.contains("schema v7"), "{}", good.detail);

        let bad = ledger_schema_finding(
            path,
            Err(greenlift_ledger::LedgerError::Corrupt {
                what: "the migration count".into(),
                detail: "no such table: schema_migrations".into(),
            }),
        );
        assert_eq!(bad.level, Level::Fail, "{}", bad.detail);
        assert!(!bad.ok());
        // The error text travels with the finding, or the reader has
        // nothing to act on.
        assert!(
            bad.detail.contains("no such table: schema_migrations"),
            "{}",
            bad.detail
        );
        assert!(
            DoctorReport {
                findings: vec![bad]
            }
            .failed(),
            "an unreadable schema makes `relais doctor` exit non-zero"
        );
    }

    /// `render` used to fall through `_ => "✗"`, so a level it did not
    /// recognise printed as a blocker while `failed()` ignored it. The
    /// enum makes the two agree by construction.
    #[test]
    fn every_level_renders_as_its_own_mark() {
        let marks: Vec<&str> = [Level::Ok, Level::Warn, Level::Fail]
            .iter()
            .map(|level| level.mark())
            .collect();
        assert_eq!(marks, vec!["✓", "!", "✗"]);
        let report = DoctorReport {
            findings: vec![
                Finding {
                    component: "a",
                    level: Level::Ok,
                    detail: "fine".into(),
                },
                Finding {
                    component: "b",
                    level: Level::Warn,
                    detail: "a gap".into(),
                },
            ],
        };
        assert!(!report.failed(), "a warning is not a blocker");
        let rendered = report.render();
        assert!(rendered.contains("✓ a"), "{rendered}");
        assert!(rendered.contains("! b"), "{rendered}");
        assert!(!rendered.contains("fix the ✗"), "{rendered}");
        // The JSON form carries the level as the same three words the
        // text form is built from.
        let json = serde_json::to_string(&report).expect("serializes");
        assert!(json.contains("\"level\":\"ok\""), "{json}");
        assert!(json.contains("\"level\":\"warn\""), "{json}");
    }

    /// Retained worktrees are a `!` that names the sweep and the size,
    /// never a blocker; none is a pass; a scan that could not run says so.
    #[test]
    fn retained_worktrees_are_a_warning_naming_the_sweep() {
        use greenlift_admission::workspace::{RetainedWorktree, WorkspaceError};
        let none = worktrees_finding(Ok(Vec::new()));
        assert_eq!(none.level, Level::Ok, "{}", none.detail);
        let some = worktrees_finding(Ok(vec![
            RetainedWorktree {
                run_id: "run-1".into(),
                path: PathBuf::from("/state/worktrees/run-1/task"),
                bytes: 1000,
            },
            RetainedWorktree {
                run_id: "run-2".into(),
                path: PathBuf::from("/state/runs/run-2/worktree"),
                bytes: 24,
            },
        ]));
        assert_eq!(some.level, Level::Warn, "{}", some.detail);
        assert!(some.detail.contains("2 run worktree(s)"), "{}", some.detail);
        assert!(some.detail.contains("1024 bytes"), "{}", some.detail);
        assert!(
            some.detail.contains("relais resume --retire"),
            "{}",
            some.detail
        );
        let unscanned = worktrees_finding(Err(WorkspaceError::Git("boom".into())));
        assert_eq!(unscanned.level, Level::Fail);
        assert!(unscanned.detail.contains("boom"), "{}", unscanned.detail);
    }

    /// Leftover `/tmp/rl-*` directories are a `!` naming the count
    /// and the bytes, never a blocker; none is a pass; a scan that could
    /// not run says so.
    #[test]
    fn temp_strays_are_a_warning_naming_the_count_and_bytes() {
        let none = strays_finding(Ok((0, 0)));
        assert_eq!(none.level, Level::Ok, "{}", none.detail);
        let some = strays_finding(Ok((2, 1024)));
        assert_eq!(some.level, Level::Warn, "{}", some.detail);
        assert!(some.detail.contains("2 /tmp/rl-*"), "{}", some.detail);
        assert!(some.detail.contains("1024 bytes"), "{}", some.detail);
        let unscanned = strays_finding(Err(std::io::Error::other("boom")));
        assert_eq!(
            unscanned.level,
            Level::Warn,
            "a count of scratch directories is information, never a blocker: {}",
            unscanned.detail
        );
        assert!(unscanned.detail.contains("boom"), "{}", unscanned.detail);

        // The claim in this finding's own text — "safe to remove by
        // hand" — is only true if it cannot stop a run. `/tmp` is shared
        // with every process on the machine, so an unreadable entry
        // there says nothing about the work doctor was asked about.
        let report = DoctorReport {
            findings: vec![strays_finding(Err(std::io::Error::other("boom")))],
        };
        assert!(!report.failed(), "an unscannable /tmp must not fail doctor");
    }

    /// `count_strays` counts only `{SCRATCH_PREFIX}*` directories and
    /// dangling `{SCRATCH_PREFIX}*` links directly under the root, and a
    /// root that does not exist is none,
    /// not a failure.
    #[test]
    fn count_strays_finds_scratch_prefixed_directories_and_dangling_links() {
        let dir = greenlift_core::test_support::short_temp_dir("doctor-strays");
        let root = dir.to_path_buf();
        std::fs::create_dir(root.join("rl-a-1-1")).expect("a stray");
        std::fs::write(root.join("rl-a-1-1").join("f"), b"12345").expect("a file");
        std::fs::create_dir(root.join("rl-b-1-2")).expect("another stray");
        std::fs::write(root.join("not-rl"), b"ignored").expect("a non-stray file");
        // A directory `short_temp_dir` left before the prefix was
        // unified. A machine that ran relais between the two changes
        // carries these, and stopping counting them the moment the
        // prefix changed would report that machine clean.
        std::fs::create_dir(root.join("relais-old-1-3")).expect("a legacy stray");
        let (count, bytes) = count_strays(&root).expect("scan");
        assert_eq!(count, 3, "both the current prefix and the legacy one");
        assert_eq!(bytes, 5);
        #[cfg(unix)]
        {
            // A link whose target is gone is counted; one that still resolves is not.
            std::os::unix::fs::symlink(root.join("gone"), root.join("rl-dangling"))
                .expect("a dangling link");
            std::os::unix::fs::symlink(root.join("not-rl"), root.join("rl-live"))
                .expect("a live link");
            let (count, bytes) = count_strays(&root).expect("scan");
            assert_eq!(count, 4, "the dangling link joins the directories");
            assert_eq!(bytes, 5);
        }
        assert_eq!(
            count_strays(&root.join("absent")).expect("absent is none"),
            (0, 0)
        );
    }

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
                            {"type": "command", "command": "/opt/relais/bin/relais hook", "timeout": 3}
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
                            {"type": "command", "command": "/opt/relais/bin/relais hook", "timeout": required}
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

    /// A relais command recorded ONLY in `settings.local.json` — the file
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
                            {"type": "command", "command": "/opt/relais/bin/relais hook", "timeout": 3}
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

    /// Two settings files recording a relais command is a finding of its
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
                        {"type": "command", "command": "/opt/relais/bin/relais hook"}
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
                        {"type": "command", "command": "/opt/relais/bin/relais hook", "timeout": 60}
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
        let command = "/opt/relais/bin/relais hook";
        let relais = serde_json::json!([{"type": "command", "command": command}]);
        let stale = [
            // The SendMessage matcher of the hook-side native path.
            serde_json::json!({"hooks": {
                "PreToolUse": [{"matcher": "Agent|Task|SendMessage", "hooks": relais}]
            }}),
            // The current matcher with relais's WorktreeCreate entry left.
            serde_json::json!({"hooks": {
                "PreToolUse": [{"matcher": "Agent|Task", "hooks": relais}],
                "WorktreeCreate": [{"hooks": relais}]
            }}),
        ];
        for old in stale {
            std::fs::write(&settings, old.to_string()).expect("write");
            let finding = hook_wiring_finding(merged_roots(&dir, None)).expect("a finding");
            assert_eq!(finding.level, Level::Warn, "{}", finding.detail);
            assert!(
                finding.detail.contains("relais install --claude"),
                "{}",
                finding.detail
            );
        }

        let mut current = serde_json::json!({});
        crate::install::settings::apply_hooks(
            &mut current,
            std::path::Path::new("/opt/relais/bin/relais"),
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
    /// that is relais's promise — it never reads as a working guard.
    #[test]
    fn a_command_that_does_not_exist_never_reads_as_a_refusal() {
        let health = probe_recorded_hook("/nonexistent/relais-does-not-exist hook");
        assert_ne!(
            health,
            HookHealth::Refused,
            "a command that does not exist cannot have refused anything"
        );
    }

    fn switch() -> AliasSwitch {
        AliasSwitch {
            alias: "sonnet".into(),
            from: "claude-sonnet-5".into(),
            to: "claude-sonnet-5-5".into(),
            last_from: "2026-09-28T17:35:12.5+00:00".into(),
            first_to: "2026-09-28T20:08:40+00:00".into(),
        }
    }

    #[test]
    fn an_alias_switch_is_one_warning_naming_both_models_and_both_times() {
        let findings = alias_drift_findings(&[switch()]);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].level, Level::Warn);
        assert_eq!(
            findings[0].detail,
            "alias sonnet now runs claude-sonnet-5-5 (since 2026-09-28T20:08); before: \
             claude-sonnet-5 (until 2026-09-28T17:35) — figures straddling the switch mix \
             two models"
        );
    }

    #[test]
    fn no_switch_reads_as_no_alias_drift() {
        let findings = alias_drift_findings(&[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].level, Level::Ok);
        assert_eq!(findings[0].detail, "no alias drift");
    }

    fn priced(ids: &[&str]) -> PricingConfig {
        PricingConfig::Table(PriceTable {
            version: "v".into(),
            models: vec![greenlift_core::orchestration::ModelPrice {
                ids: ids.iter().map(|id| id.to_string()).collect(),
                input: 1,
                output: 1,
                cache_read: 1,
                cache_write_5m: 1,
                cache_write_1h: 1,
                fast_input: None,
                fast_output: None,
            }],
        })
    }

    #[test]
    fn a_model_without_a_price_entry_is_warned_once_and_no_price_is_suggested() {
        let models = vec![
            "claude-sonnet-5".to_string(),
            "claude-sonnet-5-5".to_string(),
        ];
        let findings = pricing_findings(&models, &priced(&["claude-sonnet-5"]));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].level, Level::Warn);
        assert_eq!(
            findings[0].detail,
            "claude-sonnet-5-5 has no [pricing] entry; orchestration usage on it prices as \
             unknown"
        );
    }

    #[test]
    fn a_machine_without_a_pricing_table_gets_one_line_not_one_per_model() {
        let models = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let findings = pricing_findings(&models, &PricingConfig::Unconfigured);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].detail.contains("unconfigured"), "{findings:?}");
        assert!(pricing_findings(&models, &PricingConfig::Unread).is_empty());
    }

    #[test]
    fn every_model_priced_is_an_ok_line() {
        let models = vec!["claude-sonnet-5".to_string()];
        let findings = pricing_findings(&models, &priced(&["claude-sonnet-5"]));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].level, Level::Ok);
    }

    fn effort(name: &str) -> EffortId {
        EffortId::parse(name).expect("a valid effort identifier")
    }

    fn cli_2_1_284() -> CliEffortProbe {
        probe(catalog::parse_cli_efforts(include_str!(
            "../../../greenlift-policy/tests/fixtures/help/claude-2.1.284.txt"
        )))
    }

    fn probe(fact: EffortSet) -> CliEffortProbe {
        CliEffortProbe::read(fact)
    }

    fn profile(id: &str, effort_id: Option<&str>) -> ModelProfile {
        ModelProfile {
            id: id.to_string(),
            effort: effort_id.map(effort),
            max_effort: None,
        }
    }

    fn rendered(finding: Finding) -> String {
        DoctorReport {
            findings: vec![finding],
        }
        .render()
    }

    fn no_line_is_wider_than_80(text: &str) {
        for line in text.lines() {
            assert!(line.chars().count() <= 80, "{} cols: {line}", line.len());
        }
    }

    /// With nothing in machine.toml the finding shows the CLI list from
    /// `--help` and names the two facts nobody stated, and offers the
    /// block to paste — all inside 80 columns.
    #[test]
    fn the_effort_finding_reports_unknown_facts_and_offers_the_block() {
        let models = vec![
            profile("claude-sonnet-5-5", None),
            profile("claude-haiku-4-5", None),
        ];
        let finding = effort_finding(
            &models,
            &cli_2_1_284(),
            &EffortSettings::default(),
            &effort("high"),
        );
        assert_eq!(finding.component, "effort");
        assert_eq!(finding.level, Level::Warn);
        let text = rendered(finding);
        assert!(
            text.contains("cli accepts: low, medium, high, xhigh, max"),
            "{text}"
        );
        assert!(
            text.contains("claude-sonnet-5-5: undetermined; cli-accepted known, model")
                && text.contains("support unknown, order unknown"),
            "{text}"
        );
        assert!(text.contains("[[efforts.models]]"), "{text}");
        assert!(text.contains("ids = [\"claude-haiku-4-5\"]"), "{text}");
        assert!(
            !text.lines().any(|line| {
                let line = line.trim_start();
                line.starts_with("order =") || line.starts_with("supported =")
            }),
            "a fact is offered as a comment, never asserted: {text}"
        );
        no_line_is_wider_than_80(&text);
    }

    #[test]
    fn a_configured_model_prints_its_admissible_set_in_order() {
        let settings = EffortSettings {
            order: Some(vec![effort("low"), effort("medium"), effort("high")]),
            models: vec![greenlift_policy::policy::EffortModelEntry {
                ids: vec!["sonnet".into()],
                supported: Some(vec![effort("high"), effort("low")]),
                order: None,
            }],
        };
        let finding = effort_finding(
            &[profile("sonnet", Some("high"))],
            &cli_2_1_284(),
            &settings,
            &effort("high"),
        );
        assert_eq!(finding.level, Level::Ok);
        assert!(
            finding
                .detail
                .contains("sonnet: low, high (up to max_effort high)"),
            "{}",
            finding.detail
        );
        assert!(!finding.detail.contains("machine.toml"), "nothing to add");
    }

    #[test]
    fn a_model_without_effort_control_and_a_cli_without_the_flag_are_named() {
        let settings = EffortSettings {
            order: Some(vec![effort("low"), effort("high")]),
            models: vec![greenlift_policy::policy::EffortModelEntry {
                ids: vec!["haiku".into()],
                supported: Some(vec![]),
                order: None,
            }],
        };
        let finding = effort_finding(
            &[profile("haiku", None)],
            &cli_2_1_284(),
            &settings,
            &effort("high"),
        );
        assert!(
            finding
                .detail
                .contains("haiku: none admissible; unsupported: model support"),
            "{}",
            finding.detail
        );
        let no_flag = effort_finding(
            &[profile("haiku", None)],
            &probe(EffortSet::Unsupported),
            &settings,
            &effort("high"),
        );
        assert!(
            no_flag
                .detail
                .contains("cli accepts: nothing (no --effort flag"),
            "{}",
            no_flag.detail
        );
        assert_eq!(no_flag.level, Level::Ok, "no effort is configured");
    }

    /// A configured effort on a CLI with no `--effort` flag is refused by
    /// the adapter on every run, so doctor warns rather than says ok.
    #[test]
    fn a_configured_effort_on_a_cli_without_the_flag_is_a_warning() {
        let settings = EffortSettings {
            order: Some(vec![effort("low"), effort("high")]),
            models: vec![greenlift_policy::policy::EffortModelEntry {
                ids: vec!["sonnet".into()],
                supported: Some(vec![effort("low"), effort("high")]),
                order: None,
            }],
        };
        let finding = effort_finding(
            &[profile("sonnet", Some("high"))],
            &probe(EffortSet::Unsupported),
            &settings,
            &effort("high"),
        );
        assert_eq!(finding.level, Level::Warn, "{}", finding.detail);
        let text = finding.detail.replace('\n', " ");
        assert!(
            text.contains("sonnet: effort high is configured but the cli has no --effort"),
            "{text}"
        );
        assert!(text.contains("will be blocked"), "{text}");
    }

    /// A configured effort the cli lists levels WITHOUT is refused by the
    /// adapter just the same, so it warns too, naming what is accepted.
    /// An accepted effort is ok. Falsified: with the `Known` refusal arm
    /// answering `None`, this test failed on the level; restored.
    #[test]
    fn a_configured_effort_the_cli_does_not_list_is_a_warning() {
        let settings = EffortSettings {
            order: Some(vec![effort("low"), effort("high")]),
            models: vec![greenlift_policy::policy::EffortModelEntry {
                ids: vec!["sonnet".into()],
                supported: Some(vec![effort("low"), effort("high")]),
                order: None,
            }],
        };
        let finding = effort_finding(
            &[profile("sonnet", Some("high"))],
            &probe(EffortSet::Known(vec![effort("low"), effort("medium")])),
            &settings,
            &effort("high"),
        );
        assert_eq!(finding.level, Level::Warn, "{}", finding.detail);
        // Wrapping indents continuation lines, so compare with whitespace
        // collapsed rather than byte for byte.
        let text = finding
            .detail
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("sonnet: effort high is configured but the cli does not accept it (accepts: low, medium)"),
            "{text}"
        );
        let accepted = effort_finding(
            &[profile("sonnet", Some("high"))],
            &probe(EffortSet::Known(vec![effort("low"), effort("high")])),
            &settings,
            &effort("high"),
        );
        assert_eq!(accepted.level, Level::Ok, "{}", accepted.detail);
    }

    /// A harness that could not be found or probed says so, on its own
    /// line, and never blames a `--help` that was not read.
    #[test]
    fn a_harness_that_could_not_be_probed_is_named_not_blamed_on_help() {
        let failed = CliEffortProbe::failed("no claude".into());
        assert_eq!(failed.fact, EffortSet::Unknown);
        let finding = effort_finding(
            &[profile("sonnet", None)],
            &failed,
            &EffortSettings::default(),
            &effort("high"),
        );
        let text = finding.detail.clone();
        assert!(
            text.lines()
                .any(|line| line.contains("harness not probed: no claude")),
            "{text}"
        );
        assert!(!text.contains("no list in --help"), "{text}");
        let template = effort_template(&["sonnet".to_string()], &failed);
        assert!(
            template.contains("harness not probed: no claude"),
            "{template}"
        );
        assert!(!template.contains("no list in --help"), "{template}");
        let unlisted = effort_finding(
            &[profile("sonnet", None)],
            &probe(EffortSet::Unknown),
            &EffortSettings::default(),
            &effort("high"),
        );
        assert!(
            unlisted.detail.contains("--effort has no list in --help"),
            "{}",
            unlisted.detail
        );
    }

    /// An identifier no code names is printed in its place in the order.
    #[test]
    fn an_unfamiliar_effort_is_printed_in_its_ordered_position() {
        let order = vec![
            effort("low"),
            effort("high"),
            effort("ultra"),
            effort("max"),
        ];
        let settings = EffortSettings {
            order: Some(order.clone()),
            models: vec![greenlift_policy::policy::EffortModelEntry {
                ids: vec!["sonnet".into()],
                supported: Some(vec![effort("max"), effort("ultra"), effort("low")]),
                order: None,
            }],
        };
        let finding = effort_finding(
            &[profile("sonnet", Some("ultra"))],
            &probe(Fact::Known(order)),
            &settings,
            &effort("max"),
        );
        assert_eq!(finding.level, Level::Ok, "{}", finding.detail);
        assert!(
            finding
                .detail
                .contains("sonnet: low, ultra, max (up to max_effort max)"),
            "{}",
            finding.detail
        );
    }

    #[test]
    fn the_template_prefills_the_cli_list_and_asserts_nothing_else() {
        let text = effort_template(&["claude-sonnet-5-5".to_string()], &cli_2_1_284());
        assert!(
            text.contains("# cli accepts: low, medium, high, xhigh, max"),
            "{text}"
        );
        assert!(
            text.contains("# order = [\"low\", \"medium\", \"high\", \"xhigh\", \"max\"]"),
            "{text}"
        );
        assert!(text.contains("# supported = ["), "{text}");
        assert!(text.contains("[efforts]"), "{text}");
        no_line_is_wider_than_80(&text);
        let unknown = effort_template(&["m".to_string()], &probe(EffortSet::Unknown));
        assert!(unknown.contains("cli accepts: unknown"), "{unknown}");
        assert!(
            unknown.contains("<lowest>"),
            "no list is guessed: {unknown}"
        );
        assert!(!unknown.contains("\"low\""), "{unknown}");
    }

    #[test]
    fn a_long_list_wraps_inside_the_column_budget() {
        let many: Vec<EffortId> = (0..14).map(|n| effort(&format!("level-{n}"))).collect();
        let text = effort_template(
            &["a-rather-long-model-identifier".to_string()],
            &probe(Fact::Known(many)),
        );
        no_line_is_wider_than_80(&text);
        assert!(text.contains("level-13"), "{text}");
    }

    fn machine_with(extra: &str) -> MachineSettings {
        MachineSettings::from_toml_str(&format!("schema_version = 1\n{extra}"))
            .expect("a valid machine.toml")
    }

    /// The host sizing greengate would resolve from no keys and `cores`
    /// detected cores: hermetic, never this machine's git config.
    fn host(cores: u32) -> greenharness_slots::host::HostSizing {
        host_with(|_| None, &[], cores)
    }

    fn host_with(
        env: impl Fn(&str) -> Option<String>,
        rows: &[(String, String, String)],
        cores: u32,
    ) -> greenharness_slots::host::HostSizing {
        greenharness_slots::host::resolve(
            env,
            rows,
            greenharness_slots::host::Resolved {
                value: cores,
                source: greenharness_slots::host::Source::Detected,
            },
        )
    }

    /// One `--global` git config row, as the crate reads it.
    fn global_row(key: &str, value: &str) -> (String, String, String) {
        ("global".into(), key.to_ascii_lowercase(), value.into())
    }

    const NONE: Result<Vec<(String, String)>, LegacyReadError> = Ok(Vec::new());

    fn details(findings: &[Finding]) -> Vec<&str> {
        findings.iter().map(|f| f.detail.as_str()).collect()
    }

    #[test]
    fn doctor_shows_max_heavy_commands_the_slot_directory_and_the_width() {
        // 16 logical cores, 8 physical: a coordinator cap of 4, 4 slots.
        let default = heavy_findings(&machine_with(""), 16, &host(8), &NONE);
        assert_eq!(default.len(), 2, "{default:?}");
        assert!(default.iter().all(|f| f.level == Level::Ok));
        assert!(
            default[0].detail.contains("max_heavy_commands 4")
                && default[0].detail.contains("shared host slots in")
                && default[0].detail.contains("sized from the load"),
            "on by default, in greengate's directory: {}",
            default[0].detail
        );
        assert_eq!(
            default[1].detail,
            "a weight-1 command runs 2 jobs at a time: 8 cores shared by 4 host slots"
        );
        let off = heavy_findings(
            &machine_with("[resources]\nshared_host_slots = \"off\"\n"),
            16,
            &host(8),
            &NONE,
        );
        assert!(
            off[0].detail.contains("no shared host slots"),
            "{:?}",
            details(&off)
        );
        assert_eq!(
            off[1].detail,
            "a weight-1 command runs 2 jobs at a time: 8 cores shared by 4 coordinator tokens"
        );
        // The width lines fit in 80 columns.
        for width in [&default[1], &off[1]] {
            assert!(width.detail.len() <= 80, "{}", width.detail);
        }
    }

    #[test]
    fn a_host_slots_setting_is_deprecated_and_says_which_value_applies() {
        let set = heavy_findings(
            &machine_with(
                "[concurrency]\nmax_heavy_commands = 3\n[resources]\nshared_host_slots = \"/run/slots\"\nhost_slots = 2\n",
            ),
            16,
            &host(8),
            &NONE,
        );
        assert_eq!(set.len(), 3, "{:?}", details(&set));
        assert!(
            set[0].detail.contains("max_heavy_commands 3"),
            "{}",
            set[0].detail
        );
        assert!(
            set[0].detail.contains("/run/slots") && set[0].detail.contains("2 fixed"),
            "{}",
            set[0].detail
        );
        assert_eq!(
            set[1].detail,
            "a weight-1 command runs 4 jobs at a time: 8 cores shared by 2 host slots"
        );
        assert_eq!(set[2].level, Level::Warn);
        assert_eq!(
            set[2].detail,
            "[resources] host_slots = 2 is deprecated (it wins): relais uses 2, greengate uses \
             auto. Fix: remove host_slots from machine.toml"
        );
    }

    #[test]
    fn greengate_host_slots_from_the_environment_wins_over_host_slots() {
        let env =
            |name: &str| (name == greenharness_slots::host::SLOTS_ENV).then(|| "5".to_string());
        let set = heavy_findings(
            &machine_with("[resources]\nhost_slots = 2\n"),
            16,
            &host_with(env, &[], 8),
            &NONE,
        );
        assert!(set[0].detail.contains("5 fixed"), "{}", set[0].detail);
        assert!(
            set[2]
                .detail
                .contains("(GREENGATE_HOST_SLOTS wins over it): relais uses 5"),
            "{}",
            set[2].detail
        );
    }

    #[test]
    fn an_unusable_slot_directory_is_a_doctor_finding_and_a_deliberate_zero_is_not() {
        let unsafe_dir = |_: &std::path::Path| Some("mode 0755".to_string());
        let found = slots_unavailable_finding(&machine_with(""), &host(8), unsafe_dir)
            .expect("an unsafe directory is reported");
        assert_eq!(found.level, Level::Warn);
        assert!(found.detail.contains("mode 0755"), "{}", found.detail);
        let env = |name: &str| (name == greenharness_slots::host::SLOTS_ENV).then(|| "0".into());
        let by_env = host_with(env, &[], 8);
        let by_git = host_with(|_| None, &[global_row("greengate.hostSlots", "0")], 8);
        assert!(slots_unavailable_finding(&machine_with(""), &by_env, unsafe_dir).is_none());
        assert!(slots_unavailable_finding(&machine_with(""), &by_git, unsafe_dir).is_none());
        assert!(slots_unavailable_finding(
            &machine_with("[resources]\nhost_slots = 0\n"),
            &host(8),
            unsafe_dir
        )
        .is_none());
        assert!(slots_unavailable_finding(
            &machine_with("[resources]\nshared_host_slots = \"off\"\n"),
            &host(8),
            unsafe_dir
        )
        .is_none());
        assert!(slots_unavailable_finding(&machine_with(""), &host(8), |_| None).is_none());
    }

    #[test]
    fn host_slots_off_names_the_setting_that_turned_them_off() {
        let by_git = heavy_findings(
            &machine_with(""),
            16,
            &host_with(|_| None, &[global_row("greengate.hostSlots", "0")], 8),
            &NONE,
        );
        assert!(
            by_git[0].detail.ends_with(
                "no shared host slots: greengate.hostSlots 0 (git config --global) turns them \
                 off. Fix: git config --global --unset greengate.hostSlots"
            ),
            "{}",
            by_git[0].detail
        );
        assert!(
            by_git[1].detail.ends_with("4 coordinator tokens"),
            "{}",
            by_git[1].detail
        );
        let env =
            |name: &str| (name == greenharness_slots::host::SLOTS_ENV).then(|| "0".to_string());
        let by_env = heavy_findings(&machine_with(""), 16, &host_with(env, &[], 8), &NONE);
        assert!(
            by_env[0]
                .detail
                .contains("GREENGATE_HOST_SLOTS=0 turns them off. Fix: unset GREENGATE_HOST_SLOTS"),
            "{}",
            by_env[0].detail
        );
        let by_file = heavy_findings(
            &machine_with("[resources]\nhost_slots = 0\n"),
            16,
            &host(8),
            &NONE,
        );
        assert!(
            by_file[0]
                .detail
                .contains("[resources] host_slots = 0 turns them off. Fix: remove host_slots"),
            "{}",
            by_file[0].detail
        );
        assert!(
            by_file[2]
                .detail
                .contains("relais uses off, greengate uses auto"),
            "{}",
            by_file[2].detail
        );
    }

    #[test]
    fn the_key_resolution_warnings_are_said_on_one_line() {
        let bad = heavy_findings(
            &machine_with(""),
            16,
            &host_with(
                |name| (name == greenharness_slots::host::CORES_ENV).then(|| "abc".to_string()),
                &[],
                8,
            ),
            &NONE,
        );
        assert_eq!(bad.len(), 3, "{:?}", details(&bad));
        assert_eq!(bad[2].level, Level::Warn);
        // Pins the crate's warning format the doctor flattens.
        assert!(
            bad[2].detail.contains("GREENGATE_HOST_CORES")
                && bad[2].detail.contains(". Fix: unset GREENGATE_HOST_CORES")
                && !bad[2].detail.contains('\n'),
            "{}",
            bad[2].detail
        );
    }

    #[test]
    fn a_legacy_amont_host_key_is_ignored_and_the_fix_is_named() {
        let rows = [
            ("amont.hostslots".to_string(), "3".to_string()),
            ("amont.hostcores".to_string(), "4".to_string()),
            ("amont.other".to_string(), "x".to_string()),
        ];
        let found = legacy_host_key_findings(&rows);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|f| f.level == Level::Warn));
        assert_eq!(
            found[0].detail,
            "amont.hostSlots = 3 in git config --global is ignored: greengate 4.0 and relais \
             read greengate.hostSlots. Fix: greengate migrate --global"
        );
        assert!(
            found[1].detail.starts_with("amont.hostCores = 4"),
            "{}",
            found[1].detail
        );
        assert!(legacy_host_key_findings(&[]).is_empty());
    }

    #[test]
    fn the_legacy_read_tells_no_keys_from_a_failed_git() {
        assert_eq!(
            legacy_rows_from(Some(0), b"amont.hostSlots 3\n", b""),
            Ok(vec![("amont.hostslots".to_string(), "3".to_string())])
        );
        assert_eq!(legacy_rows_from(Some(1), b"", b""), Ok(Vec::new()));
        let failed = legacy_rows_from(Some(3), b"", b"fatal: bad config line 4");
        assert_eq!(
            failed.as_ref().map_err(ToString::to_string),
            Err("git exited 3 (fatal: bad config line 4)".to_string())
        );
        let warned = heavy_findings(&machine_with(""), 16, &host(8), &failed);
        assert!(
            warned.last().unwrap().detail.contains("could not be read")
                && warned.last().unwrap().level == Level::Warn,
            "{:?}",
            details(&warned)
        );
    }

    /// One volume with the space a test gives it.
    #[derive(Debug)]
    struct OneVolume(u64);

    impl greenlift_core::disk::DiskProbe for OneVolume {
        fn volume_of(&self, _path: &Path) -> Option<greenlift_core::disk::Volume> {
            Some(greenlift_core::disk::Volume {
                id: 1,
                mount: "/data".into(),
                available: self.0,
            })
        }
    }

    #[test]
    fn doctor_prints_a_disk_line_per_volume_and_marks_one_below_the_floor() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let paths = [PathBuf::from("/data/a"), PathBuf::from("/data/b")];
        let low = disk_findings(
            &machine_with(""),
            &OneVolume(5 * GIB + GIB / 5),
            &paths,
            |_| 2 * GIB,
        );
        assert_eq!(low.len(), 1, "two paths on one device are one volume");
        assert_eq!(low[0].component, "disk");
        assert_eq!(low[0].level, Level::Warn);
        assert_eq!(
            low[0].detail,
            "5.2 GiB available on /data, floor 8.0 GiB, reserved 2.0 GiB (below floor)"
        );
        let ok = disk_findings(&machine_with(""), &OneVolume(50 * GIB), &paths, |_| 0);
        assert_eq!(ok[0].level, Level::Ok);
        assert!(!ok[0].detail.contains("below floor"), "{}", ok[0].detail);
        let tuned = disk_findings(
            &machine_with("[resources]\nmin_free_bytes = 1073741824\n"),
            &OneVolume(5 * GIB),
            &paths,
            |_| 0,
        );
        assert!(
            tuned[0].detail.contains("floor 1.0 GiB"),
            "{}",
            tuned[0].detail
        );
        let rendered = DoctorReport { findings: low }.render();
        assert!(rendered.contains("disk"), "{rendered}");
    }

    #[test]
    fn where_nothing_can_be_measured_the_disk_is_unknown_and_never_blocks() {
        #[derive(Debug)]
        struct Blind;
        impl greenlift_core::disk::DiskProbe for Blind {
            fn volume_of(&self, _path: &Path) -> Option<greenlift_core::disk::Volume> {
                None
            }
        }
        let found = disk_findings(&machine_with(""), &Blind, &[PathBuf::from("/x")], |_| 0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].level, Level::Ok);
        assert!(found[0].detail.contains("unknown"), "{}", found[0].detail);
    }

    #[test]
    fn a_machine_toml_without_sandbox_has_no_sandbox_finding() {
        assert!(sandbox_finding(&machine_with("")).is_none());
    }

    #[test]
    fn leftover_hook_worktree_records_are_named_and_none_when_absent() {
        let dir = std::env::temp_dir().join(format!("relais-hookwt-{}", std::process::id()));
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

    /// A `[sandbox]` section, keys and all, is reported as one line saying
    /// it is no longer read: in the text report and in `--json`.
    #[test]
    fn a_sandbox_section_is_reported_as_no_longer_read() {
        let machine = machine_with("[sandbox]\nenabled = true\nwritable = [\"~/scratch\"]\n");
        let finding = sandbox_finding(&machine).expect("a finding");
        let sentence = "[sandbox] in machine.toml is no longer read: relais dispatches run as \
                        native agents under Claude Code's own sandbox";
        assert_eq!(finding.level, Level::Warn);
        assert_eq!(finding.detail, sentence);
        let report = DoctorReport {
            findings: vec![finding],
        };
        assert!(report.render().contains(sentence), "{}", report.render());
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["findings"][0]["component"], "sandbox");
        assert_eq!(json["findings"][0]["detail"], sentence);
    }

    #[test]
    fn an_invalid_holdout_attach_fails_the_machine_toml_finding() {
        let error = MachineSettings::from_toml_str(
            "schema_version = 1\n[holdouts]\nstore = \"s\"\n[holdouts.r.x]\npath = \"p\"\n\
             overlay = \"o\"\ncommand = { argv = [\"true\"], junit = \"j.xml\" }\n\
             [holdouts.r.x.attach]\ntask_types = [\"bogus\"]\npaths = [\"src\"]\n",
        )
        .expect_err("a bogus task type is refused");
        let finding = machine_invalid_finding(&error);
        assert_eq!(finding.component, "machine.toml");
        assert_eq!(finding.level, Level::Fail);
        for needle in [
            "[holdouts.r.x].attach.task_types",
            "review-fix",
            "mechanical",
        ] {
            assert!(finding.detail.contains(needle), "{}", finding.detail);
        }
    }

    fn workspace_facts() -> WorkspaceFacts {
        WorkspaceFacts {
            machine: greenlift_policy::policy::WorkspaceMode::Auto,
            env_workspace: None,
            ci: None,
            repo_opts_out_of_in_place: false,
            linked_worktree: Some(false),
        }
    }

    /// A primary checkout forks; a linked worktree is edited in place; and
    /// each says why, so the line explains itself on a machine nobody set up.
    #[test]
    fn the_workspace_line_names_the_mode_and_why() {
        let primary =
            workspace_finding(&workspace_facts(), &CowProbe::Ok, &LeftoverScan::default());
        assert_eq!(primary.level, Level::Ok);
        assert_eq!(
            primary.detail,
            "fork (a primary checkout); copy-on-write ok"
        );

        let linked = WorkspaceFacts {
            linked_worktree: Some(true),
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(&linked, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "in_place (a linked worktree); copy-on-write ok"
        );

        let opted_out = WorkspaceFacts {
            repo_opts_out_of_in_place: true,
            ..linked
        };
        assert_eq!(
            workspace_finding(&opted_out, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "fork (this repository sets [workspace] in_place = false); copy-on-write ok"
        );
    }

    /// CI and the environment variable isolate, and the line says which did.
    #[test]
    fn ci_and_the_environment_are_named_as_the_reason_for_isolation() {
        let ci = WorkspaceFacts {
            ci: Some("true".into()),
            ..workspace_facts()
        };
        let finding = workspace_finding(&ci, &CowProbe::Ok, &LeftoverScan::default());
        assert_eq!(finding.level, Level::Ok);
        assert_eq!(
            finding.detail,
            "isolated (CI is set); no dependencies are seeded"
        );

        let env = WorkspaceFacts {
            env_workspace: Some("isolated".into()),
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(&env, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "isolated (RELAIS_WORKSPACE=isolated); no dependencies are seeded"
        );

        let machine = WorkspaceFacts {
            machine: greenlift_policy::policy::WorkspaceMode::Isolated,
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(&machine, &CowProbe::Ok, &LeftoverScan::default()).detail,
            "isolated (machine.toml [workspace] mode); no dependencies are seeded"
        );

        let bad = WorkspaceFacts {
            env_workspace: Some("everywhere".into()),
            ..workspace_facts()
        };
        let finding = workspace_finding(&bad, &CowProbe::Ok, &LeftoverScan::default());
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("RELAIS_WORKSPACE=everywhere"),
            "{}",
            finding.detail
        );
    }

    /// A seed that cannot clone is a warning that names its fix; one not
    /// probed is information, not a warning; an isolated run never needs it.
    #[test]
    fn a_workspace_that_cannot_clone_warns_and_names_the_fix() {
        let finding = workspace_finding(
            &workspace_facts(),
            &CowProbe::Unavailable("another volume".into()),
            &LeftoverScan::default(),
        );
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("another volume"),
            "{}",
            finding.detail
        );
        assert!(
            finding
                .detail
                .contains("RELAIS_STATE_DIR on the repository's volume"),
            "{}",
            finding.detail
        );
        let unprobed = workspace_finding(
            &workspace_facts(),
            &CowProbe::NotProbed("the state directory does not exist yet".into()),
            &LeftoverScan::default(),
        );
        assert_eq!(unprobed.level, Level::Ok);

        let isolated = WorkspaceFacts {
            ci: Some("1".into()),
            ..workspace_facts()
        };
        assert_eq!(
            workspace_finding(
                &isolated,
                &CowProbe::Unavailable("x".into()),
                &LeftoverScan::default()
            )
            .level,
            Level::Ok,
            "isolation never clones, so an unavailable clone costs nothing"
        );
    }

    /// An interrupted in-place run is a warning that names the exact command,
    /// in the text report and in `--json`.
    #[test]
    fn an_interrupted_in_place_run_is_a_warning_with_the_retire_command() {
        let leftovers = LeftoverScan {
            runs: vec![("run-65dc-1".to_string(), PathBuf::from("/work/wt-a"))],
            unreadable: Vec::new(),
        };
        let finding = workspace_finding(&workspace_facts(), &CowProbe::Ok, &leftovers);
        assert_eq!(finding.level, Level::Warn);
        let sentence =
            "run run-65dc-1 was interrupted in /work/wt-a: relais resume --retire run-65dc-1";
        assert!(finding.detail.contains(sentence), "{}", finding.detail);
        let report = DoctorReport {
            findings: vec![finding],
        };
        assert!(report.render().contains(sentence), "{}", report.render());
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["findings"][0]["component"], "workspace");
        assert_eq!(json["findings"][0]["level"], "warn");
    }

    /// A worktree whose git directory cannot be read is a warning, not a
    /// clean bill: the scan did not see it.
    #[test]
    fn an_unreadable_worktree_is_a_warning_not_a_clean_scan() {
        let scan = LeftoverScan {
            runs: Vec::new(),
            unreadable: vec!["/work/wt-b: not a git repository".to_string()],
        };
        let finding = workspace_finding(&workspace_facts(), &CowProbe::Ok, &scan);
        assert_eq!(finding.level, Level::Warn);
        assert!(
            finding.detail.contains("/work/wt-b: not a git repository"),
            "{}",
            finding.detail
        );
    }

    #[test]
    fn an_allowed_tools_key_is_reported_as_no_longer_read() {
        assert!(permissions_finding(&machine_with("")).is_none());
        let machine = machine_with("[permissions]\nallowed_tools = [\"Edit\"]\n");
        let finding = permissions_finding(&machine).expect("a finding");
        let sentence = "[permissions] allowed_tools in machine.toml is no longer read: native \
                        agents use the tools their agent definition names and the session's \
                        permissions";
        assert_eq!(finding.level, Level::Warn);
        assert_eq!(finding.detail, sentence);
        let report = DoctorReport {
            findings: vec![finding],
        };
        assert!(report.render().contains(sentence), "{}", report.render());
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["findings"][0]["component"], "permissions");
        assert_eq!(json["findings"][0]["detail"], sentence);
    }

    fn plugin_listed(version: &str, enabled: bool) -> crate::install::plugin::Installed {
        crate::install::plugin::Installed::Yes {
            version: version.to_string(),
            enabled,
        }
    }

    #[test]
    fn the_plugin_is_ok_when_enabled_at_this_relais_version() {
        let finding = plugin_finding(Ok(plugin_listed(crate::install::plugin::version(), true)));
        assert_eq!(finding.component, "plugin");
        assert_eq!(finding.level, Level::Ok);
        assert!(
            finding.detail.contains("relais@relais-local"),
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
                finding.detail.contains("relais install --claude") || says == "cannot tell whether",
                "{says}: {finding:?}"
            );
        }
    }
}
