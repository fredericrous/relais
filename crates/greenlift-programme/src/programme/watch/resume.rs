//! What the watcher does about a dead session (drive-only t22): whether a
//! dead driver is resumed now, the stamp that bounds how often, the actions
//! `watch --end-dead --resume` takes and the one line each writes to
//! `<state>/watch/actions.log`. The process work (spawning `claude`,
//! freeing claims) is the CLI's; this file decides and renders.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A driver is resumed at most once in this many seconds (t17).
pub const RESUME_EVERY_SECS: i64 = 10 * 60;

/// A driver is resumed at most this many times in [`RESUME_WINDOW_SECS`];
/// then the watcher gives up on it.
pub const MAX_RESUMES: u32 = 3;

/// The window [`MAX_RESUMES`] counts in.
pub const RESUME_WINDOW_SECS: i64 = 24 * 60 * 60;

/// Stamps and resume outputs older than this are pruned by a tick.
pub const PRUNE_AFTER_SECS: i64 = 7 * 24 * 60 * 60;

/// `<state>/watch`.
pub fn watch_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("watch")
}

/// `<state>/watch/resumed/<session>`: the session's resume stamp.
pub fn stamp_path(watch: &Path, session: &str) -> PathBuf {
    watch.join("resumed").join(session)
}

/// `<state>/watch/resumed/<session>.lock`, held across the stamp's read,
/// the decision and its write.
pub fn lock_path(watch: &Path, session: &str) -> PathBuf {
    watch.join("resumed").join(format!("{session}.lock"))
}

/// `<state>/watch/no-resume/<session>`: the person's opt-out.
pub fn opt_out_path(watch: &Path, session: &str) -> PathBuf {
    watch.join("no-resume").join(session)
}

/// `<state>/watch/roots/resumes`: each root session resume's stdout,
/// stderr and exit files (t21).
pub fn root_resumes_dir(watch: &Path) -> PathBuf {
    watch.join("roots").join("resumes")
}

/// `<state>/watch/resumes`: each resume's stdout, stderr and exit files.
pub fn resumes_dir(watch: &Path) -> PathBuf {
    watch.join("resumes")
}

/// `<state>/watch/actions.log`.
pub fn log_path(watch: &Path) -> PathBuf {
    watch.join("actions.log")
}

/// `<state>/watch/last-tick`, touched by every acting tick and by `programme
/// tick` when it starts and returns; `relais doctor` reads its age.
pub fn last_tick_path(watch: &Path) -> PathBuf {
    watch.join("last-tick")
}

/// How often a session was resumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// The first resume of the current window.
    pub first_at: i64,
    /// The latest resume.
    pub last_at: i64,
    /// Resumes since `first_at`.
    pub count: u32,
    /// When the watcher said it gave up, so it says it once.
    #[serde(default)]
    pub gave_up_at: Option<i64>,
}

/// What to do about one dead driver.
/// The person's opt-out (`no-resume/<session>`) is checked before: it is
/// not a matter of the stamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Resumed under [`RESUME_EVERY_SECS`] ago.
    Waiting { minutes: i64 },
    /// Resumed [`MAX_RESUMES`] times in the window; the stamp says whether
    /// a tick already said so (`gave_up_at`).
    GaveUp { stamp: Stamp },
    /// Resume it now.
    Resume,
}

/// The stamp as it counts at `now`: a window older than
/// [`RESUME_WINDOW_SECS`] starts again.
fn current(stamp: Option<&Stamp>, now: i64) -> Option<Stamp> {
    stamp
        .copied()
        .filter(|stamp| now - stamp.first_at <= RESUME_WINDOW_SECS)
}

/// A driver's ladder: the first resume at once, then each 10 min after
/// the previous one, [`MAX_RESUMES`] in all.
pub const DRIVER_LADDER: [i64; MAX_RESUMES as usize] = [0, RESUME_EVERY_SECS, RESUME_EVERY_SECS];

/// A root session's ladder (fleet-orchestrator t21, the revised t02): at
/// once, 1 min after, 5 min after that, then give up.
pub const ROOT_LADDER: [i64; 3] = [0, 60, 300];

/// What to do about a dead driver with this stamp at `now`.
pub fn decide(stamp: Option<&Stamp>, now: i64) -> Decision {
    decide_on(stamp, now, &DRIVER_LADDER)
}

/// What to do about a dead session on `ladder`: `ladder[n]` is the wait
/// after the `n`th resume before the next one; a stamp with as many resumes
/// as the ladder has steps is given up on.
pub fn decide_on(stamp: Option<&Stamp>, now: i64, ladder: &[i64]) -> Decision {
    let Some(stamp) = current(stamp, now) else {
        return Decision::Resume;
    };
    let count = usize::try_from(stamp.count).unwrap_or(usize::MAX);
    let Some(&wait) = ladder.get(count) else {
        return Decision::GaveUp { stamp };
    };
    let since = now - stamp.last_at;
    if since < wait {
        return Decision::Waiting {
            minutes: since.max(0) / 60,
        };
    }
    Decision::Resume
}

/// The stamp to write before a resume at `now`.
pub fn resumed(stamp: Option<&Stamp>, now: i64) -> Stamp {
    match current(stamp, now) {
        Some(stamp) => Stamp {
            last_at: now,
            count: stamp.count.saturating_add(1),
            ..stamp
        },
        None => Stamp {
            first_at: now,
            last_at: now,
            count: 1,
            gave_up_at: None,
        },
    }
}

/// Reads a stamp; a missing or unparsable one is none. A stamp is written
/// whole (renamed into place), so one that does not parse was damaged from
/// outside; reading it as none restarts the count rather than stopping
/// every resume of that driver for good.
pub fn read_stamp(path: &Path) -> Option<Stamp> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes a stamp atomically (a temporary file renamed over it).
pub fn write_stamp(path: &Path, stamp: &Stamp) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_string(stamp).map_err(io::Error::other)?;
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let staging = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&staging, text)?;
    std::fs::rename(&staging, path)
}

/// One thing the watcher did, or decided not to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// `--end-dead` freed the session's claims.
    Freed { session: String, claims: usize },
    /// A `dead` row read again was no longer dead.
    Skipped { session: String, why: String },
    /// A programme lock stayed busy: the session is marked ended.
    LockBusy { session: String },
    /// A free or a resume failed; `next` is the command to run.
    Failed {
        session: String,
        why: String,
        next: String,
    },
    /// A driver was resumed.
    Resumed {
        session: String,
        slugs: Vec<String>,
        pid: u32,
        cwd: PathBuf,
    },
    /// A driver resumed too recently: stderr only.
    Waiting { session: String, minutes: i64 },
    /// Another watch holds the driver's resume lock: stderr only.
    Busy { session: String },
    /// A driver resumed [`MAX_RESUMES`] times in the window.
    GaveUp { session: String },
    /// The person opted the driver out.
    OptedOut { session: String },
    /// A programme the session holds claims in is paused: stderr only.
    Paused { session: String },
    /// A dead detached root session was resumed (t21).
    RootResumed {
        session: String,
        pid: u32,
        cwd: PathBuf,
    },
    /// A root session resumed on every step of its ladder.
    RootGaveUp {
        session: String,
        cwd: Option<PathBuf>,
    },
    /// A stuck relay's line was given a fresh session.
    Relayed {
        session: String,
        run: String,
        cwd: PathBuf,
    },
    /// A stuck relay's line resumes a drive, which the tick drives itself.
    RelaySkipped { session: String },
    /// A headless session waiting on the person was handed to a model run.
    Handed {
        session: String,
        kind: String,
        run: String,
    },
    /// A waiting session's model run ended `HELD` (t32): its `wait_held`
    /// line was appended for the pager.
    WaitHeld {
        session: String,
        run: String,
        reason: String,
        cwd: Option<String>,
    },
    /// A driver's resume an earlier tick started exited non-zero (f68):
    /// read from the `.exit` file its detaching shell wrote.
    ResumeExited(Ended),
    /// A root session's resume exited non-zero (f68).
    RootResumeExited(Ended),
}

impl Action {
    /// The stderr line.
    pub fn line(&self) -> String {
        match self {
            Self::Freed { session, claims } => format!("freed {session}: {claims} claims"),
            Self::Skipped { session, why } => format!("skipped {session}: {why}"),
            Self::LockBusy { session } => format!(
                "lock busy: {session} marked ended; its claims go at the next locked write"
            ),
            Self::Failed { session, why, next } => format!("failed {session}: {why}; {next}"),
            Self::Resumed {
                session,
                slugs,
                pid,
                cwd,
            } => format!(
                "resumed {session} ({}): pid {pid} in {}",
                slugs.join(","),
                cwd.display()
            ),
            Self::Waiting { session, minutes } => {
                format!("waiting {session}: resumed {minutes} min ago")
            }
            Self::Busy { session } => {
                format!("busy {session}: another watch is deciding its resume")
            }
            Self::GaveUp { session } => format!(
                "gave up {session}: resumed {MAX_RESUMES} times in 24 h; resume it with: claude --resume {session}"
            ),
            Self::OptedOut { session } => format!("skipped {session}: no-resume"),
            Self::Paused { session } => format!("skipped {session}: paused"),
            Self::RootResumed { session, pid, cwd } => {
                format!("resumed root {session}: pid {pid} in {}", cwd.display())
            }
            Self::RootGaveUp { session, cwd } => {
                let resume = match cwd {
                    Some(cwd) => format!(
                        "cd {} && claude --resume {session}",
                        super::roots::shell_quote(&cwd.to_string_lossy())
                    ),
                    None => format!("claude --resume {session}"),
                };
                format!(
                    "gave up root {session}: resumed {} times; resume it with: {resume}",
                    ROOT_LADDER.len()
                )
            }
            Self::Relayed { session, run, cwd } => {
                format!("relayed {session}: fresh session {run} in {}", cwd.display())
            }
            Self::RelaySkipped { session } => {
                format!("skipped relay {session}: a drive line, the tick drives it")
            }
            Self::Handed { session, kind, run } => {
                format!("handed {session}: waiting ({kind}), model run {run}")
            }
            Self::WaitHeld {
                session,
                run,
                reason,
                cwd,
            } => format!(
                "held wait {session}: run {run} held: {reason}; once its process ends, resume it with: {}",
                super::roots::resume_command(session, cwd.as_deref())
            ),
            Self::ResumeExited(ended) => ended.line(""),
            Self::RootResumeExited(ended) => ended.line("root "),
        }
    }

    /// Whether the action goes to `actions.log` too: every one but
    /// `waiting`, `busy` and `paused`, which would add a line each tick.
    pub fn logged(&self) -> bool {
        !matches!(
            self,
            Self::Waiting { .. } | Self::Busy { .. } | Self::Paused { .. }
        )
    }

    /// Whether the action is a failure the command exits 1 on.
    pub fn failed(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }
}

/// `at` as a UTC second, `2026-12-14T09:30:00Z`: the time every watch-log
/// line and prompt prints; the Unix seconds when `at` is out of range.
pub fn utc_stamp(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0).map_or_else(
        || at.to_string(),
        |time| time.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    )
}

/// One `actions.log` line: `<ISO 8601 UTC> <slug> <text> tickets=<a,b>`,
/// a CR or LF inside the text written as `\r` or `\n`, so a line is one
/// line. The format is a published contract: follow-up f66 counts the
/// `freed` lines and the claims re-taken after them from this log, so a
/// change to it is a change to f66's reader (pinned by a golden test).
pub fn log_line(at: i64, slug: &str, action: &Action, tickets: &[String]) -> String {
    let when = utc_stamp(at);
    let escape = |text: &str| text.replace('\r', "\\r").replace('\n', "\\n");
    let tickets = if tickets.is_empty() {
        "-".to_string()
    } else {
        tickets.join(",")
    };
    format!(
        "{when} {} {} tickets={}\n",
        escape(slug),
        escape(&action.line()),
        escape(&tickets)
    )
}

/// Appends `lines` to the log, one `write` per line, the file opened for
/// appending and created owner-only.
pub fn append_log(path: &Path, lines: &[String]) -> io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    for line in lines {
        file.write_all(line.as_bytes())?;
    }
    Ok(())
}

/// Deletes the stamps and resume outputs last written more than
/// [`PRUNE_AFTER_SECS`] before `now`. Lock files and anything unreadable
/// are left alone.
pub fn prune(watch: &Path, now: i64) {
    // The job's stderr takes a `waiting` line a tick: start it over past 1 MiB.
    let err = watch.join("launchd.err");
    if std::fs::metadata(&err).is_ok_and(|meta| meta.len() > 1 << 20) {
        let _ = std::fs::write(&err, b""); // best effort: the next tick tries again
    }
    for dir in [
        watch.join("resumed"),
        resumes_dir(watch),
        root_resumes_dir(watch),
    ] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "lock") {
                continue;
            }
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|age| i64::try_from(age.as_secs()).ok())
                .is_some_and(|at| now - at > PRUNE_AFTER_SECS);
            if old && path.is_file() {
                let _ = std::fs::remove_file(&path); // pruning is best effort: the next tick tries again
            }
        }
    }
}

/// A resume an earlier tick started, now ended non-zero: its session, its
/// exit status, its stderr file and, once the CLI found it in the session's
/// transcript, its working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub session: String,
    pub code: i32,
    /// The resume's stderr file, `<stem>.err`.
    pub err: PathBuf,
    pub cwd: Option<PathBuf>,
}

impl Ended {
    /// The `failed` line; `whose` is `""` for a driver, `"root "` for a
    /// root session.
    fn line(&self, whose: &str) -> String {
        let Self {
            session,
            code,
            err,
            cwd,
        } = self;
        // `$?` is 128 + the signal's number for a killed process, and also
        // what a plain `exit 143` gives: a hint, not a fact.
        let how = match code {
            129..=192 => format!("exited {code} (likely signal {})", code - 128),
            _ => format!("exited {code}"),
        };
        let cwd = cwd.as_ref().map(|cwd| cwd.to_string_lossy());
        format!(
            "failed {whose}{session}: its resume {how} (see {}); resume it with: {}",
            err.display(),
            super::roots::resume_command(session, cwd.as_deref())
        )
    }
}

/// The ended resumes under `dir` that exited non-zero, each returned once
/// (f68). A `<session>-<secs>.exit` file holding a status is renamed
/// `.exit.read` first, and is returned only when this call's rename won:
/// a concurrent tick that took it first answers `NotFound`, so two ticks
/// return it once between them. An empty file (the shell is mid-write) is
/// left for the next tick; content that is not a number is renamed and
/// returned by no one; a stem that is not `<session>-<digits>` is not ours
/// and is left for [`prune`].
///
/// The rename comes before the caller's `actions.log` append, so a failed
/// append leaves the line on stderr alone (`launchd.err` under the job):
/// logged at most once, the trade for logging it once across two ticks.
pub fn ended_resumes(dir: &Path) -> Vec<Ended> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut ended = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "exit") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Some((session, secs)) = stem.rsplit_once('-') else {
            continue;
        };
        // The session goes into a printed command: a UUID or not ours.
        if !super::is_uuid(session) || secs.is_empty() || !secs.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        // Not `record::read_exit`: it answers `None` both for an empty file
        // (kept) and for one that is not a number (taken).
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        ended.extend(take(&path, session, &text));
    }
    ended.sort_by(|a, b| a.err.cmp(&b.err));
    ended
}

/// Takes the exit file at `path`, whose content was `text`, by renaming it
/// `.exit.read`: `None` when another tick took it first (the rename fails),
/// when the status is 0, or when `text` is not a number.
fn take(path: &Path, session: &str, text: &str) -> Option<Ended> {
    match std::fs::rename(path, path.with_extension("exit.read")) {
        Ok(()) => {}
        // Another tick took it.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            // Said each tick until it is fixed; the file stays for a retry.
            let dir = path.parent().unwrap_or(path);
            eprintln!(
                "relais: could not mark {} read: {error}; its failed line waits until {} is writable (check its owner and permissions)",
                path.display(),
                dir.display()
            );
            return None;
        }
    }
    let code = text.trim().parse::<i32>().ok().filter(|code| *code != 0)?;
    Some(Ended {
        session: session.to_string(),
        code,
        err: path.with_extension("err"),
        cwd: None,
    })
}

/// The prompt a resumed driver receives.
pub fn prompt(slugs: &[String], at: i64) -> String {
    let when = utc_stamp(at);
    let slugs = slugs.join(", ");
    format!(
        "relais watcher: this session drove {slugs} and its process was found dead at {when}; \
         it is resumed headless (claude -p). Resume the drive: for each programme run \
         relais programme launches <slug> --json and relais programme watch <slug> --json, \
         wait on the running ticket sessions with relais programme wait (exit 75 means it is still running: run its last stderr line, `rerun: ...`, again; call it with a Bash timeout of 600000 ms), then continue the \
         programme skill's Drive loop at step 0."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_stamp_is_the_watch_log_time() {
        assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(i64::MAX), i64::MAX.to_string());
    }

    const NOW: i64 = 1_800_000_000;

    fn stamp(first_at: i64, last_at: i64, count: u32) -> Stamp {
        Stamp {
            first_at,
            last_at,
            count,
            gave_up_at: None,
        }
    }

    #[test]
    fn a_driver_is_resumed_once_per_10_minutes_and_3_times_a_day() {
        assert_eq!(decide(None, NOW), Decision::Resume);
        let once = resumed(None, NOW);
        assert_eq!(once, stamp(NOW, NOW, 1));
        assert_eq!(
            decide(Some(&once), NOW + 9 * 60 + 59),
            Decision::Waiting { minutes: 9 }
        );
        assert_eq!(decide(Some(&once), NOW + 600), Decision::Resume);
        let third = stamp(NOW, NOW + 1200, 3);
        assert_eq!(
            decide(Some(&third), NOW + 1800),
            Decision::GaveUp { stamp: third }
        );
        let said = Stamp {
            gave_up_at: Some(NOW + 1800),
            ..third
        };
        assert_eq!(
            decide(Some(&said), NOW + 1860),
            Decision::GaveUp { stamp: said }
        );
        // A window over 24 h old starts again.
        let later = NOW + RESUME_WINDOW_SECS + 1;
        assert_eq!(decide(Some(&said), later), Decision::Resume);
        assert_eq!(resumed(Some(&said), later), stamp(later, later, 1));
        assert_eq!(resumed(Some(&once), NOW + 600), stamp(NOW, NOW + 600, 2));
    }

    #[test]
    fn a_root_session_is_resumed_at_once_then_after_1_and_5_minutes() {
        let ladder = &ROOT_LADDER;
        assert_eq!(decide_on(None, NOW, ladder), Decision::Resume);
        let once = resumed(None, NOW);
        assert_eq!(
            decide_on(Some(&once), NOW + 59, ladder),
            Decision::Waiting { minutes: 0 }
        );
        assert_eq!(decide_on(Some(&once), NOW + 60, ladder), Decision::Resume);
        let twice = resumed(Some(&once), NOW + 60);
        assert_eq!(
            decide_on(Some(&twice), NOW + 60 + 299, ladder),
            Decision::Waiting { minutes: 4 }
        );
        assert_eq!(decide_on(Some(&twice), NOW + 360, ladder), Decision::Resume);
        let thrice = resumed(Some(&twice), NOW + 360);
        assert_eq!(
            decide_on(Some(&thrice), NOW + 361, ladder),
            Decision::GaveUp { stamp: thrice }
        );
    }

    #[test]
    fn a_stamp_round_trips_and_a_broken_one_is_none() {
        let dir = greenlift_core::test_support::temp_dir("watch-stamp");
        let path = stamp_path(&dir, "s");
        write_stamp(&path, &stamp(1, 2, 3)).unwrap();
        assert_eq!(read_stamp(&path), Some(stamp(1, 2, 3)));
        std::fs::write(&path, "{").unwrap();
        assert_eq!(read_stamp(&path), None);
        assert_eq!(read_stamp(&dir.join("missing")), None);
    }

    #[test]
    fn a_log_line_is_one_line_with_its_slug_and_tickets() {
        let action = Action::Failed {
            session: "s".into(),
            why: "no\nsuch\rfile".into(),
            next: "resume it with: claude --resume s".into(),
        };
        let line = log_line(NOW, "demo", &action, &["t1".into(), "t2".into()]);
        assert_eq!(
            line,
            "2027-01-15T08:00:00Z demo failed s: no\\nsuch\\rfile; resume it with: claude --resume s tickets=t1,t2\n"
        );
        let freed = Action::Freed {
            session: "s".into(),
            claims: 2,
        };
        assert_eq!(
            log_line(NOW, "demo", &freed, &[]),
            "2027-01-15T08:00:00Z demo freed s: 2 claims tickets=-\n"
        );
        assert!(!Action::Waiting {
            session: "s".into(),
            minutes: 1
        }
        .logged());
        assert!(!Action::Busy {
            session: "s".into()
        }
        .logged());
        assert!(freed.logged());
        assert!(action.failed());
    }

    #[test]
    fn the_root_lines_are_one_line_each_and_none_is_a_freed_line() {
        let cases = [
            (
                Action::RootResumed {
                    session: "s".into(),
                    pid: 9,
                    cwd: "/w".into(),
                },
                "2027-01-15T08:00:00Z - resumed root s: pid 9 in /w tickets=-\n",
            ),
            (
                Action::RootGaveUp {
                    session: "s".into(),
                    cwd: Some("/w/my dir".into()),
                },
                "2027-01-15T08:00:00Z - gave up root s: resumed 3 times; resume it with: cd '/w/my dir' && claude --resume s tickets=-\n",
            ),
            (
                Action::Relayed {
                    session: "s".into(),
                    run: "r".into(),
                    cwd: "/w\nx".into(),
                },
                "2027-01-15T08:00:00Z - relayed s: fresh session r in /w\\nx tickets=-\n",
            ),
            (
                Action::RelaySkipped { session: "s".into() },
                "2027-01-15T08:00:00Z - skipped relay s: a drive line, the tick drives it tickets=-\n",
            ),
            (
                Action::Handed {
                    session: "s".into(),
                    kind: "permission_prompt".into(),
                    run: "r".into(),
                },
                "2027-01-15T08:00:00Z - handed s: waiting (permission_prompt), model run r tickets=-\n",
            ),
            (
                Action::WaitHeld {
                    session: "s".into(),
                    run: "r".into(),
                    reason: "needs a secret".into(),
                    cwd: Some("/w/my dir".into()),
                },
                "2027-01-15T08:00:00Z - held wait s: run r held: needs a secret; once its process ends, resume it with: cd '/w/my dir' && claude --resume s tickets=-\n",
            ),
        ];
        for (action, line) in cases {
            assert_eq!(log_line(NOW, "-", &action, &[]), line);
            assert!(action.logged());
            assert!(!action.failed());
            assert!(!action.line().starts_with("freed"));
        }
    }

    #[test]
    fn the_log_appends_and_pruning_spares_fresh_files_and_locks() {
        let dir = greenlift_core::test_support::temp_dir("watch-log");
        let log = log_path(&dir);
        append_log(&log, &["a\n".into()]).unwrap();
        append_log(&log, &["b\n".into(), "c\n".into()]).unwrap();
        append_log(&log, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "a\nb\nc\n");
        let fresh = stamp_path(&dir, "fresh");
        let old = stamp_path(&dir, "old");
        let lock = lock_path(&dir, "old");
        let output = resumes_dir(&dir).join("old-1.json");
        for path in [&fresh, &old, &lock, &output] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "{}").unwrap();
        }
        let now = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        )
        .unwrap();
        let long_ago = std::time::UNIX_EPOCH
            + std::time::Duration::from_secs(u64::try_from(now - PRUNE_AFTER_SECS - 60).unwrap());
        for path in [&old, &lock, &output] {
            std::fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(long_ago))
                .unwrap();
        }
        prune(&dir, now);
        assert!(fresh.exists());
        assert!(!old.exists());
        assert!(lock.exists(), "a lock file is never pruned");
        assert!(!output.exists());
    }

    const UUID: &str = "0d6c4a2e-1f3b-4c5d-8e9f-a0b1c2d3e4f5";
    const UUID2: &str = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d";

    #[test]
    fn an_ended_resume_is_read_once_and_only_a_non_zero_one_is_returned() {
        let dir = greenlift_core::test_support::temp_dir("watch-ended");
        let file = |name: &str, text: &str| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let failed = file(&format!("{UUID}-1.exit"), "1\n");
        let clean = file(&format!("{UUID2}-2.exit"), "0\n");
        let writing = file(&format!("{UUID2}-3.exit"), "");
        let junk = file(&format!("{UUID2}-4.exit"), "x\n");
        let not_ours = file("notes.exit", "1\n");
        let unsafe_name = file("a;b-5.exit", "1\n");
        let ended = ended_resumes(&dir);
        assert_eq!(
            ended,
            vec![Ended {
                session: UUID.into(),
                code: 1,
                err: dir.join(format!("{UUID}-1.err")),
                cwd: None,
            }]
        );
        for taken in [&failed, &clean, &junk] {
            assert!(!taken.exists(), "{}", taken.display());
            assert!(taken.with_extension("exit.read").exists());
        }
        assert!(writing.exists(), "an empty file is left for the next tick");
        assert!(not_ours.exists(), "a stem with no `-<digits>` is not ours");
        assert!(
            unsafe_name.exists(),
            "a session that is no UUID is not ours"
        );
        assert_eq!(ended_resumes(&dir), Vec::new(), "each is returned once");
        assert_eq!(ended_resumes(&dir.join("missing")), Vec::new());
    }

    #[test]
    fn a_file_another_tick_took_first_is_returned_by_no_one() {
        let dir = greenlift_core::test_support::temp_dir("watch-taken");
        let path = dir.join(format!("{UUID}-1.exit"));
        std::fs::write(&path, "2\n").unwrap();
        let first = take(&path, UUID, "2\n");
        assert_eq!(first.map(|ended| ended.code), Some(2));
        assert_eq!(take(&path, UUID, "2\n"), None, "the second rename fails");
    }

    #[test]
    fn a_failed_resume_line_names_its_err_file_and_its_resume() {
        let ended = |code, cwd: Option<&str>| Ended {
            session: UUID.into(),
            code,
            err: PathBuf::from(format!("/s/watch/resumes/{UUID}-1.err")),
            cwd: cwd.map(PathBuf::from),
        };
        let exited = |code, root, cwd| {
            if root {
                Action::RootResumeExited(ended(code, cwd))
            } else {
                Action::ResumeExited(ended(code, cwd))
            }
        };
        assert_eq!(
            log_line(NOW, "-", &exited(1, false, None), &[]),
            format!(
                "2027-01-15T08:00:00Z - failed {UUID}: its resume exited 1 \
                 (see /s/watch/resumes/{UUID}-1.err); resume it with: \
                 claude --resume {UUID} tickets=-\n"
            )
        );
        let killed = exited(143, true, Some("/w/my dir")).line();
        assert!(
            killed.starts_with(&format!(
                "failed root {UUID}: its resume exited 143 (likely signal 15) "
            )),
            "{killed}"
        );
        assert!(
            killed.ends_with(&format!("cd '/w/my dir' && claude --resume {UUID}")),
            "{killed}"
        );
        let action = exited(1, false, None);
        assert!(action.logged());
        assert!(!action.failed(), "the tick that reads it did not fail");
    }

    #[test]
    fn pruning_sweeps_the_root_resumes_too() {
        let dir = greenlift_core::test_support::temp_dir("watch-prune-roots");
        let output = root_resumes_dir(&dir).join("x-1.exit.read");
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        std::fs::write(&output, "1\n").unwrap();
        let now = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        )
        .unwrap();
        let long_ago = std::time::UNIX_EPOCH
            + std::time::Duration::from_secs(u64::try_from(now - PRUNE_AFTER_SECS - 60).unwrap());
        std::fs::File::options()
            .write(true)
            .open(&output)
            .and_then(|file| file.set_modified(long_ago))
            .unwrap();
        prune(&dir, now);
        assert!(!output.exists());
    }

    #[test]
    fn the_prompt_names_the_programmes_and_the_drive_loop() {
        let text = prompt(&["drive-only".into(), "demo".into()], NOW);
        assert!(text.contains("drove drive-only, demo"));
        assert!(text.contains("2027-01-15T08:00:00Z"));
        assert!(text.contains("Drive loop at step 0"));
        assert!(!text.contains('\n'));
    }
}
