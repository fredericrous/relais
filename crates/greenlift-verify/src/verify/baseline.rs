//! The toolchain a check runs under, and the baseline cache keyed by it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use greenlift_core::ids::sha256_hex;
use greenlift_policy::policy::VerificationProfile;
use greenlift_policy::tooling::{ProgramVersion, VersionUnknown};

use super::{CheckOutcome, JunitReport};

/// The toolchain a profile's commands actually run on: for every program
/// the argv names, where it resolved and what version it reports, plus
/// the machine's declared identity.
///
/// `ToolVersions` names greenlift, greentopo, amont and Claude Code — none of
/// which decides whether `cargo test` passes. After a `rustup update` or
/// a new `make`, the old key still matched and a real regression came
/// back as "failed at the base too" (audit V2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toolchain {
    pub programs: Vec<ProgramVersion>,
    pub os: String,
    pub arch: String,
}

/// Why a baseline verdict may not be cached for this profile. Recorded
/// in the receipt: a run that could not cache says why, rather than
/// quietly re-running (or quietly reusing) the baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheRefused {
    pub reason: String,
}

impl std::fmt::Display for CacheRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// Resolve every program the profile's setup and commands run. The probe
/// is a parameter, so this stays a pure function over what the machine
/// answered. A program that cannot be versioned refuses the cache for
/// the whole profile: a key that cannot name the toolchain cannot say
/// two runs shared one. The setup's programs count as much as the
/// commands': hashing the profile captures `["uv", "sync"]`, not which
/// uv installed the tree the checks then ran against.
pub fn resolve_toolchain(
    profile: &VerificationProfile,
    probe: &dyn Fn(&str) -> Result<ProgramVersion, VersionUnknown>,
) -> Result<Toolchain, CacheRefused> {
    let mut programs: Vec<ProgramVersion> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for command in profile.setup.iter().chain(&profile.commands) {
        let Some(program) = command.argv.first() else {
            continue;
        };
        if seen.contains(program) {
            continue;
        }
        seen.push(program.clone());
        match probe(program) {
            Ok(resolved) => programs.push(resolved),
            Err(unknown) => {
                return Err(CacheRefused {
                    reason: format!(
                        "the baseline cannot be cached: {unknown}, so the key cannot say which \
                         toolchain produced the verdict"
                    ),
                })
            }
        }
    }
    programs.sort_by(|a, b| a.program.cmp(&b.program));
    Ok(Toolchain {
        programs,
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    })
}

/// The baseline cache key: everything the base verdict is a function of
/// that greenlift can observe (SPEC §18: "candidate content, dependency
/// lockfiles, toolchain, command, configuration"). Lockfiles are part of
/// the base tree; the toolchain is the resolved programs the commands
/// run, on the machine identity they run on.
///
/// `base_tree` is the base's TREE object, not its commit: the verdict is a
/// function of content, so a synthetic start commit of an in-place run and
/// a real commit holding the same files share one entry (ADR-0008).
pub fn baseline_key(
    base_tree: &str,
    profile: &VerificationProfile,
    tools: &impl serde::Serialize,
    toolchain: &Toolchain,
) -> String {
    sha256_hex(
        serde_json::json!({
            // What a cached entry MEANS, not just what it was computed
            // from. Before this version a base check killed by the wall
            // clock was cached as an ordinary failure label, so an
            // opted-in repo would keep reading that entry and keep
            // ending `baseline_failure_not_waived` however many times
            // the base was fixed — the stored answer outliving the
            // judgement that produced it. Bumping this retires every
            // entry written under the old meaning, at the cost of one
            // baseline run each.
            "meaning": BASELINE_MEANING_VERSION,
            "tree": base_tree,
            "profile": profile,
            "tools": tools,
            "toolchain": toolchain,
        })
        .to_string()
        .as_bytes(),
    )
}

/// Bumped when what a cached baseline entry means changes, rather than
/// what it was computed from. v2: a check that did not run to a verdict
/// is `BaselineUnrunnable` and is never cached as a failure. v3: the key
/// names the base's tree object instead of its commit (ADR-0008). v4: an
/// entry keeps the base's check outcomes and logs, not only its failed
/// labels (ADR-0009). v5: only a base whose every check passed is cached,
/// so a v4 entry, which may hold failures, is never read.
const BASELINE_MEANING_VERSION: u32 = 5;

/// A cached base verdict: which checks failed at the base and, when the
/// logs were small enough to keep, the base's check outcomes with their
/// logs re-materialized for the run that read them.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedBaseline {
    pub failures: Vec<String>,
    pub checks: Option<Vec<CheckOutcome>>,
}

/// What `put` kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// Nothing: a base with a failed check is not cached, so the next run
    /// of it runs its checks again.
    NotCached,
    /// The failures and the outcomes with their logs.
    WithOutcomes,
    /// The green verdict without its logs: they came to `bytes`, over the
    /// limit.
    OverLimit { bytes: u64 },
    /// The green verdict without its logs: one could not be read back, or
    /// no longer matches the hash recorded for it.
    LogsUnreadable,
    /// The cache could not be written: the next run of this base runs its
    /// checks again.
    NotWritten,
}

/// Why `collect` kept no outcomes.
enum Skipped {
    OverLimit(u64),
    Unreadable,
}

/// The most log bytes an entry keeps outcomes for. The largest base-check log
/// seen in 421 runs was 0.2 MiB (ADR-0009); above this an entry keeps its
/// failures alone, which is how every entry behaved before.
const OUTCOME_LOG_LIMIT: u64 = 16 * 1024 * 1024;

/// The cache directory is pruned, oldest file first, once it holds more than
/// this: with logs in it the cache is no longer a few bytes per base tree.
const CACHE_BUDGET: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Entry {
    failures: Vec<String>,
    outcomes: Option<Vec<StoredOutcome>>,
}

/// One check as stored: the outcome with its paths reduced to file names, and
/// the hashes of the blobs holding its log and its JUnit copy.
#[derive(Serialize, Deserialize)]
struct StoredOutcome {
    outcome: CheckOutcome,
    log: String,
    junit: Option<String>,
}

/// Cached baseline verdicts, one JSON file per key plus `<sha256>.blob`
/// files for the logs they refer to, opt-in per profile (SPEC §18: not
/// cacheable by default). A miss reruns the checks; a corrupt, truncated or
/// tampered entry is a miss.
pub struct BaselineCache {
    dir: PathBuf,
}

impl BaselineCache {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn blob(&self, sha: &str) -> PathBuf {
        self.dir.join(format!("{sha}.blob"))
    }

    /// A cached baseline, or `None`. This is a cache: a miss and an
    /// unreadable entry have the same consequence — the baseline is
    /// re-run — so neither is an error to report. A hit with outcomes
    /// writes each log (and JUnit copy) into `logs_dir` and names that copy
    /// in the outcome; every piece must match the hash it was stored under,
    /// or the whole entry is a miss.
    pub fn get(&self, key: &str, logs_dir: &Path) -> Option<CachedBaseline> {
        let entry_path = self.dir.join(format!("{key}.json"));
        let entry: Entry =
            serde_json::from_str(&std::fs::read_to_string(&entry_path).ok()?).ok()?;
        let Some(stored) = entry.outcomes else {
            return Some(CachedBaseline {
                failures: entry.failures,
                checks: None,
            });
        };
        std::fs::create_dir_all(logs_dir).ok()?;
        let mut checks = Vec::with_capacity(stored.len());
        for piece in stored {
            let mut outcome = piece.outcome;
            // The hash the receipt will carry must be the hash of the bytes
            // written: an entry edited by hand so that they differ is a miss.
            if piece.log != outcome.log_sha256 {
                return None;
            }
            outcome.log_path = self.restore(&piece.log, &outcome.log_path, logs_dir)?;
            if let (
                Some(sha),
                Some(JunitReport::Reported {
                    artifact: Some(artifact),
                    ..
                }),
            ) = (&piece.junit, &mut outcome.junit)
            {
                if *sha != artifact.sha256 {
                    return None;
                }
                artifact.path = self.restore(sha, &artifact.path, logs_dir)?;
            }
            checks.push(outcome);
        }
        // Reading an entry keeps it: the oldest are pruned first.
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&entry_path) {
            // Best effort: an entry whose age is not refreshed is pruned a
            // little sooner, which costs one baseline run and nothing else.
            let _ = file.set_modified(std::time::SystemTime::now());
        }
        Some(CachedBaseline {
            failures: entry.failures,
            checks: Some(checks),
        })
    }

    /// Write blob `sha` into `logs_dir` under the file name of `stored_name`,
    /// requiring its bytes to hash to `sha`; the new path, or `None`.
    fn restore(&self, sha: &str, stored_name: &str, logs_dir: &Path) -> Option<String> {
        let bytes = std::fs::read(self.blob(sha)).ok()?;
        if sha256_hex(&bytes) != sha {
            return None;
        }
        let dest = logs_dir.join(Path::new(stored_name).file_name()?);
        std::fs::write(&dest, bytes).ok()?;
        Some(dest.to_string_lossy().into_owned())
    }

    /// Keep the base verdict, but only an all-green one: a base with any
    /// failed check is never stored. With `checks`, the outcomes and their
    /// logs are kept too, unless the logs are over [`OUTCOME_LOG_LIMIT`] or
    /// one no longer matches its recorded hash.
    pub fn put(&self, key: &str, failures: &[String], checks: &[CheckOutcome]) -> Stored {
        if !failures.is_empty() || checks.iter().any(CheckOutcome::failed) {
            return Stored::NotCached;
        }
        if std::fs::create_dir_all(&self.dir).is_err() {
            return Stored::NotWritten;
        }
        let kept = self.collect(checks);
        let (outcomes, stored) = match kept {
            Ok((outcomes, blobs)) => match blobs
                .iter()
                .try_for_each(|(sha, bytes)| self.write_blob(sha, bytes))
            {
                Ok(()) => (Some(outcomes), Stored::WithOutcomes),
                Err(_) => (None, Stored::NotWritten),
            },
            Err(Skipped::OverLimit(bytes)) => (None, Stored::OverLimit { bytes }),
            Err(Skipped::Unreadable) => (None, Stored::LogsUnreadable),
        };
        let entry = Entry {
            failures: failures.to_vec(),
            outcomes,
        };
        let text = serde_json::to_string(&entry).expect("an entry of owned values serializes");
        // Best effort, as before: an entry that cannot be written is a cache
        // miss next time, which costs one baseline run and nothing else.
        if greenlift_core::fsutil::write_atomic(&self.dir.join(format!("{key}.json")), &text)
            .is_err()
        {
            return Stored::NotWritten;
        }
        self.prune();
        stored
    }

    /// The outcomes with their paths reduced to file names, and the blobs
    /// (hash, bytes) they refer to; or `Err(total bytes)` when they cannot
    /// all be kept.
    fn collect(&self, checks: &[CheckOutcome]) -> Result<Kept, Skipped> {
        let mut total = 0u64;
        let mut blobs = Vec::new();
        let mut outcomes = Vec::with_capacity(checks.len());
        for check in checks {
            let mut outcome = check.clone();
            let log = std::fs::read(&check.log_path).map_err(|_| Skipped::Unreadable)?;
            if sha256_hex(&log) != check.log_sha256 {
                return Err(Skipped::Unreadable);
            }
            total += log.len() as u64;
            let mut junit = None;
            if let Some(JunitReport::Reported {
                artifact: Some(artifact),
                ..
            }) = &mut outcome.junit
            {
                let bytes = std::fs::read(&artifact.path).map_err(|_| Skipped::Unreadable)?;
                if sha256_hex(&bytes) != artifact.sha256 {
                    return Err(Skipped::Unreadable);
                }
                total += bytes.len() as u64;
                junit = Some(artifact.sha256.clone());
                artifact.path = file_name_of(&artifact.path);
                blobs.push((artifact.sha256.clone(), bytes));
            }
            outcome.log_path = file_name_of(&check.log_path);
            blobs.push((check.log_sha256.clone(), log));
            outcomes.push(StoredOutcome {
                outcome,
                log: check.log_sha256.clone(),
                junit,
            });
            if total > OUTCOME_LOG_LIMIT {
                return Err(Skipped::OverLimit(total));
            }
        }
        Ok((outcomes, blobs))
    }

    fn write_blob(&self, sha: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.blob(sha);
        if path.exists() {
            return Ok(());
        }
        let staging = self.dir.join(format!(".{sha}.blob.{}", std::process::id()));
        std::fs::write(&staging, bytes)?;
        std::fs::rename(&staging, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&staging);
        })
    }

    /// Remove the oldest files once the directory is over [`CACHE_BUDGET`].
    /// A blob an entry still needs may go; that entry is then a miss, never
    /// a wrong answer.
    fn prune(&self) {
        self.prune_to(CACHE_BUDGET);
    }

    fn prune_to(&self, budget: u64) {
        let Ok(listing) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = listing
            .flatten()
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                if !meta.is_file() {
                    return None;
                }
                Some((meta.modified().ok()?, meta.len(), entry.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
        files.sort();
        for (_, len, path) in files {
            if total <= budget {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= len;
            }
        }
    }
}

/// The stored outcomes and the blobs (hash, bytes) they refer to.
type Kept = (Vec<StoredOutcome>, Vec<(String, Vec<u8>)>);

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::tests::*;
    use crate::verify::CheckEnd;
    use greenlift_core::procs::Ended;

    /// A base-check outcome whose log is a real file with its real hash.
    fn outcome_with_log(dir: &Path, name: &str, bytes: &[u8]) -> CheckOutcome {
        let path = dir.join(name);
        std::fs::create_dir_all(dir).expect("mkdir");
        std::fs::write(&path, bytes).expect("log");
        CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: format!("check@{name}"),
            argv: vec!["true".into()],
            ended: CheckEnd::new(Ended::Exited(0)),
            log_path: path.to_string_lossy().into_owned(),
            log_sha256: sha256_hex(bytes),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }
    }

    /// A hit hands back the outcomes with their logs re-materialized as the
    /// reader's own files, including a log that is not UTF-8.
    #[test]
    fn a_cached_baseline_returns_its_outcomes_and_writes_their_logs_for_the_reader() {
        let dir = temp_dir("bcache-outcomes");
        let cache = BaselineCache::new(&dir.join("cache"));
        let log = [0u8, 159, 146, 150, b'\n'];
        let checks = vec![outcome_with_log(
            &dir.join("run-1/logs"),
            "base-cmd0.log",
            &log,
        )];
        assert_eq!(cache.put("k", &[], &checks), Stored::WithOutcomes);
        let reader_logs = dir.join("run-2/logs");
        let hit = cache.get("k", &reader_logs).expect("a hit");
        assert!(hit.failures.is_empty());
        let got = hit.checks.expect("outcomes");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].label, checks[0].label);
        assert_eq!(got[0].log_sha256, checks[0].log_sha256);
        assert!(Path::new(&got[0].log_path).starts_with(&reader_logs));
        assert_eq!(std::fs::read(&got[0].log_path).expect("copy"), log);
    }

    /// Any piece that is missing or no longer hashes to what was stored makes
    /// the whole entry a miss; a truncated entry file is a miss too.
    #[test]
    fn a_tampered_or_incomplete_cache_entry_is_a_miss() {
        let dir = temp_dir("bcache-tamper");
        let cache = BaselineCache::new(&dir.join("cache"));
        let checks = vec![outcome_with_log(
            &dir.join("run-1/logs"),
            "base-cmd0.log",
            b"fine\n",
        )];
        cache.put("k", &[], &checks);
        let blob = dir
            .join("cache")
            .join(format!("{}.blob", checks[0].log_sha256));
        assert!(cache.get("k", &dir.join("a")).is_some());

        std::fs::write(&blob, "tampered\n").expect("tamper");
        assert_eq!(cache.get("k", &dir.join("b")), None, "a changed blob");
        std::fs::remove_file(&blob).expect("remove");
        assert_eq!(cache.get("k", &dir.join("c")), None, "a missing blob");

        cache.put("k", &[], &checks);
        let entry = dir.join("cache/k.json");
        let text = std::fs::read_to_string(&entry).expect("entry");
        std::fs::write(&entry, &text[..text.len() / 2]).expect("truncate");
        assert_eq!(cache.get("k", &dir.join("d")), None, "a truncated entry");
    }

    /// Over the limit an entry keeps its failures alone, as every entry did
    /// before, and says how much the logs came to.
    #[test]
    fn logs_over_the_limit_leave_a_verdict_only_entry() {
        let dir = temp_dir("bcache-big");
        let cache = BaselineCache::new(&dir.join("cache"));
        let big = vec![b'x'; (OUTCOME_LOG_LIMIT + 1) as usize];
        let checks = vec![outcome_with_log(
            &dir.join("run-1/logs"),
            "base-cmd0.log",
            &big,
        )];
        let stored = cache.put("k", &[], &checks);
        assert_eq!(
            stored,
            Stored::OverLimit {
                bytes: OUTCOME_LOG_LIMIT + 1
            }
        );
        let hit = cache
            .get("k", &dir.join("reader"))
            .expect("the green verdict is kept");
        assert!(hit.failures.is_empty());
        assert_eq!(hit.checks, None);
    }

    /// A base with one failing check is not stored: the same key misses, so
    /// the checks run again.
    #[test]
    fn a_base_with_a_failed_check_is_not_cached() {
        let dir = temp_dir("bcache-red");
        let cache = BaselineCache::new(&dir.join("cache"));
        let mut red = outcome_with_log(&dir.join("run-1/logs"), "base-cmd1.log", b"boom\n");
        red.ended = CheckEnd::new(Ended::Exited(1));
        let green = outcome_with_log(&dir.join("run-1/logs"), "base-cmd0.log", b"ok\n");
        let checks = vec![green, red.clone()];
        assert_eq!(
            cache.put("k", &[red.label.clone()], &checks),
            Stored::NotCached
        );
        assert_eq!(cache.put("k", &[], &checks), Stored::NotCached);
        assert_eq!(cache.get("k", &dir.join("reader")), None);
    }

    /// An entry written under meaning version 4 is not read: the version is
    /// part of the key.
    #[test]
    fn an_entry_written_under_meaning_version_four_is_not_read() {
        assert_eq!(BASELINE_MEANING_VERSION, 5);
        let profile = VerificationProfile::default();
        let tools = serde_json::json!({
            "greenlift": "0.1.0",
            "greentopo": null,
            "amont": null,
            "claude_code": null,
        });
        let toolchain = Toolchain {
            programs: Vec::new(),
            os: "linux".into(),
            arch: "x86_64".into(),
        };
        let current = baseline_key("t", &profile, &tools, &toolchain);
        let v4 = sha256_hex(
            serde_json::json!({
                "meaning": 4,
                "tree": "t",
                "profile": &profile,
                "tools": &tools,
                "toolchain": &toolchain,
            })
            .to_string()
            .as_bytes(),
        );
        assert_ne!(current, v4);
        let dir = temp_dir("bcache-v4");
        let cache = BaselineCache::new(&dir.join("cache"));
        std::fs::create_dir_all(dir.join("cache")).expect("mkdir");
        std::fs::write(
            dir.join("cache").join(format!("{v4}.json")),
            r#"{"failures":["x@1"],"outcomes":null}"#,
        )
        .expect("v4 entry");
        assert_eq!(cache.get(&current, &dir.join("reader")), None);
    }

    /// The directory stays inside its budget by dropping the oldest files.
    #[test]
    fn the_cache_directory_is_pruned_oldest_first() {
        let dir = temp_dir("bcache-prune");
        let cache = BaselineCache::new(&dir);
        let old = dir.join("old.blob");
        let new = dir.join("new.blob");
        std::fs::write(&old, vec![0u8; 100]).expect("old");
        std::fs::File::options()
            .write(true)
            .open(&old)
            .expect("open")
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
            .expect("age it");
        std::fs::write(&new, vec![0u8; 100]).expect("new");
        cache.prune_to(150);
        assert!(!old.exists(), "the oldest goes first");
        assert!(new.exists());
    }

    /// V2: the key must move when the TOOLCHAIN moves. `ToolVersions`
    /// names greenlift, greentopo, amont and Claude Code, none of which decides
    /// whether `cargo test` passes: after a `rustup update` the old key
    /// still matched and a genuine regression came back as
    /// "failed at the base too".
    #[test]
    fn the_baseline_key_moves_with_the_compiler_that_runs_the_checks() {
        let dir = temp_dir("bcache");
        let cache = BaselineCache::new(&dir);
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![command(&["cargo", "test"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let tools = serde_json::json!({
            "greenlift": "0.1.0",
            "greentopo": null,
            "amont": "amont 1.36.1",
            "claude_code": null,
        });
        let toolchain = Toolchain {
            programs: vec![ProgramVersion {
                program: "cargo".into(),
                path: "/usr/local/bin/cargo".into(),
                version: "cargo 1.88.0".into(),
            }],
            os: "linux".into(),
            arch: "x86_64".into(),
        };
        let key = baseline_key("abc", &profile, &tools, &toolchain);
        let logs = dir.join("logs");
        assert_eq!(cache.get(&key, &logs), None, "a miss reruns the checks");
        cache.put(&key, &[], &[]);
        assert_eq!(
            cache.get(&key, &logs).map(|hit| hit.failures),
            Some(Vec::new())
        );

        let updated = Toolchain {
            programs: vec![ProgramVersion {
                version: "cargo 1.90.0".into(),
                ..toolchain.programs[0].clone()
            }],
            ..toolchain.clone()
        };
        assert_ne!(
            key,
            baseline_key("abc", &profile, &tools, &updated),
            "a compiler update is a different baseline"
        );
        let elsewhere = Toolchain {
            programs: vec![ProgramVersion {
                path: "/home/dev/.cargo/bin/cargo".into(),
                ..toolchain.programs[0].clone()
            }],
            ..toolchain.clone()
        };
        assert_ne!(
            key,
            baseline_key("abc", &profile, &tools, &elsewhere),
            "the same version from another path is another toolchain"
        );
        let other_machine = Toolchain {
            arch: "aarch64".into(),
            ..toolchain.clone()
        };
        assert_ne!(
            key,
            baseline_key("abc", &profile, &tools, &other_machine),
            "os and arch are part of the environment identity"
        );
        assert_ne!(
            key,
            baseline_key("abd", &profile, &tools, &toolchain),
            "base is in the key"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A program the machine cannot version refuses the cache, with the
    /// reason the receipt records — rather than a key that quietly says
    /// nothing about what ran.
    #[test]
    fn a_profile_whose_programs_cannot_be_versioned_refuses_the_cache() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![
                command(&["make", "check"], 10),
                command(&["make", "lint"], 10),
            ],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let resolved = resolve_toolchain(&profile, &|program| {
            Ok(ProgramVersion {
                program: program.to_string(),
                path: format!("/usr/bin/{program}"),
                version: format!("{program} 4.4"),
            })
        })
        .expect("every program answered");
        assert_eq!(
            resolved.programs.len(),
            1,
            "one entry per distinct program, not per command"
        );
        assert_eq!(resolved.os, std::env::consts::OS);

        let refused = resolve_toolchain(&profile, &|program| {
            Err(VersionUnknown::NoAnswer {
                program: program.to_string(),
                detail: "it printed nothing".into(),
            })
        })
        .expect_err("a program that will not say its version refuses the cache");
        assert!(refused.reason.contains("make"), "{refused}");
        assert!(refused.reason.contains("cannot be cached"), "{refused}");
    }

    /// The setup's programs are part of the toolchain: a new `uv` may
    /// install a different tree for the same lockfile, and the baseline
    /// verdict that ran against the old one must not be reused. Hashing
    /// the profile sees `["uv", "sync"]`, not which uv.
    #[test]
    fn a_setup_program_version_change_rekeys_the_baseline() {
        let profile = VerificationProfile {
            setup: vec![command(&["uv", "sync", "--frozen"], 10)],
            commands: vec![command(&["uv", "run", "pytest"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let tools = serde_json::json!({
            "greenlift": "0.2.0",
            "greentopo": null,
            "amont": null,
            "claude_code": null,
        });
        let probe_with = |version: &'static str| {
            move |program: &str| {
                Ok(ProgramVersion {
                    program: program.to_string(),
                    path: format!("/usr/bin/{program}"),
                    version: format!("{program} {version}"),
                })
            }
        };
        let old = resolve_toolchain(&profile, &probe_with("0.4.0")).expect("resolved");
        let new = resolve_toolchain(&profile, &probe_with("0.5.0")).expect("resolved");
        assert_eq!(
            old.programs.len(),
            1,
            "uv is one program, named by setup and command"
        );
        assert_ne!(
            baseline_key("base", &profile, &tools, &old),
            baseline_key("base", &profile, &tools, &new),
            "the same profile on a new setup program is a different key"
        );

        // A profile whose ONLY use of the program is in the setup is
        // fingerprinted by it just the same.
        let setup_only = VerificationProfile {
            setup: vec![command(&["npm", "ci"], 10)],
            commands: vec![command(&["make", "check"], 10)],
            ..profile.clone()
        };
        let resolved = resolve_toolchain(&setup_only, &probe_with("10.0.0")).expect("resolved");
        let names: Vec<&str> = resolved
            .programs
            .iter()
            .map(|p| p.program.as_str())
            .collect();
        assert_eq!(names, vec!["make", "npm"]);
    }

    /// A setup program that cannot be versioned refuses the cache for
    /// the profile, exactly as a check program does: the key could not
    /// say which installer produced the tree the verdict is about.
    #[test]
    fn a_setup_program_that_cannot_be_versioned_refuses_the_cache() {
        let profile = VerificationProfile {
            setup: vec![command(&["./scripts/bootstrap.sh"], 10)],
            commands: vec![command(&["make", "check"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let refused = resolve_toolchain(&profile, &|program| {
            if program == "make" {
                Ok(ProgramVersion {
                    program: program.to_string(),
                    path: "/usr/bin/make".into(),
                    version: "make 4.4".into(),
                })
            } else {
                Err(VersionUnknown::NoAnswer {
                    program: program.to_string(),
                    detail: "it printed nothing".into(),
                })
            }
        })
        .expect_err("a setup program with no version refuses the cache");
        assert!(refused.reason.contains("bootstrap.sh"), "{refused}");
    }
}
