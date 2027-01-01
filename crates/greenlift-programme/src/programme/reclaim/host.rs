//! The machine a reclaim runs on: what its probes find and its steps do.

use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::disk::{volumes, DiskProbe};

use super::repository::CheckoutSource;
use super::{repository, Action, Entry, Gated, Host, Outcome, Plan, Refusal, Source, Step};
use crate::programme::reap::{self, Out, Runner};
use crate::programme::Effects;

/// A tmp entry smaller than this frees nothing worth a walk and a removal.
pub const TMP_MIN_BYTES: u64 = 64 * 1024 * 1024;
/// A tmp entry younger than this (newest mtime anywhere inside) is kept.
pub const TMP_MIN_AGE_DAYS: u32 = 3;
/// A `target/` with a file modified within this many minutes is kept.
pub const TARGET_IDLE_MINUTES: u32 = 60;

const PROBE_WALL: Duration = Duration::from_secs(30);
/// `greenbelay board` reads every session of a repository: about 30 s on a busy one.
const BOARD_WALL: Duration = Duration::from_secs(120);
/// Tmp entries examined per pass, oldest first.
const TMP_EXAMINED: usize = 60;
pub(super) const DU_WALL: Duration = Duration::from_secs(120);
const CLEANER_WALL: Duration = Duration::from_secs(300);

/// The machine: `lsof`, `find`, `du`, `greenbelay board` and the tools.
pub struct RealHost<'a> {
    pub probe: &'a dyn DiskProbe,
    /// Paths whose volumes are watched.
    pub watched: Vec<PathBuf>,
    /// Repositories whose worktrees are candidates.
    pub repos: Vec<PathBuf>,
    pub tmp_roots: Vec<PathBuf>,
    /// The smallest temp entry worth removing: [`TMP_MIN_BYTES`].
    pub tmp_min_bytes: u64,
    pub home: PathBuf,
    /// Runs the probes.
    pub runner: &'a dyn Runner,
    /// Runs the tools' own cleaners, each to its end.
    pub cleaners: &'a dyn Runner,
    /// Process cwds, from one `lsof` at construction.
    pub cwds: Result<Vec<(u32, PathBuf)>, String>,
    /// The checkouts to free; `None` leaves both of their sources empty.
    pub checkouts: Option<repository::Checkouts<'a>>,
}

impl<'a> RealHost<'a> {
    pub fn new(
        probe: &'a dyn DiskProbe,
        watched: Vec<PathBuf>,
        repos: Vec<PathBuf>,
        home: PathBuf,
        runner: &'a dyn Runner,
    ) -> Self {
        let mut tmp_roots = vec![PathBuf::from("/private/tmp")];
        if let Some(tmpdir) = std::env::var_os("TMPDIR").filter(|v| !v.is_empty()) {
            tmp_roots.push(PathBuf::from(tmpdir));
        }
        let cwds = reap::busy_pids(runner, &home);
        Self {
            probe,
            watched,
            repos,
            tmp_roots,
            tmp_min_bytes: TMP_MIN_BYTES,
            home,
            runner,
            cleaners: runner,
            cwds,
            checkouts: None,
        }
    }

    fn run(&self, program: &str, args: &[&str], wall: Duration) -> Result<Out, String> {
        self.runner.run(program, args, &self.home, wall)
    }

    fn checkout_steps(
        &self,
        source: CheckoutSource,
        stop: &dyn Fn() -> bool,
    ) -> Result<Plan, String> {
        match &self.checkouts {
            Some(checkouts) => checkouts.plan(source, stop),
            None => Ok(Plan::default()),
        }
    }

    /// `du -sk`, in bytes; `None` when it cannot say.
    fn size(&self, path: &Path) -> Option<u64> {
        let text = path.to_string_lossy();
        let out = self.run("du", &["-sk", &text], DU_WALL).ok()?;
        if out.code != 0 {
            return None;
        }
        let kib = out.stdout.split_whitespace().next()?.parse::<u64>().ok()?;
        Some(kib.saturating_mul(1024))
    }

    /// Whether anything under `path` changed within `find_args` (a `-mtime`
    /// or `-mmin` test): `Err` when the walk could not finish.
    fn recent(&self, path: &Path, find_args: &[&str]) -> Result<bool, String> {
        let text = path.to_string_lossy();
        let mut args = vec![&*text];
        args.extend_from_slice(find_args);
        args.extend_from_slice(&["-print", "-quit"]);
        let out = self
            .run("find", &args, PROBE_WALL)
            .map_err(|cause| format!("find: {cause}"))?;
        if out.code != 0 && out.stdout.is_empty() {
            return Err(format!("find exit {}", out.code));
        }
        Ok(!out.stdout.trim().is_empty())
    }

    /// The worktrees `git worktree list` knows in `repo`, main first.
    fn worktrees_of(&self, repo: &Path) -> Result<Vec<reap::Worktree>, String> {
        let out = self
            .runner
            .run(
                "git",
                &["worktree", "list", "--porcelain"],
                repo,
                PROBE_WALL,
            )
            .map_err(|cause| format!("git worktree list: {cause}"))?;
        if out.code != 0 {
            return Err(format!("git worktree list exit {}", out.code));
        }
        Ok(reap::parse_worktrees(&out.stdout))
    }

    fn registered_worktrees(&self) -> Result<Vec<PathBuf>, String> {
        let mut found = Vec::new();
        for repo in &self.repos {
            found.extend(
                self.worktrees_of(repo)?
                    .into_iter()
                    .map(|wt| reap::canonical(&wt.path)),
            );
        }
        Ok(found)
    }

    /// The `target/` of a gone worktree of `repo`, as steps; a candidate a
    /// probe cannot clear goes to `plan.kept`.
    fn targets_of(&self, repo: &Path) -> Result<Plan, String> {
        let mut plan = Plan::default();
        // The board is slow: ask it only for a repository that has a linked
        // worktree holding a build directory.
        let has_build = self
            .worktrees_of(repo)?
            .iter()
            .skip(1)
            .any(|wt| wt.path.join("target").is_dir() && wt.path.join("Cargo.toml").is_file());
        if !has_build {
            return Ok(plan);
        }
        let out = self
            .runner
            .run("greenbelay", &["board", "--json"], repo, BOARD_WALL)
            .map_err(|cause| format!("greenbelay board: {cause}"))?;
        if out.code != 0 {
            return Err(format!("greenbelay board exit {}", out.code));
        }
        for worktree in gone_worktrees(&out.stdout, repo)? {
            let target = worktree.join("target");
            let plain = std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir());
            if !plain || !worktree.join("Cargo.toml").is_file() {
                continue;
            }
            match self.recent(&target, &["-mmin", &format!("-{TARGET_IDLE_MINUTES}")]) {
                Ok(false) => plan.steps.push(Step {
                    source: Source::WorktreeTarget,
                    estimate: self.size(&target).unwrap_or(0),
                    action: Action::Remove(target),
                    guard: Some(worktree),
                }),
                Ok(true) => {}
                Err(why) => plan.unknown(Source::WorktreeTarget, target.display().to_string(), why),
            }
        }
        Ok(plan)
    }

    fn worktree_targets(&self, stop: &dyn Fn() -> bool) -> Plan {
        let mut plan = Plan::default();
        for repo in &self.repos {
            if stop() {
                break;
            }
            // One repository's failure keeps its candidates, not the others'.
            match self.targets_of(repo) {
                Ok(found) => {
                    plan.steps.extend(found.steps);
                    plan.kept.extend(found.kept);
                }
                Err(why) => {
                    plan.unknown(Source::WorktreeTarget, repo.display().to_string(), why);
                }
            }
        }
        plan.steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        plan
    }

    /// Whether `path` holds a `.git` within four levels; `Err` when the
    /// probe could not answer.
    fn holds_git(&self, path: &Path) -> Result<bool, String> {
        let text = path.to_string_lossy();
        let args = [&*text, "-maxdepth", "4", "-name", ".git", "-print", "-quit"];
        let out = self
            .run("find", &args, PROBE_WALL)
            .map_err(|cause| format!("find: {cause}"))?;
        if out.code != 0 {
            return Err(format!("find exit {}", out.code));
        }
        Ok(!out.stdout.trim().is_empty())
    }

    /// The aged candidates of the temp roots that pass the cheap checks,
    /// oldest first.
    fn tmp_candidates(&self, mine: u32, worktrees: &[PathBuf]) -> Vec<PathBuf> {
        let mut seen = std::collections::BTreeSet::new();
        let mut cheap: Vec<(Option<std::time::SystemTime>, PathBuf)> = Vec::new();
        let min_age = Duration::from_secs(u64::from(TMP_MIN_AGE_DAYS) * 86_400);
        for root in &self.tmp_roots {
            let root = reap::canonical(root);
            if !seen.insert(root.clone()) {
                continue;
            }
            let Ok(read) = std::fs::read_dir(&root) else {
                continue;
            };
            for entry in read.flatten() {
                let path = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                let aged = meta
                    .modified()
                    .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > min_age));
                let overlaps_worktree = worktrees
                    .iter()
                    .any(|wt| wt.starts_with(&path) || path.starts_with(wt));
                if tmp_name_ok(&entry.file_name().to_string_lossy())
                    && (meta.is_dir() || meta.is_file())
                    && file_owner(&meta) == Some(mine)
                    && aged
                    && !overlaps_worktree
                {
                    cheap.push((meta.modified().ok(), path));
                }
            }
        }
        // Oldest first, a bounded number: each needs a walk.
        cheap.sort();
        cheap
            .into_iter()
            .take(TMP_EXAMINED)
            .map(|(_, path)| path)
            .collect()
    }

    fn tmp_entries(&self, stop: &dyn Fn() -> bool) -> Result<Plan, String> {
        let home = std::fs::metadata(&self.home)
            .map_err(|cause| format!("{}: {cause}", self.home.display()))?;
        // Without a file owner (off unix) nothing in the temp roots is provably
        // the person's own, so nothing is reclaimed from them.
        let Some(mine) = file_owner(&home) else {
            return Ok(Plan::default());
        };
        let worktrees = self.registered_worktrees()?;
        let mut plan = Plan::default();
        for path in self.tmp_candidates(mine, &worktrees) {
            if stop() {
                break;
            }
            let label = path.display().to_string();
            match self.holds_git(&path) {
                Ok(false) => {}
                Ok(true) => continue,
                Err(why) => {
                    plan.unknown(Source::Tmp, label, why);
                    continue;
                }
            }
            match self.recent(&path, &["-mtime", &format!("-{TMP_MIN_AGE_DAYS}")]) {
                Ok(false) => {}
                Ok(true) => continue,
                Err(why) => {
                    plan.unknown(Source::Tmp, label, why);
                    continue;
                }
            }
            match self.size(&path) {
                Some(estimate) if estimate >= self.tmp_min_bytes => plan.steps.push(Step {
                    source: Source::Tmp,
                    estimate,
                    guard: Some(path.clone()),
                    action: Action::Remove(path),
                }),
                Some(_) => {}
                None => plan.unknown(Source::Tmp, label, "du could not size it".into()),
            }
        }
        plan.steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        Ok(plan)
    }

    /// Whether a process named `tool` runs: a cleaner never meets its own
    /// tool mid-run. `None` when `pgrep` could not answer.
    fn tool_running(&self, tool: &str) -> Option<bool> {
        let out = self.run("pgrep", &["-x", tool], PROBE_WALL).ok()?;
        match out.code {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }

    fn tool_caches(&self) -> Plan {
        let in_home = |rel: &str| self.home.join(rel);
        // No `pnpm store prune`: it deletes the store files that have one hard
        // link, esbuild's `bin/esbuild` after its postinstall among them, and
        // offline installs then fail.
        let tools: [(&str, &[&str], PathBuf); 5] = [
            (
                "cargo-cache",
                &["cargo", "cache", "--autoclean"],
                in_home(".cargo/registry"),
            ),
            (
                "npm",
                &["npm", "cache", "clean", "--force"],
                in_home(".npm"),
            ),
            (
                "go",
                &["go", "clean", "-cache"],
                in_home("Library/Caches/go-build"),
            ),
            ("uv", &["uv", "cache", "prune"], in_home(".cache/uv")),
            (
                "brew",
                &["brew", "cleanup", "-s"],
                in_home("Library/Caches/Homebrew"),
            ),
        ];
        let mut plan = Plan::default();
        for (binary, argv, dir) in tools {
            if !on_path(binary) {
                continue;
            }
            let tool = argv[0];
            let action = Action::Command(argv.iter().map(ToString::to_string).collect());
            match self.tool_running(tool) {
                Some(false) => plan.steps.push(Step {
                    source: Source::ToolCache,
                    estimate: self.size(&dir).unwrap_or(0),
                    action,
                    guard: None,
                }),
                Some(true) => plan.kept.push(Entry {
                    source: Source::ToolCache,
                    label: action.label(),
                    estimate: 0,
                    outcome: Outcome::Unknown(format!("{tool} is running")),
                }),
                None => plan.unknown(Source::ToolCache, action.label(), "pgrep failed".into()),
            }
        }
        plan.steps.sort_by(|a, b| b.estimate.cmp(&a.estimate));
        plan
    }
}

impl Host for RealHost<'_> {
    fn free(&self) -> Option<u64> {
        volumes(self.probe, &self.watched)
            .into_iter()
            .map(|volume| volume.available)
            .min()
    }

    fn plan(&self, source: Source, stop: &dyn Fn() -> bool) -> Result<Plan, String> {
        match source {
            Source::WorktreeTarget => Ok(self.worktree_targets(stop)),
            Source::Tmp => self.tmp_entries(stop),
            Source::ToolCache => Ok(self.tool_caches()),
            Source::RepoOutput => self.checkout_steps(CheckoutSource::Output, stop),
            Source::Repository => self.checkout_steps(CheckoutSource::Whole, stop),
        }
    }

    fn holder(&self, path: &Path) -> Result<Option<u32>, String> {
        let table = self.cwds.as_ref().map_err(Clone::clone)?;
        if let Some(pid) = reap::inside(table, path) {
            return Ok(Some(pid));
        }
        // An open file under it: `lsof -t +D` for a directory, `lsof -t` for
        // a file; one pid per holder, exit 1 and no output for none.
        let text = path.to_string_lossy();
        let args: Vec<&str> = if path.is_dir() {
            vec!["-t", "+D", &text]
        } else {
            vec!["-t", &text]
        };
        let out = self
            .run("lsof", &args, PROBE_WALL)
            .map_err(|cause| format!("lsof: {cause}"))?;
        let first = out
            .stdout
            .lines()
            .next()
            .and_then(|line| line.trim().parse::<u32>().ok());
        match (first, out.code) {
            (Some(pid), _) => Ok(Some(pid)),
            (None, 1) if out.stderr.trim().is_empty() => Ok(None),
            (None, code) => Err(format!("lsof exit {code}")),
        }
    }

    fn gate(&self, action: &Action, effects: Effects) -> Gated {
        match &self.checkouts {
            Some(checkouts) => checkouts.gate(action, effects),
            None => Gated::Clear(None),
        }
    }

    fn execute(&self, action: &Action) -> Result<(), Refusal> {
        match action {
            Action::CleanCheckout(path) | Action::RemoveCheckout(path) => match &self.checkouts {
                Some(checkouts) => checkouts.execute(path),
                None => Err(Refusal::Failed("no checkout is a candidate".into())),
            },
            Action::Remove(path) => {
                // Re-checked at the moment of removal: a link swapped in
                // since the listing is never followed.
                let meta = std::fs::symlink_metadata(path)
                    .map_err(|cause| format!("{}: {cause}", path.display()))?;
                if meta.file_type().is_symlink() {
                    return Err(Refusal::Failed("now a symlink".into()));
                }
                let removed = if meta.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
                removed.map_err(|cause| Refusal::Failed(format!("{}: {cause}", path.display())))
            }
            Action::Command(argv) => {
                let Some((program, rest)) = argv.split_first() else {
                    return Err(Refusal::Failed("empty command".into()));
                };
                let args: Vec<&str> = rest.iter().map(String::as_str).collect();
                let out = self
                    .cleaners
                    .run(program, &args, &self.home, CLEANER_WALL)?;
                if out.code == 0 {
                    Ok(())
                } else {
                    Err(Refusal::Failed(format!("exit {}", out.code)))
                }
            }
        }
    }
}

/// The owner of a file, where the platform has one.
#[cfg(unix)]
fn file_owner(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.uid())
}

/// Off unix a file has no owner to read.
#[cfg(not(unix))]
fn file_owner(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

/// A tmp entry name the reclaim may consider.
pub fn tmp_name_ok(name: &str) -> bool {
    !(name.starts_with('.') || name.starts_with("claude-") || name.starts_with("com.apple."))
}

fn on_path(binary: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
}

/// The linked worktrees of `repo` whose owner reads `gone` in the output of
/// `greenbelay board --json`. A document of another shape is an error: a
/// renamed key must not read as "nothing to free".
pub fn gone_worktrees(board: &str, repo: &Path) -> Result<Vec<PathBuf>, String> {
    let document: serde_json::Value =
        serde_json::from_str(board).map_err(|cause| format!("board json: {cause}"))?;
    let here = reap::canonical(repo);
    let boards = match &document {
        serde_json::Value::Array(rows) => rows.as_slice(),
        other => std::slice::from_ref(other),
    };
    let ours = boards.iter().find(|entry| {
        entry
            .get("path")
            .and_then(|path| path.as_str())
            .is_some_and(|path| reap::canonical(Path::new(path)) == here)
    });
    let Some(worktrees) = ours
        .and_then(|entry| entry.get("worktrees"))
        .and_then(|list| list.as_array())
    else {
        return Err("board json: no worktrees for this repository".into());
    };
    let mut found = Vec::new();
    for worktree in worktrees {
        let Some(path) = worktree.get("path").and_then(|path| path.as_str()) else {
            continue;
        };
        let gone = worktree
            .get("owner")
            .and_then(|owner| owner.get("state"))
            .and_then(|state| state.as_str())
            == Some("gone");
        let path = PathBuf::from(path);
        if gone && reap::canonical(&path) != here {
            found.push(path);
        }
    }
    Ok(found)
}
