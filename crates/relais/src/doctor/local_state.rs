//! What relais keeps on this machine, read back: the ledger and its
//! schema, the models and prices it records, the retained run
//! worktrees, stranded scratch directories, the artifact registry and
//! the coordinator socket.

use std::path::{Path, PathBuf};

use super::{Finding, Level};
use greenlift_core::orchestration::PriceTable;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_routing::learn::drift::{alias_switches, AliasSwitch};

/// The ledger line. A ledger that opens but whose schema version cannot
/// be read is NOT a pass: relais writes every run through this database,
/// and "schema unreadable" means it could not tell whether the file it is
/// about to write is the shape it expects (C4).
pub(super) fn ledger_finding() -> Finding {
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
fn ledger_schema_finding(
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
pub(super) enum PricingConfig {
    /// `machine.toml` is missing or invalid: that is its own finding, and
    /// says nothing about pricing.
    Unread,
    /// What relais prices from: the `[pricing]` block, if any, and the
    /// built-in list for the models it does not name.
    Table(PriceTable),
}

impl PricingConfig {
    /// What a machine.toml that could be read says about `[pricing]`.
    pub(super) fn of(settings: &greenlift_policy::policy::MachineSettings) -> Self {
        let table = settings.pricing.clone().unwrap_or_else(PriceTable::empty);
        Self::Table(table.with_built_in_defaults())
    }
}

/// The `models` and `pricing` lines, from the ledger: alias drift over
/// everything recorded, and effective models in use during the last
/// [`PRICING_WINDOW_DAYS`] that have no price.
pub(super) fn model_findings(pricing: &PricingConfig) -> Vec<Finding> {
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

/// A warning for each model in use that neither `[pricing]` nor the built-in
/// list prices. It never suggests a price: a rate relais does not know is
/// the machine owner's to state (SPEC §11).
fn pricing_findings(models: &[String], pricing: &PricingConfig) -> Vec<Finding> {
    let table = match pricing {
        PricingConfig::Unread => return Vec::new(),
        PricingConfig::Table(table) => table,
    };
    let unpriced: Vec<Finding> = models
        .iter()
        .filter(|model| !table.prices(model))
        .map(|model| Finding {
            component: "pricing",
            level: Level::Warn,
            detail: format!(
                "{model} has no built-in price and no [pricing] entry; usage on it prices as \
                 unknown"
            ),
        })
        .collect();
    if unpriced.is_empty() {
        return vec![Finding {
            component: "pricing",
            level: Level::Ok,
            detail: format!(
                "every model in use in the last {PRICING_WINDOW_DAYS} days has a price"
            ),
        }];
    }
    unpriced
}

/// The retained run worktrees under the state directory, read from disk.
pub(super) fn worktrees_finding_on_disk() -> Finding {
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
fn worktrees_finding(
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
pub(super) fn strays_finding_on_disk() -> Finding {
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
fn strays_finding(strays: std::io::Result<(u64, u64)>) -> Finding {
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

/// The prefix `short_temp_dir` wrote before `SCRATCH_PREFIX` unified it
/// with the integration suites'. Counted alongside the current one so a
/// machine that ran relais in between is not told it is clean.
const LEGACY_SCRATCH_PREFIX: &str = "relais-";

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
pub(super) fn registry_finding() -> Finding {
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
pub(super) fn coordinator_finding() -> Finding {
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
    use super::super::DoctorReport;
    use super::*;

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
            "claude-sonnet-5-5 has no built-in price and no [pricing] entry; usage on it prices \
             as unknown"
        );
    }

    #[test]
    fn a_machine_without_a_pricing_table_is_warned_only_for_a_model_no_list_prices() {
        let settings =
            greenlift_policy::policy::MachineSettings::from_toml_str("schema_version = 1\n")
                .expect("settings");
        assert!(settings.pricing.is_none());
        let pricing = PricingConfig::of(&settings);
        let mut models = vec!["claude-sonnet-5-6".to_string()];
        let findings = pricing_findings(&models, &pricing);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].level, Level::Ok, "{findings:?}");
        models.push("claude-mystery-9".into());
        let findings = pricing_findings(&models, &pricing);
        assert_eq!(findings.len(), 1);
        assert!(
            findings[0].detail.starts_with("claude-mystery-9 "),
            "{findings:?}"
        );
        assert!(pricing_findings(&models, &PricingConfig::Unread).is_empty());
    }

    #[test]
    fn every_model_priced_is_an_ok_line() {
        let models = vec!["claude-sonnet-5".to_string()];
        let findings = pricing_findings(&models, &priced(&["claude-sonnet-5"]));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].level, Level::Ok);
    }
}
