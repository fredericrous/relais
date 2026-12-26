//! The cargo commands running outside the slots: one bounded `ps` scan, and
//! the pure parse and count of what it lists.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long one scan may take before `ps` is killed: twice the slowest listing
/// measured at load 540 (1.95 s), since a loaded host is when the count
/// matters, and under the live viewer's 5 s between scans.
const SCAN_DEADLINE: Duration = Duration::from_secs(4);
const WAIT_STEP: Duration = Duration::from_millis(10);

/// One row of the process table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Process {
    pid: u32,
    ppid: u32,
    comm: String,
}

/// The rows of `ps -Ao pid=,ppid=,comm=`: two numbers, and the rest of the
/// line is the command, spaces included. A line of another shape is skipped.
pub(super) fn parse(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let (pid, rest) = line.trim_start().split_once(char::is_whitespace)?;
            let (ppid, comm) = rest.trim_start().split_once(char::is_whitespace)?;
            Some(Process {
                pid: pid.parse().ok()?,
                ppid: ppid.parse().ok()?,
                comm: comm.trim().to_string(),
            })
        })
        .collect()
}

fn is_cargo(comm: &str) -> bool {
    comm.rsplit('/').next() == Some("cargo")
}

/// The outermost `cargo` processes that no holder runs: none of their
/// ancestors is a `cargo`, and neither they nor an ancestor is a holder.
pub(crate) fn outside_cargo(table: &[Process], holder_pids: &[u32]) -> usize {
    let by_pid: HashMap<u32, &Process> = table.iter().map(|row| (row.pid, row)).collect();
    table
        .iter()
        .filter(|row| is_cargo(&row.comm) && !holder_pids.contains(&row.pid))
        .filter(|row| {
            // Each pid once: a reused one can close a cycle.
            let mut seen = HashSet::from([row.pid]);
            let mut parent = row.ppid;
            while seen.insert(parent) {
                if holder_pids.contains(&parent) {
                    return false;
                }
                let Some(above) = by_pid.get(&parent) else {
                    break;
                };
                if is_cargo(&above.comm) {
                    return false;
                }
                parent = above.ppid;
            }
            true
        })
        .count()
}

/// The host's process table, or `None` when `ps` fails or takes too long, and
/// off Unix.
pub(crate) fn scan() -> Option<Vec<Process>> {
    if !cfg!(unix) {
        return None;
    }
    let mut ps = Command::new("ps");
    ps.args(["-ww", "-Ao", "pid=,ppid=,comm="]);
    scan_with(ps, SCAN_DEADLINE)
}

/// Run `command` and parse what it lists, killing it past `deadline`. Its
/// output is drained while it runs, so a long list cannot fill the pipe and
/// stall it.
fn scan_with(mut command: Command, deadline: Duration) -> Option<Vec<Process>> {
    let until = Instant::now() + deadline;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = stdout.read_to_end(&mut bytes).map(|_| bytes);
        let _ = sender.send(read); // the scan gave up: nobody left to tell
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(WAIT_STEP),
            Ok(None) | Err(_) => {
                let _ = child.kill(); // it may have just exited
                let _ = child.wait(); // reap; the scan has failed either way
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let bytes = receiver
        .recv_timeout(until.saturating_duration_since(Instant::now()))
        .ok()?
        .ok()?;
    Some(parse(&String::from_utf8_lossy(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(text: &str, holders: &[u32]) -> usize {
        outside_cargo(&parse(text), holders)
    }

    #[test]
    fn a_nested_cargo_counts_once() {
        let text = "  10     1 /bin/zsh\n  11    10 /x/bin/cargo\n  12    11 rustc\n  13    12 cargo\n  14     1 cargo-nextest\n";
        assert_eq!(count(text, &[]), 1);
    }

    #[test]
    fn a_cargo_under_a_holder_is_inside() {
        let text = "20 1 greenlift\n21 20 sh\n22 21 cargo\n23 1 cargo\n";
        assert_eq!(count(text, &[20]), 1);
        assert_eq!(count(text, &[]), 2);
    }

    #[test]
    fn an_orphan_parent_ends_the_walk() {
        assert_eq!(count("30 999 cargo\n", &[]), 1);
    }

    #[test]
    fn a_comm_with_spaces_is_kept_whole() {
        let table =
            parse(" 40  1 /Applications/My App.app/Contents/MacOS/My App\n41 1 /a b/cargo\n");
        assert_eq!(
            table[0].comm,
            "/Applications/My App.app/Contents/MacOS/My App"
        );
        assert_eq!(outside_cargo(&table, &[]), 1);
    }

    #[test]
    fn a_parent_cycle_is_walked_once() {
        assert_eq!(count("50 51 sh\n51 50 sh\n52 50 cargo\n", &[]), 1);
        assert_eq!(count("60 60 cargo\n", &[]), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_hanging_scan_is_killed_at_the_deadline() {
        let mut hanging = Command::new("sleep");
        hanging.arg("60");
        let began = Instant::now();
        assert_eq!(scan_with(hanging, Duration::from_millis(50)), None);
        assert!(began.elapsed() < Duration::from_secs(30));
    }

    #[cfg(unix)]
    #[test]
    fn a_non_zero_exit_is_a_failure_and_a_listing_is_parsed() {
        let shell = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            scan_with(command, Duration::from_secs(20))
        };
        assert_eq!(shell("echo '1 0 cargo'; exit 1"), None);
        assert_eq!(
            shell("echo '1 0 cargo'").map(|table| outside_cargo(&table, &[])),
            Some(1)
        );
    }
}
