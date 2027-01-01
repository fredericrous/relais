//! The drive pushes the branch of an ended ticket session (follow-ups f208).
//!
//! A session that dies, is killed, runs out of budget or ends with no report
//! cannot push for itself, and its commits then sit on one disk: no other
//! node can relaunch it and the worktree can never be removed. So the drive
//! runs `greengate land --detach --json` in the worktree, no pull request.
//!
//! This is the only remote-mutating step of the reap family; the gates in
//! `give_back` only read git. A failed push writes a marker holding the head
//! and the time (a wall counts as a failure), so the same head waits [`RETRY_SECS`] before the gate runs
//! again, and a new commit goes at once.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{base_of, busy_pids, git, inside, ReadFailure, Runner, PROBE_WALL};
use crate::programme::reap::give_back::worktree_of;

/// One push is bounded by this wall; the runner kills the process group.
pub const WALL: Duration = Duration::from_secs(5 * 60);
/// A failure's stored reason is cut to this many characters.
const REASON_MAX: usize = 2000;
/// A head whose push failed is tried again after this long.
pub const RETRY_SECS: i64 = 60 * 60;

/// What one ticket's push came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Pushed {
    /// Nothing to push, or not safe to: no worktree, nothing unpushed, a
    /// process inside, a git that cannot answer, a marker still fresh.
    Nothing,
    /// The branch is on origin at this head.
    Pushed { head: String },
    /// The gate refused or timed out; the worktree stays.
    Failed { head: String, reason: String },
    /// The gate exited 0 and a signal cut the read that proves the push:
    /// neither pushed nor failed, and a later pass checks.
    Unconfirmed,
}

/// Where a ticket's failure marker lives.
pub fn marker_path(marker_dir: &Path, slug: &str, id: &str) -> PathBuf {
    marker_dir.join(format!("{slug}.{id}"))
}

pub(crate) fn read_marker(marker_dir: &Path, slug: &str, id: &str) -> Option<(String, i64)> {
    let text = std::fs::read_to_string(marker_path(marker_dir, slug, id)).ok()?;
    let (head, at) = text.trim().split_once(' ')?;
    Some((head.to_string(), at.parse().ok()?))
}

/// Written to a temp file and renamed, so a crash leaves no torn marker.
/// The empty string when it landed, else a note for the failure's reason: a
/// marker that cannot be written loses the hour's wait, and the event says so.
pub(crate) fn write_marker(
    marker_dir: &Path,
    slug: &str,
    id: &str,
    head: &str,
    now: i64,
) -> String {
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(marker_dir)?;
        let tmp = marker_dir.join(format!(".{slug}.{id}.{}.tmp", std::process::id()));
        std::fs::write(&tmp, format!("{head} {now}\n"))?;
        std::fs::rename(&tmp, marker_path(marker_dir, slug, id))
    };
    match write() {
        Ok(()) => String::new(),
        Err(error) => format!(" (marker not written: {error})"),
    }
}

/// `text` with control characters (an escape sequence in a gate's output)
/// replaced by spaces, cut to `max` characters.
fn plain(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .take(max)
        .collect()
}

/// Removes a ticket's marker (a push went through, or the ticket was reaped).
pub fn clear_marker(marker_dir: &Path, slug: &str, id: &str) {
    let _ = std::fs::remove_file(marker_path(marker_dir, slug, id));
}

/// The first line of `text`, cut to `max` characters.
pub fn first_line(text: &str, max: usize) -> String {
    plain(text, usize::MAX)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .chars()
        .take(max)
        .collect()
}

/// Pushes the branch of `prog/<slug>/<id>` when its worktree holds commits
/// that are on neither the base nor `origin/prog/<slug>/<id>` (as last
/// fetched: a stale ref costs one idempotent push), and no process is inside
/// the worktree. A dirty tree still pushes its commits; its files are left.
pub fn push_ended(
    runner: &dyn Runner,
    repo_dir: &Path,
    slug: &str,
    id: &str,
    marker_dir: &Path,
    now: i64,
    wall: Duration,
) -> Pushed {
    let Some(wt) = worktree_of(runner, repo_dir, slug, id) else {
        return Pushed::Nothing;
    };
    let head = match git(runner, &wt.path, &["rev-parse", "HEAD"], PROBE_WALL) {
        Ok(out) if out.code == 0 => out.stdout.trim().to_string(),
        _ => return Pushed::Nothing,
    };
    let branch = format!("prog/{slug}/{id}");
    let remote = format!("refs/remotes/origin/{branch}");
    if let Ok(out) = git(
        runner,
        &wt.path,
        &["rev-parse", "--verify", "-q", &remote],
        PROBE_WALL,
    ) {
        if out.code == 0 && out.stdout.trim() == head {
            clear_marker(marker_dir, slug, id);
            return Pushed::Nothing;
        }
    }
    let base = base_of(runner, repo_dir);
    let ahead = git(
        runner,
        &wt.path,
        &["rev-list", "--count", &format!("{base}..HEAD")],
        PROBE_WALL,
    );
    match ahead {
        Ok(out) if out.code == 0 && out.stdout.trim() != "0" => {}
        _ => return Pushed::Nothing,
    }
    if let Some((marked, at)) = read_marker(marker_dir, slug, id) {
        if marked == head && now - at < RETRY_SECS {
            return Pushed::Nothing;
        }
    }
    match busy_pids(runner, &wt.path) {
        Ok(table) if inside(&table, &wt.path).is_none() => {}
        _ => return Pushed::Nothing,
    }
    land(runner, &wt.path, slug, id, &head, marker_dir, now, wall)
}

/// Runs the gate in `path` and settles the marker by what origin holds.
#[expect(clippy::too_many_arguments, reason = "one gate run, every input named")]
fn land(
    runner: &dyn Runner,
    path: &Path,
    slug: &str,
    id: &str,
    head: &str,
    marker_dir: &Path,
    now: i64,
    wall: Duration,
) -> Pushed {
    let branch = format!("prog/{slug}/{id}");
    let head = head.to_string();
    let ran = runner.run(
        "env",
        &[
            "GIT_TERMINAL_PROMPT=0",
            "greengate",
            "land",
            "--detach",
            "--json",
        ],
        path,
        wall,
    );
    match ran {
        Ok(out) if out.code == 0 => {
            // Exit 0 is not proof: the branch must read at HEAD on origin.
            let full = format!("refs/heads/{branch}");
            let listed = runner.read("git", &["ls-remote", "origin", &full], path, PROBE_WALL);
            let on_origin = match listed {
                Err(ReadFailure::Interrupted) => return Pushed::Unconfirmed,
                Ok(out) if out.code == 0 => {
                    out.stdout.split_whitespace().next().map(str::to_string)
                }
                Ok(_) | Err(ReadFailure::Failed(_) | ReadFailure::Unstarted(_)) => None,
            };
            if on_origin.as_deref() == Some(head.as_str()) {
                clear_marker(marker_dir, slug, id);
                Pushed::Pushed { head }
            } else {
                let noted = write_marker(marker_dir, slug, id, &head, now);
                Pushed::Failed {
                    head,
                    reason: format!(
                        "greengate land exited 0 but origin does not hold the head{noted}"
                    ),
                }
            }
        }
        Ok(out) => {
            let detail = if out.stderr.trim().is_empty() {
                out.stdout.trim()
            } else {
                out.stderr.trim()
            };
            let reason = format!(
                "greengate land exit {}: {}{}",
                out.code,
                plain(detail, REASON_MAX),
                write_marker(marker_dir, slug, id, &head, now)
            );
            Pushed::Failed { head, reason }
        }
        Err(cause) => {
            // A wall writes a marker too: one hung gate must not take every
            // pass's attempt from the tickets behind it.
            let noted = write_marker(marker_dir, slug, id, &head, now);
            Pushed::Failed {
                head,
                reason: format!("greengate land: {}{noted}", plain(&cause, REASON_MAX)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::reap::{Out, Real};
    use std::cell::Cell;
    use std::process::Command;

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// Real git; `env … greengate` pushes HEAD (or fails, or is a live pid).
    struct Gate {
        timeout: bool,
        exit: i32,
        busy: bool,
        calls: Cell<u32>,
    }

    impl Runner for Gate {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            cwd: &Path,
            wall: Duration,
        ) -> Result<Out, String> {
            let ok = |code: i32, stdout: &str, stderr: &str| {
                Ok(Out {
                    code,
                    stdout: stdout.into(),
                    stderr: stderr.into(),
                })
            };
            match program {
                "lsof" if self.busy => ok(0, &format!("p1\nn{}\n", cwd.display()), ""),
                "lsof" => ok(1, "", ""),
                "env" => {
                    self.calls.set(self.calls.get() + 1);
                    if self.timeout {
                        return Err("timed out after 300s".into());
                    }
                    if self.exit != 0 {
                        return ok(self.exit, "", "gate refused\nsecond line\n");
                    }
                    let branch = sh(cwd, &["rev-parse", "--abbrev-ref", "HEAD"]);
                    sh(
                        cwd,
                        &["push", "-q", "origin", &format!("HEAD:refs/heads/{branch}")],
                    );
                    ok(0, "{}", "")
                }
                _ => Real.run(program, args, cwd, wall),
            }
        }
    }

    struct World {
        _root: Box<dyn std::any::Any>,
        repo: PathBuf,
        origin: PathBuf,
        wt: PathBuf,
        markers: PathBuf,
    }

    fn world(name: &str) -> World {
        let held = greenlift_core::test_support::short_temp_dir(name);
        let root = held.to_path_buf();
        let origin = root.join("origin.git");
        let repo = root.join("repo");
        std::fs::create_dir_all(&origin).expect("origin");
        sh(&origin, &["init", "-q", "--bare", "-b", "main"]);
        std::fs::create_dir_all(&repo).expect("repo");
        sh(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "a\n").expect("a");
        sh(&repo, &["add", "a.txt"]);
        sh(&repo, &["commit", "-q", "-m", "a"]);
        sh(
            &repo,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        );
        sh(&repo, &["push", "-q", "origin", "main"]);
        sh(&repo, &["fetch", "-q", "origin"]);
        let wt = root.join("wt");
        sh(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "prog/p/f1",
                wt.to_str().expect("utf8"),
                "origin/main",
            ],
        );
        let markers = root.join("push-failed");
        World {
            _root: Box::new(held),
            repo,
            origin,
            wt,
            markers,
        }
    }

    fn commit(w: &World, file: &str) {
        std::fs::write(w.wt.join(file), "x\n").expect("write");
        sh(&w.wt, &["add", file]);
        sh(&w.wt, &["commit", "-q", "-m", file]);
    }

    fn run(w: &World, gate: &Gate, now: i64) -> Pushed {
        push_ended(gate, &w.repo, "p", "f1", &w.markers, now, WALL)
    }

    fn on_origin_missing(w: &World) -> bool {
        !Command::new("git")
            .args(["rev-parse", "--verify", "-q", "refs/heads/prog/p/f1"])
            .current_dir(&w.origin)
            .output()
            .expect("git runs")
            .status
            .success()
    }

    fn on_origin(w: &World) -> String {
        sh(
            &w.origin,
            &["rev-parse", "--verify", "-q", "refs/heads/prog/p/f1"],
        )
    }

    #[test]
    fn one_unpushed_commit_reads_on_origin_afterwards() {
        let w = world("f208-push");
        commit(&w, "b.txt");
        let gate = Gate {
            timeout: false,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        let head = sh(&w.wt, &["rev-parse", "HEAD"]);
        assert_eq!(run(&w, &gate, 100), Pushed::Pushed { head: head.clone() });
        assert_eq!(on_origin(&w), head);
        // Fetched: now on origin, nothing more to push.
        sh(&w.repo, &["fetch", "-q", "origin"]);
        assert_eq!(run(&w, &gate, 101), Pushed::Nothing);
        assert_eq!(gate.calls.get(), 1);
    }

    #[test]
    fn a_branch_with_no_commit_and_a_live_pid_push_nothing() {
        let w = world("f208-none");
        let gate = Gate {
            timeout: false,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        assert_eq!(run(&w, &gate, 100), Pushed::Nothing);
        commit(&w, "b.txt");
        let busy = Gate {
            timeout: false,
            exit: 0,
            busy: true,
            calls: Cell::new(0),
        };
        assert_eq!(run(&w, &busy, 100), Pushed::Nothing);
        assert_eq!(busy.calls.get() + gate.calls.get(), 0);
    }

    #[test]
    fn a_dirty_tree_still_pushes_its_commit_and_keeps_its_files() {
        let w = world("f208-dirty");
        commit(&w, "b.txt");
        std::fs::write(w.wt.join("c.txt"), "wip\n").expect("wip");
        let gate = Gate {
            timeout: false,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        assert!(matches!(run(&w, &gate, 100), Pushed::Pushed { .. }));
        assert!(w.wt.join("c.txt").exists());
    }

    #[test]
    fn a_failed_gate_holds_with_its_reason_and_waits_an_hour_for_the_same_head() {
        let w = world("f208-fail");
        commit(&w, "b.txt");
        let gate = Gate {
            timeout: false,
            exit: 3,
            busy: false,
            calls: Cell::new(0),
        };
        let Pushed::Failed { reason, .. } = run(&w, &gate, 1000) else {
            panic!("a refused gate fails");
        };
        assert!(reason.contains("gate refused"), "{reason}");
        assert_eq!(first_line("\n gate refused\nmore", 100), "gate refused");
        // The same head inside the hour: the gate does not run again.
        assert_eq!(run(&w, &gate, 1000 + RETRY_SECS - 1), Pushed::Nothing);
        assert_eq!(gate.calls.get(), 1);
        // After the hour it does.
        assert!(matches!(
            run(&w, &gate, 1000 + RETRY_SECS),
            Pushed::Failed { .. }
        ));
        assert_eq!(gate.calls.get(), 2);
        // A new commit goes at once, and a good push clears the marker.
        commit(&w, "d.txt");
        let good = Gate {
            timeout: false,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        assert!(matches!(run(&w, &good, 1001), Pushed::Pushed { .. }));
        assert!(!marker_path(&w.markers, "p", "f1").exists());
    }

    #[test]
    fn a_gate_that_overruns_its_wall_fails_and_does_not_take_every_pass() {
        let w = world("f208-wall");
        commit(&w, "b.txt");
        let gate = Gate {
            timeout: true,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        assert!(matches!(run(&w, &gate, 10), Pushed::Failed { .. }));
        assert!(on_origin_missing(&w));
        assert_eq!(run(&w, &gate, 11), Pushed::Nothing);
        assert_eq!(gate.calls.get(), 1);
    }

    #[test]
    fn exit_zero_without_the_head_on_origin_is_a_failure() {
        let w = world("f208-liar");
        commit(&w, "b.txt");
        let gate = Gate {
            timeout: false,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        gate.calls.set(0);
        struct Liar(Gate);
        impl Runner for Liar {
            fn run(&self, p: &str, a: &[&str], c: &Path, w: Duration) -> Result<Out, String> {
                if p == "env" {
                    return Ok(Out {
                        code: 0,
                        stdout: "{}".into(),
                        stderr: String::new(),
                    });
                }
                self.0.run(p, a, c, w)
            }
        }
        let liar = Liar(gate);
        let out = push_ended(&liar, &w.repo, "p", "f1", &w.markers, 1, WALL);
        assert!(matches!(out, Pushed::Failed { .. }), "{out:?}");
    }

    #[test]
    fn an_unreadable_marker_means_retry() {
        let w = world("f208-marker");
        commit(&w, "b.txt");
        std::fs::create_dir_all(&w.markers).expect("dir");
        std::fs::write(marker_path(&w.markers, "p", "f1"), "garbage").expect("marker");
        let gate = Gate {
            timeout: false,
            exit: 0,
            busy: false,
            calls: Cell::new(0),
        };
        assert!(matches!(run(&w, &gate, 5), Pushed::Pushed { .. }));
    }
}
