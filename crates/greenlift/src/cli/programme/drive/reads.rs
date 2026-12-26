//! The wall a pass's own git reads share (docs/plans/2026-12-25-pass-reads-have-one-deadline.md):
//! its variable, and the failure of a pass whose reads ran past it.

use super::super::claim_cli::shell_quote;
use super::super::CliError;
use greenlift_programme::programme::gitgate::Gate;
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

#[cfg(test)]
mod tests {
    use super::*;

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
