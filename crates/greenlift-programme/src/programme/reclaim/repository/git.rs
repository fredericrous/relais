//! What the gates ask git, and what they read from its answers.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use greenlift_core::procs::{run_with_timeout, Ended};

use super::{gates, Checkouts, KeptAside, Stay, PROBE_WALL};
use crate::programme::reap;
use crate::programme::repos::clone::{self, quiet_git};
use crate::programme::repos::Repos;

const FETCH_WALL: Duration = Duration::from_secs(120);
const ASK_WALL: Duration = Duration::from_secs(30);
/// The refs greenlift's own runs leave: saved in a bundle, never pushed.
/// `refs/relais/` is the prefix relais left before the rename, kept by a
/// checkout `greenlift migrate` did not reach; saved the same way.
const RUN_REFS: [&str; 2] = ["refs/greenlift/", "refs/relais/"];
/// The task directory greenlift keeps in a checkout, then relais's name for it.
const TASK_DIRS: [&str; 2] = [".greenlift", ".relais"];

fn is_run_ref(name: &str) -> bool {
    RUN_REFS.iter().any(|prefix| name.starts_with(prefix))
}
/// Verdicts the gate tools cache as notes.
const CACHED_NOTES: [&str; 3] = [
    "refs/notes/amont-",
    "refs/notes/greengate-",
    "refs/notes/greensummit",
];
/// `.greenlift` larger than this keeps its checkout.
const TASKS_CAP: u64 = 16 * 1024 * 1024;

/// What origin was shown to hold.
pub(super) struct Proven {
    /// The commit of its default branch.
    pub(super) head: String,
    /// Every ref of the checkout, `HEAD` first, as they were proven.
    pub(super) refs: String,
}

/// What `git ls-remote --symref origin` said.
struct Advertised {
    /// Every sha, the peeled ones included.
    shas: BTreeSet<String>,
    /// The names under `refs/heads/`.
    branches: BTreeSet<String>,
    default_branch: String,
    head: String,
}

impl Advertised {
    fn parse(text: &str) -> Option<Self> {
        let mut shas = BTreeSet::new();
        let mut branches = BTreeSet::new();
        let (mut default_branch, mut head) = (None, None);
        for line in text.lines() {
            let (sha, name) = line.split_once('\t')?;
            if let Some(target) = sha.strip_prefix("ref: ") {
                if name == "HEAD" {
                    default_branch = target.strip_prefix("refs/heads/").map(str::to_string);
                }
                continue;
            }
            if name == "HEAD" {
                head = Some(sha.to_string());
            }
            if let Some(branch) = name.strip_prefix("refs/heads/") {
                branches.insert(branch.to_string());
            }
            shas.insert(sha.to_string());
        }
        Some(Self {
            shas,
            branches,
            default_branch: default_branch?,
            head: head?,
        })
    }
}

impl Checkouts<'_> {
    /// Runs git on the checkout at `path` alone, never on one above it.
    pub(super) fn git(&self, path: &Path, args: &[&str]) -> Result<String, Stay> {
        let (code, stdout) = self.git_code(path, args)?;
        if code == 0 {
            return Ok(stdout);
        }
        Err(Stay::Unknown(format!(
            "git {} exit {code}",
            args.first().copied().unwrap_or_default()
        )))
    }

    fn git_code(&self, path: &Path, args: &[&str]) -> Result<(i32, String), Stay> {
        let mut all = vec![
            "-c",
            "core.fsmonitor=false",
            "--git-dir=.git",
            "--work-tree=.",
        ];
        all.extend(args);
        let out = reap::git(self.runner, path, &all, PROBE_WALL).map_err(Stay::Unknown)?;
        Ok((out.code, out.stdout))
    }

    /// Git with `input` on its stdin.
    fn git_fed(&self, path: &Path, args: &[&str], input: String) -> Result<String, Stay> {
        let mut command = greenlift_core::git::git_command(path);
        command.arg("--git-dir=.git").args(args);
        let name = args.first().copied().unwrap_or_default();
        let end = run_with_timeout(
            command,
            PROBE_WALL,
            Some(input.into_bytes()),
            Some(greenlift_core::procs::interrupt::flag()),
        )
        .map_err(|error| Stay::Unknown(format!("git {name}: {error}")))?;
        match end.ended {
            Ended::Exited(0) => Ok(end.stdout),
            other => Err(Stay::Unknown(format!("git {name}: {}", other.describe()))),
        }
    }

    /// No change, nothing under way, nothing git was told not to look at.
    pub(super) fn clean(&self, path: &Path) -> Result<(), Stay> {
        gates::nothing_under_way(path)?;
        let changes = self.git(path, &["status", "--porcelain", "--untracked-files=all"])?;
        if let Some(first) = changes.lines().next() {
            return Err(Stay::Kept(format!(
                "{} uncommitted change(s): {}",
                changes.lines().count(),
                first.trim()
            )));
        }
        let hidden = self.git(path, &["ls-files", "-v"])?;
        match hidden
            .lines()
            .find(|line| line.starts_with(|tag: char| tag == 'S' || tag.is_ascii_lowercase()))
        {
            Some(line) => Err(Stay::Kept(format!(
                "git does not watch {}",
                line.get(2..).unwrap_or_default()
            ))),
            None => self.no_repository_inside(path),
        }
    }

    /// What is under a repository committed as a link (mode 160000) is not
    /// in git's answers: its own work, or a file put in an empty one.
    fn no_repository_inside(&self, path: &Path) -> Result<(), Stay> {
        let listed = self.git(path, &["ls-files", "--stage", "-z"])?;
        for entry in listed.split('\0') {
            let Some((_, rel)) = entry
                .strip_prefix("160000 ")
                .and_then(|entry| entry.split_once('\t'))
            else {
                continue;
            };
            if !super::listing(&path.join(rel))
                .map_err(Stay::Unknown)?
                .is_empty()
            {
                return Err(Stay::Kept(format!("{rel} is a repository of its own")));
            }
        }
        Ok(())
    }

    /// The ignored paths, a wholly ignored directory once, with its `/`.
    fn ignored(&self, path: &Path) -> Result<Vec<String>, Stay> {
        let listed = self.git(
            path,
            &[
                "status",
                "--porcelain",
                "-z",
                "--untracked-files=normal",
                "--ignored=traditional",
            ],
        )?;
        Ok(listed
            .split('\0')
            .filter_map(|line| line.strip_prefix("!! "))
            .map(str::to_string)
            .collect())
    }

    /// The build output an install or a build puts back.
    pub(super) fn outputs(&self, path: &Path) -> Result<Vec<PathBuf>, Stay> {
        Ok(self
            .ignored(path)?
            .iter()
            .filter_map(|rel| rel.strip_suffix('/'))
            .map(|rel| path.join(rel))
            .filter(|dir| {
                std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir())
                    && gates::is_output(path, dir)
            })
            // What a deletion cut short left behind.
            .chain(Some(super::trash(path)).filter(|trash| trash.is_dir()))
            .collect())
    }

    /// Every ignored path is one an install, a build or a tool puts back, or
    /// greenlift's own task contracts, which the removal saves.
    pub(super) fn only_rebuildable(&self, path: &Path) -> Result<(), Stay> {
        for rel in self.ignored(path)? {
            if TASK_DIRS.iter().any(|dir| rel == format!("{dir}/")) {
                continue;
            }
            if !gates::is_rebuildable(Path::new(&rel)) {
                return Err(Stay::Kept(format!("{rel} is ignored and only here")));
            }
            if let Some(found) = gates::own_file_in(path, &rel)? {
                return Err(Stay::Kept(format!("{found} is ignored and only here")));
            }
        }
        Ok(())
    }

    /// The config a clone lacks and gets back.
    pub(super) fn config(&self, path: &Path) -> Result<Vec<(String, String)>, Stay> {
        let listed = self.git(path, &["config", "--local", "--list", "-z"])?;
        gates::saved_config(&listed)
    }

    /// Each hook is git's sample, the greengate shim, or the template's.
    pub(super) fn hooks(&self, path: &Path) -> Result<(), Stay> {
        // Exit 1: no template is set.
        let template = match self.git_code(path, &["config", "--path", "init.templateDir"])? {
            (0, printed) => Some(PathBuf::from(printed.trim()).join("hooks")),
            _ => None,
        };
        gates::hooks_are_known(&path.join(".git/hooks"), template.as_deref())
    }

    /// `HEAD` and every ref, one `<sha> <type> <name>` a line.
    pub(super) fn refs(&self, path: &Path) -> Result<String, Stay> {
        let head = self.git(path, &["rev-parse", "HEAD"])?;
        let named = self.git(
            path,
            &[
                "for-each-ref",
                "--format=%(objectname) %(objecttype) %(refname)",
            ],
        )?;
        Ok(format!("{} commit HEAD\n{named}", head.trim()))
    }

    /// Fetches, then proves that every commit of every ref is reachable from
    /// a sha origin advertises now. A squash-merged branch passes by its
    /// `refs/pull/<n>/head`. A commit made later is in none of the answer.
    pub(super) fn on_origin(&self, path: &Path) -> Result<Proven, Stay> {
        let cannot = |what: &str| {
            let what = what.to_string();
            move |why: String| Stay::Unknown(format!("{what}: {why}"))
        };
        quiet_git(path, &["fetch", "-q", "origin"], FETCH_WALL).map_err(cannot("fetch"))?;
        let printed = quiet_git(path, &["ls-remote", "--symref", "origin"], ASK_WALL)
            .map_err(cannot("ls-remote"))?;
        let advertised = Advertised::parse(&printed)
            .ok_or_else(|| Stay::Unknown("origin names no default branch".into()))?;
        let refs = self.refs(path)?;
        let tips = work_tips(&refs, &advertised.shas)?;
        let known = self.present(path, &advertised.shas)?;
        let mut asked: String = tips.iter().map(|tip| format!("{tip}\n")).collect();
        asked.extend(known.iter().map(|sha| format!("^{sha}\n")));
        let lacking = self.git_fed(path, &["rev-list", "--stdin"], asked)?;
        if let Some(first) = lacking.lines().next() {
            let holder = self.git(
                path,
                &[
                    "for-each-ref",
                    "--count=1",
                    "--format=%(refname:short)",
                    "--contains",
                    first,
                ],
            )?;
            return Err(Stay::Kept(format!(
                "origin lacks {} commit(s) of {}",
                lacking.lines().count(),
                if holder.trim().is_empty() {
                    "HEAD"
                } else {
                    holder.trim()
                }
            )));
        }
        self.no_open_branch(path, &refs, &advertised)?;
        Ok(Proven {
            head: advertised.head,
            refs,
        })
    }

    /// The advertised shas this checkout has: one it never fetched (a pull
    /// request of someone else) would stop `rev-list`.
    fn present(&self, path: &Path, shas: &BTreeSet<String>) -> Result<Vec<String>, Stay> {
        let asked = shas.iter().map(|sha| format!("{sha}\n")).collect();
        let answers = self.git_fed(path, &["cat-file", "--batch-check"], asked)?;
        Ok(answers
            .lines()
            .filter_map(|line| {
                let mut words = line.split(' ');
                let (sha, kind) = (words.next()?, words.next()?);
                matches!(kind, "commit" | "tag").then(|| sha.to_string())
            })
            .collect())
    }

    /// A local branch still on origin and not in the default one is an open
    /// pull request's, on any forge.
    fn no_open_branch(&self, path: &Path, refs: &str, on: &Advertised) -> Result<(), Stay> {
        for branch in refs
            .lines()
            .filter_map(|line| line.split(' ').nth(2)?.strip_prefix("refs/heads/"))
            .filter(|branch| *branch != on.default_branch && on.branches.contains(*branch))
        {
            let local = format!("refs/heads/{branch}");
            match self.git_code(path, &["merge-base", "--is-ancestor", &local, &on.head])? {
                (0, _) => {}
                (1, _) => {
                    return Err(Stay::Kept(format!("{branch} is on origin and not merged")));
                }
                (code, _) => return Err(Stay::Unknown(format!("git merge-base exit {code}"))),
            }
        }
        Ok(())
    }

    /// Saves greenlift's run refs and task contracts, which no clone has, from
    /// the checkout of `path` set aside at `aside`. A bundle that does not
    /// read back whole refuses the removal.
    pub(super) fn keep_aside(
        &self,
        repos: &Repos,
        path: &Path,
        aside: &Path,
    ) -> Result<KeptAside, String> {
        let said = |stay: Stay| match stay {
            Stay::Kept(why) | Stay::Unknown(why) => why,
        };
        let stem = format!(
            "{}-{}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            self.now()
        );
        let mut kept = KeptAside {
            bundle: None,
            tasks: None,
        };
        let run_refs = |text: &str| -> BTreeSet<String> {
            text.lines()
                .filter_map(|line| {
                    let mut words = line.split(' ');
                    let (sha, name) = (words.next()?, words.next_back()?);
                    is_run_ref(name).then(|| format!("{sha} {name}"))
                })
                .collect()
        };
        let wanted = run_refs(&self.refs(aside).map_err(said)?);
        let dir = repos.bundles();
        std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        if !wanted.is_empty() {
            let bundle = dir.join(format!("{stem}.bundle"));
            let text = bundle.to_string_lossy().into_owned();
            kept.bundle = Some(bundle);
            let names = wanted
                .iter()
                .filter_map(|line| Some(format!("{}\n", line.split_once(' ')?.1)))
                .collect();
            let saved = self
                .git_fed(aside, &["bundle", "create", "-q", &text, "--stdin"], names)
                .and_then(|_| self.git(aside, &["bundle", "verify", "-q", &text]))
                .and_then(|_| self.git(aside, &["bundle", "list-heads", &text]))
                .map_err(said)
                .and_then(|heads| {
                    if run_refs(&heads) == wanted {
                        Ok(())
                    } else {
                        Err("does not hold every run ref".into())
                    }
                });
            if let Err(why) = saved {
                kept.discard();
                return Err(format!("{text}: {why}"));
            }
        }
        if let Some(tasks) = TASK_DIRS
            .iter()
            .map(|dir| aside.join(dir))
            .find(|tasks| tasks.is_dir())
        {
            let to = dir.join(format!("{stem}.greenlift"));
            kept.tasks = Some(to.clone());
            if let Err(error) = clone::copy_tree(&tasks, &to, TASKS_CAP) {
                kept.discard();
                return Err(error.to_string());
            }
        }
        Ok(kept)
    }
}

/// The commits `rev-list` must find on origin. A tag object, or a ref to
/// anything but a commit, must itself be advertised.
fn work_tips(refs: &str, advertised: &BTreeSet<String>) -> Result<BTreeSet<String>, Stay> {
    let mut tips = BTreeSet::new();
    for line in refs.lines() {
        let mut words = line.splitn(3, ' ');
        let (Some(sha), Some(kind), Some(name)) = (words.next(), words.next(), words.next()) else {
            return Err(Stay::Unknown(format!("unread ref line {line:?}")));
        };
        if name.starts_with("refs/remotes/")
            || is_run_ref(name)
            || CACHED_NOTES.iter().any(|prefix| name.starts_with(prefix))
        {
            continue;
        }
        if name == "refs/stash" {
            return Err(Stay::Kept("it holds a stash".into()));
        }
        if kind == "commit" {
            tips.insert(sha.to_string());
        } else if !advertised.contains(sha) {
            return Err(Stay::Kept(format!("origin lacks {name}")));
        }
    }
    Ok(tips)
}
