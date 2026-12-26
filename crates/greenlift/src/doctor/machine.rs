//! The machine.toml settings that shape a run on this host: keys no
//! longer read, the heavy-command tokens and host slots, old
//! `amont.host*` git config keys, and free disk space.

use std::path::{Path, PathBuf};

use super::{Finding, Level};
use greenlift_core::paths;
use greenlift_policy::policy::MachineSettings;

/// What the `sandbox` finding says when machine.toml still has a
/// `[sandbox]` section: greenlift keeps no OS sandbox of its own, so the
/// section is parsed and ignored. One line, so the sentence reads whole.
const SANDBOX_NOT_READ: &str = "[sandbox] in machine.toml is no longer read: greenlift dispatches \
     run as native agents under Claude Code's own sandbox";

/// The `sandbox` finding for a machine.toml that has `[sandbox]`, and none
/// for one that does not.
pub(super) fn sandbox_finding(settings: &MachineSettings) -> Option<Finding> {
    settings.sandbox.as_ref().map(|_| Finding {
        component: "sandbox",
        level: Level::Warn,
        detail: SANDBOX_NOT_READ.to_string(),
    })
}

/// What the `permissions` finding says when machine.toml still has
/// `[permissions] allowed_tools`: a native agent uses the tools its agent
/// definition names, so the key is parsed and ignored.
const ALLOWED_TOOLS_NOT_READ: &str = "[permissions] allowed_tools in machine.toml is no longer \
     read: native agents use the tools their agent definition names and the session's permissions";

/// The `permissions` finding for a machine.toml that has `allowed_tools`,
/// and none for one that does not.
pub(super) fn permissions_finding(settings: &MachineSettings) -> Option<Finding> {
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

/// The `heavy` findings for this host: the host sizing greengate would
/// resolve, the `--global` git config's old `amont.host*` rows, and
/// whether the host slots that are on can be used.
pub(super) fn host_findings(settings: &MachineSettings) -> Vec<Finding> {
    let host = greenharness_slots::host::from_host(greenharness_slots::detect_cores());
    let mut findings = heavy_findings(
        settings,
        greenlift_verify::verify::logical_cores(),
        &host,
        &legacy_host_rows(),
    );
    findings.extend(slots_unavailable_finding(
        settings,
        &host,
        unusable_slot_dir,
    ));
    findings
}

/// The `disk` findings for the volumes a run from `repo_dir` writes: the
/// repository, the temporary directory and the state directory, as this
/// platform measures them.
pub(super) fn disk_findings_here(settings: &MachineSettings, repo_dir: &Path) -> Vec<Finding> {
    let mut written = vec![repo_dir.to_path_buf(), std::env::temp_dir()];
    written.extend(paths::state_dir().ok());
    disk_findings(
        settings,
        &greenlift_core::disk::StatvfsProbe,
        &written,
        |_| 0,
    )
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
fn slots_unavailable_finding(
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
fn heavy_findings(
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
        let (greenlift_uses, note) = if host.slots.source == Source::Env {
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
                "[resources] host_slots = {n} is deprecated ({note}): greenlift uses {greenlift_uses}, \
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
/// 4.0 reads only the `greengate.*` names, and greenlift reads them through the
/// same crate, so the old rows are ignored until `greengate migrate
/// --global` moves them. The key is shown as a person spells it.
fn legacy_host_key_findings(rows: &[(String, String)]) -> Vec<Finding> {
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
                    "{old} = {value} in git config --global is ignored: greengate 4.0 and greenlift \
                     read {new}. Fix: greengate migrate --global"
                ),
            })
        })
        .collect()
}

/// git could not answer for the `--global` config: its exit code (`None`
/// on a signal) and what it wrote on stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LegacyReadError {
    code: Option<i32>,
    stderr: String,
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
/// is no rows, not a finding: greenlift runs without one.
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
fn legacy_rows_from(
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
fn disk_findings(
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

#[cfg(test)]
mod tests {
    use super::super::DoctorReport;
    use super::*;
    use std::path::PathBuf;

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
            "[resources] host_slots = 2 is deprecated (it wins): greenlift uses 2, greengate uses \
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
                .contains("(GREENGATE_HOST_SLOTS wins over it): greenlift uses 5"),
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
                .contains("greenlift uses off, greengate uses auto"),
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
            "amont.hostSlots = 3 in git config --global is ignored: greengate 4.0 and greenlift \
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

    /// A `[sandbox]` section, keys and all, is reported as one line saying
    /// it is no longer read: in the text report and in `--json`.
    #[test]
    fn a_sandbox_section_is_reported_as_no_longer_read() {
        let machine = machine_with("[sandbox]\nenabled = true\nwritable = [\"~/scratch\"]\n");
        let finding = sandbox_finding(&machine).expect("a finding");
        let sentence = "[sandbox] in machine.toml is no longer read: greenlift dispatches run as \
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
}
