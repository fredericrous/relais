//! The wall a pass's own git reads share (docs/plans/2026-12-25-pass-reads-have-one-deadline.md),
//! and the one on the reads that order a round
//! (docs/plans/2026-12-26-round-order-reads-have-a-deadline.md): its variable,
//! and what is said of reads that ran past it.

use super::super::claim_cli::shell_quote;
use super::super::CliError;
use greenlift_programme::programme::gitgate::Gate;
use std::path::{Path, PathBuf};
use std::time::Duration;

const WALL_ENV: &str = "GREENLIFT_DRIVE_READS_WALL_SECS";
/// The same as `PROBE_WALL`, so one number is recognised in a log.
const READS_WALL: Duration = Duration::from_secs(300);
/// The longest wall the variable may set, in seconds.
const MOST_SECS: u64 = 86_400;
/// What the failure line sets to time the reads by hand.
const BY_HAND_SECS: u64 = 3_600;

/// A value of [`WALL_ENV`] that is no number of seconds from 1 to a day.
#[derive(Debug, PartialEq, Eq)]
struct BadWall(String);

impl std::fmt::Display for BadWall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{WALL_ENV}={:?} is not a number of seconds from 1 to {MOST_SECS}",
            self.0
        )
    }
}

fn wall_of(set: Option<String>) -> Result<Duration, BadWall> {
    match set {
        None => Ok(READS_WALL),
        Some(text) => match text.trim().parse::<u64>() {
            Ok(secs) if (1..=MOST_SECS).contains(&secs) => Ok(Duration::from_secs(secs)),
            _ => Err(BadWall(text)),
        },
    }
}

/// The wall of each map's reads, a bad value named on stderr and the default
/// used: a drive must not stop for it. A drive asks once.
pub(super) fn wall_or_default() -> Duration {
    wall_or_default_of(std::env::var(WALL_ENV).ok())
}

fn wall_or_default_of(set: Option<String>) -> Duration {
    wall_of(set).unwrap_or_else(|error| {
        eprintln!("greenlift: {error}; using {} s", READS_WALL.as_secs());
        READS_WALL
    })
}

/// What the ordering of a round left unread.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CutRead {
    /// The map, the repository or the round that was cut.
    pub(super) what: String,
    /// The line that says it, starting with `what`.
    pub(super) line: String,
}

/// The wall of the git reads that order a drive round.
#[derive(Debug, Clone, Copy)]
pub(super) struct OrderingWall<'a> {
    pub(super) wall: Duration,
    /// The `--root` the drive was given, which the by-hand command carries.
    pub(super) named_root: Option<&'a Path>,
}

impl OrderingWall<'_> {
    /// The budget of the next repository once the round has `spent` of its
    /// wall: a third of the wall or what is left, whichever is smaller;
    /// `None` when nothing is left.
    pub(super) fn share(&self, spent: Duration) -> Option<Duration> {
        let left = self.wall.saturating_sub(spent);
        (!left.is_zero()).then(|| (self.wall / 3).min(left))
    }

    /// What a budget of `after` that cut a read of `what` left unread.
    pub(super) fn cut_read(&self, what: String, unread: &str, after: Duration) -> CutRead {
        let root = self.named_root.map_or_else(String::new, |root| {
            format!(" --root {}", shell_quote(&root.display().to_string()))
        });
        let line = format!(
            "{what}: timed out after {} s of git reads ordering the round; not read: {unread}; \
             set {WALL_ENV} to raise the wall; time it by hand: \
             time env {WALL_ENV}={BY_HAND_SECS} greenlift programme drive --all{root} --dry-run",
            after.as_millis().div_ceil(1000)
        );
        CutRead { what, line }
    }

    /// The repositories never started, the round's wall spent.
    pub(super) fn never_read(&self, count: usize) -> CutRead {
        let noun = if count == 1 {
            "repository"
        } else {
            "repositories"
        };
        let unread = format!("{count} {noun}");
        self.cut_read("the round".to_string(), &unread, self.wall)
    }
}

/// A pass whose git reads ran past their wall.
#[derive(Debug)]
struct TimedOut {
    wall: Duration,
    step: &'static str,
    /// `Settled` when the cut was in a later step: the pass ran to its end
    /// on that step's fallback, and launched what it could.
    reached: Reached,
    slug: String,
    dir: String,
}

impl std::fmt::Display for TimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            wall,
            step,
            reached,
            slug,
            dir,
        } = self;
        let ran = match reached {
            Reached::Settled => "; the pass ran to its end, with fallbacks from that step on",
            Reached::Early => "",
        };
        write!(
            f,
            "programme git reads: timed out after {} s (cut at {step}){ran}; \
             set {WALL_ENV} to raise the wall; time it by hand: \
             time env {WALL_ENV}={BY_HAND_SECS} greenlift programme drive {slug} --dir {} --dry-run",
            wall.as_secs(),
            shell_quote(dir)
        )
    }
}

impl std::error::Error for TimedOut {}

/// Fails the pass of map `slug` when its gate ever cut a read, naming the
/// first step that saw it.
pub(super) fn check(gate: &Gate, slug: &str, dir: &str) -> Result<(), CliError> {
    checked(gate, slug, dir, Reached::Early)
}

/// [`check`] at the end of a pass that ran its steps and settled.
pub(super) fn check_settled(gate: &Gate, slug: &str, dir: &str) -> Result<(), CliError> {
    checked(gate, slug, dir, Reached::Settled)
}

/// How far the pass went before its cut was judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reached {
    /// It stops at the read that was cut.
    Early,
    /// It ran its steps and settled.
    Settled,
}

fn checked(gate: &Gate, slug: &str, dir: &str, reached: Reached) -> Result<(), CliError> {
    match gate.budget() {
        Some(wall) if gate.was_cut() => Err(CliError::Operational {
            operation: "programme drive",
            cause: Box::new(TimedOut {
                wall,
                step: gate.cut_at().unwrap_or("a later step"),
                reached,
                slug: slug.to_string(),
                dir: dir.to_string(),
            }),
        }),
        _ => Ok(()),
    }
}

/// [`check`] after the setup read `step`, before the pass acts on its answer.
pub(super) fn check_after(
    gate: &Gate,
    step: &'static str,
    slug: &str,
    dir: &str,
) -> Result<(), CliError> {
    gate.note_cut_at(step);
    check(gate, slug, dir)
}

/// How many checkouts each group of [`origins_line`] names.
const ORIGINS_SHOWN: usize = 3;

/// Says once, when it drops or [`OriginsSaid::say`] runs, the line of the
/// origin reads that ran into their shared wall, so that every way out of a
/// drive says it, an early error or a failed stdout write included.
pub(super) struct OriginsSaid<'a> {
    gate: &'a Gate,
    said: bool,
}

impl<'a> OriginsSaid<'a> {
    pub(super) fn new(gate: &'a Gate) -> Self {
        Self { gate, said: false }
    }

    /// Prints the line now, if there is one, and never again.
    pub(super) fn say(&mut self) {
        if std::mem::replace(&mut self.said, true) {
            return;
        }
        let unread = self.gate.origins_unread();
        let wall = self.gate.origin_reads_wall();
        if let Some(line) = origins_line(wall, &unread.timed_out, &unread.not_read) {
            eprintln!("{line}");
        }
    }
}

impl Drop for OriginsSaid<'_> {
    fn drop(&mut self) {
        self.say();
    }
}

/// The line naming the checkouts whose origin read timed out and those the
/// spent wall left unread; `None` when there are none. It ends with the
/// command that reads a timed-out checkout, else the first not read, so the
/// command copies alone.
fn origins_line(wall: Duration, timed_out: &[PathBuf], not_read: &[PathBuf]) -> Option<String> {
    let target = timed_out.first().or_else(|| not_read.first())?;
    let group = |label: &str, paths: &[PathBuf]| {
        let mut shown: Vec<String> = paths
            .iter()
            .take(ORIGINS_SHOWN)
            .map(|path| path.display().to_string())
            .collect();
        if paths.len() > ORIGINS_SHOWN {
            shown.push(format!("and {} more", paths.len() - ORIGINS_SHOWN));
        }
        (!paths.is_empty()).then(|| format!("{label}: {}", shown.join(", ")))
    };
    let groups: Vec<String> = [group("timed out", timed_out), group("not read", not_read)]
        .into_iter()
        .flatten()
        .collect();
    Some(format!(
        "greenlift: origin reads stopped at their {} s wall in sum; {}; others may be unread \
         too, and renamed checkouts there are not matched. To see why (Ctrl-C if it hangs), \
         run: git --git-dir={} remote get-url origin",
        wall.as_secs(),
        groups.join("; "),
        shell_quote(&target.join(".git").display().to_string())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one() {
        let paths = |names: &[&str]| -> Vec<PathBuf> {
            names
                .iter()
                .map(|name| PathBuf::from(format!("/r/{name}")))
                .collect()
        };
        let wall = Duration::from_secs(30);
        // Joined as the line joins it: Windows adds a `\`, which gets quoted.
        let git_dir =
            |checkout: &str| shell_quote(&Path::new(checkout).join(".git").display().to_string());
        // Pinned, so a fault shared with production does not pass unseen.
        let (plain, spaced) = if cfg!(windows) {
            (r"'/r/h1\.git'", r"'/r/a b\.git'")
        } else {
            ("/r/h1/.git", "'/r/a b/.git'")
        };
        assert_eq!(git_dir("/r/h1"), plain);
        assert_eq!(git_dir("/r/a b"), spaced);
        assert_eq!(origins_line(wall, &[], &[]), None);
        assert_eq!(
            origins_line(wall, &paths(&["h1"]), &paths(&["a b", "c", "d", "e"])).as_deref(),
            Some(
                format!(
                    "greenlift: origin reads stopped at their 30 s wall in sum; timed out: /r/h1; \
                     not read: /r/a b, /r/c, /r/d, and 1 more; others may be unread too, and \
                     renamed checkouts there are not matched. To see why (Ctrl-C if it hangs), \
                     run: git --git-dir={} remote get-url origin",
                    git_dir("/r/h1")
                )
                .as_str()
            )
        );
        let line = origins_line(wall, &[], &paths(&["a b"])).expect("a line");
        assert!(line.contains("; not read: /r/a b; "), "{line}");
        assert!(line.contains("git --git-dir='"), "{line}");
        let end = format!("git --git-dir={} remote get-url origin", git_dir("/r/a b"));
        assert!(line.ends_with(&end), "{line}");
    }

    #[test]
    fn a_bad_wall_gives_the_default_and_a_good_one_is_read() {
        let given = |text: &str| wall_of(Some(text.to_string()));
        assert_eq!(wall_of(None), Ok(Duration::from_secs(300)));
        assert_eq!(given(" 10 "), Ok(Duration::from_secs(10)));
        assert_eq!(given("86400"), Ok(Duration::from_secs(86_400)));
        for bad in ["0", "86401", "-1", "5m", ""] {
            assert_eq!(given(bad), Err(BadWall(bad.to_string())), "{bad}");
        }
        assert_eq!(
            wall_or_default_of(Some("x".to_string())),
            Duration::from_secs(300)
        );
        assert_eq!(
            wall_or_default_of(Some("7".to_string())),
            Duration::from_secs(7)
        );
        assert_eq!(wall_or_default_of(None), Duration::from_secs(300));
    }

    #[test]
    fn a_repository_gets_a_third_of_the_wall_or_what_is_left() {
        let secs = Duration::from_secs;
        let wall = OrderingWall {
            wall: secs(300),
            named_root: None,
        };
        assert_eq!(wall.share(Duration::ZERO), Some(secs(100)));
        assert_eq!(wall.share(secs(250)), Some(secs(50)));
        assert_eq!(wall.share(secs(300)), None);
        assert_eq!(wall.share(secs(400)), None);
    }

    #[test]
    fn a_share_under_a_second_is_never_said_as_zero() {
        let wall = OrderingWall {
            wall: Duration::from_secs(1),
            named_root: None,
        };
        let cut = wall.cut_read(
            "alpha".into(),
            "the rest of alpha",
            Duration::from_millis(333),
        );
        assert!(
            cut.line.starts_with("alpha: timed out after 1 s "),
            "{}",
            cut.line
        );
    }

    #[test]
    fn the_unread_repositories_are_counted_and_a_named_root_is_quoted() {
        let wall = OrderingWall {
            wall: Duration::from_secs(300),
            named_root: Some(Path::new("a root")),
        };
        assert_eq!(
            wall.never_read(2).line,
            "the round: timed out after 300 s of git reads ordering the round; \
             not read: 2 repositories; set GREENLIFT_DRIVE_READS_WALL_SECS to raise the wall; \
             time it by hand: time env GREENLIFT_DRIVE_READS_WALL_SECS=3600 \
             greenlift programme drive --all --root 'a root' --dry-run"
        );
    }

    #[test]
    fn a_cut_fails_with_the_step_and_a_quoted_directory() {
        let gate = Gate::new(1).budgeted(Duration::ZERO);
        assert!(check(&gate, "p", "a dir").is_ok(), "nothing cut yet");
        assert_eq!(gate.wall(Duration::from_secs(1)), None);
        let error = check_after(&gate, "the branch heads", "p", "a dir/p").expect_err("cut");
        assert_eq!(
            error.to_string(),
            "programme drive: programme git reads: timed out after 0 s (cut at the branch heads); \
             set GREENLIFT_DRIVE_READS_WALL_SECS to raise the wall; time it by hand: time env GREENLIFT_DRIVE_READS_WALL_SECS=3600 greenlift programme drive p \
             --dir 'a dir/p' --dry-run"
        );
    }
}
