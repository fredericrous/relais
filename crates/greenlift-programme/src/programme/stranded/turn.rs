//! The pass's place in the merge line of the default branch
//! (`refs/merge-turn/<base>`), kept by the merge-when-green skill's
//! `merge_turn.py` under the contract `greengate ship` has with it. It runs in
//! the main checkout, where `ship` runs too, so both are the same owner. The
//! pass never creates a line.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::body::{last_line, plain};
use crate::programme::reap::{base_of, Out, ReadFailure, Runner, PROBE_WALL};
use crate::programme::watch::roots::shell_quote;

/// Where the script is when git config names none, under the home directory.
pub const DEFAULT_SCRIPT: &str = ".claude/skills/merge-when-green/merge_turn.py";
const SCRIPT_KEY: &str = "greengate.ship.merge-turn";
/// Longer than the script's own 60 s limit on a git call, so the script ends its
/// git children before the pass kills it.
const CALL_WALL: Duration = Duration::from_secs(90);

/// The main checkout whose line a call has to do with.
#[derive(Clone, Copy)]
pub struct Checkout<'a> {
    pub runner: &'a dyn Runner,
    pub dir: &'a Path,
    /// The script where git config names none.
    pub script: &'a Path,
}

/// Why the line could not be read, and the command that shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    pub why: String,
    pub next: String,
}

/// What asking for the turn answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    Held,
    /// No script, or no ref on origin.
    NoLine,
    /// Others are ahead: the script's line.
    Waiting(String),
    /// Another worktree has this pull request's place: the script's line.
    Foreign(String),
    Unreadable(Unread),
    /// A signal cut a read of the line: nothing is known.
    Interrupted,
}

/// What giving the place up came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Left {
    /// No place of this pass is left to give up.
    Gone,
    Unreadable(Unread),
    /// A signal cut a read of the line: the place may still be held.
    Interrupted,
}

/// Why the line was not found.
enum Miss {
    Unread(Unread),
    Interrupted,
}

/// The line a call has to do with.
struct Line<'a> {
    checkout: Checkout<'a>,
    script: PathBuf,
    base: String,
}

/// The command that shows the ref of `base`.
fn show_ref(checkout: Checkout<'_>, base: &str) -> String {
    let dir = shell_quote(&checkout.dir.display().to_string());
    let line = shell_quote(&format!("refs/merge-turn/{base}"));
    format!("git -C {dir} ls-remote origin {line}")
}

impl<'a> Line<'a> {
    /// `None` when there is no line to stand in.
    fn find(checkout: Checkout<'a>) -> Result<Option<Self>, Miss> {
        let base = base_of(checkout.runner, checkout.dir);
        let base = base.strip_prefix("origin/").unwrap_or(&base).to_string();
        let unread = |why: String| {
            Miss::Unread(Unread {
                why: plain(&why),
                next: show_ref(checkout, &base),
            })
        };
        let git = |args: &[&str]| {
            checkout
                .runner
                .read("git", args, checkout.dir, PROBE_WALL)
                .map_err(|failure| match failure {
                    ReadFailure::Interrupted => Miss::Interrupted,
                    ReadFailure::Failed(why) | ReadFailure::Unstarted(why) => unread(why),
                })
        };
        let configured = git(&["config", "--type=path", "--get", SCRIPT_KEY])?;
        let script = match (configured.code, configured.stdout.trim()) {
            (0, "off") => return Ok(None),
            (0, "") | (1, _) => checkout.script.to_path_buf(),
            (0, path) => checkout.dir.join(path),
            _ => return Err(unread(format!("git config: {}", last_line(&configured)))),
        };
        if !script.is_file() {
            return Ok(None);
        }
        let full = format!("refs/merge-turn/{base}");
        let listed = git(&["ls-remote", "origin", &full])?;
        if listed.code != 0 {
            return Err(unread(last_line(&listed)));
        }
        if listed.stdout.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            checkout,
            script,
            base,
        }))
    }

    /// `python3 <script> <verb>` for `number`.
    fn call(&self, verb: &str, number: u64, extra: &[&str]) -> Result<Out, Unread> {
        let script = self.script.to_string_lossy();
        let dir = self.checkout.dir.to_string_lossy();
        let number = number.to_string();
        let mut args = vec![
            &*script, verb, "--repo", &dir, "--base", &self.base, "--pr", &number,
        ];
        args.extend_from_slice(extra);
        self.checkout
            .runner
            .run("python3", &args, self.checkout.dir, CALL_WALL)
            .map_err(|cause| Unread {
                why: plain(&format!("merge_turn.py: {cause}")),
                next: show_ref(self.checkout, &self.base),
            })
    }

    /// An exit that is no answer: why, with the script's own next command.
    fn unread(&self, out: &Out) -> Unread {
        let is_next = |line: &&str| line.trim_start().starts_with("next:");
        let next = out
            .stderr
            .lines()
            .find(is_next)
            .and_then(|line| line.trim_start().strip_prefix("next:"))
            .map_or_else(
                || show_ref(self.checkout, &self.base),
                |next| plain(next.trim()),
            );
        let said = out
            .stderr
            .lines()
            .filter(|line| !is_next(line))
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .or_else(|| {
                out.stdout
                    .lines()
                    .map(str::trim)
                    .rfind(|line| !line.is_empty())
            });
        let why = said.map_or_else(|| format!("merge_turn.py exit {}", out.code), plain);
        Unread { why, next }
    }
}

/// The script's answer, which it prints last on stdout.
fn answer(out: &Out) -> String {
    out.stdout
        .trim()
        .lines()
        .last()
        .map_or_else(|| format!("merge_turn.py exit {}", out.code), plain)
}

/// Joins the line for `number`, or renews its place; never waits.
pub fn take(checkout: Checkout<'_>, number: u64) -> Turn {
    let line = match Line::find(checkout) {
        Ok(Some(line)) => line,
        Ok(None) => return Turn::NoLine,
        Err(Miss::Unread(unread)) => return Turn::Unreadable(unread),
        Err(Miss::Interrupted) => return Turn::Interrupted,
    };
    match line.call("take", number, &["--wait", "0"]) {
        Ok(out) => match out.code {
            0 => Turn::Held,
            75 => Turn::Waiting(answer(&out)),
            10 => Turn::Foreign(answer(&out)),
            _ => Turn::Unreadable(line.unread(&out)),
        },
        Err(unread) => Turn::Unreadable(unread),
    }
}

/// Gives the place of `number` up, best effort: a place expires by itself.
pub fn leave(checkout: Checkout<'_>, number: u64) -> Left {
    let line = match Line::find(checkout) {
        Ok(Some(line)) => line,
        Ok(None) => return Left::Gone,
        Err(Miss::Unread(unread)) => return Left::Unreadable(unread),
        Err(Miss::Interrupted) => return Left::Interrupted,
    };
    match line.call("leave", number, &[]) {
        // 10: the place is another worktree's, so there is none of ours.
        // 75: the ref is busy, and the place expires by itself.
        Ok(out) if matches!(out.code, 0 | 10 | 75) => Left::Gone,
        Ok(out) => Left::Unreadable(line.unread(&out)),
        Err(unread) => Left::Unreadable(unread),
    }
}
