//! Killing every process of a session (t69). A probe starts each git in a
//! process group of its own, so the group kill at its wall misses them; they
//! stay in the probe's session, which this scans and kills.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// How long a process asked to end gets before it is killed: a git removes
/// its lock files on SIGTERM, and leaves them behind on SIGKILL; a SIGTERM
/// or SIGINT during its ref writes can leave a 0-byte lock.
const END_GRACE: Duration = Duration::from_millis(500);

/// How long the scan may go on, the grace included, before what is left is
/// reported.
const SCAN_BUDGET: Duration = Duration::from_secs(2);

/// How long the killed get to end before the next scan.
const RESCAN_PAUSE: Duration = Duration::from_millis(10);

/// How many pids a report of leftovers names before `and N more`.
const NAMED_PIDS: usize = 5;

/// Ends every process of the session `leader` leads, except the leader: each
/// one found within [`END_GRACE`] of the start is asked once, and whatever is
/// there after it is killed. The caller has not reaped the leader yet, so its
/// pid, which names the session, cannot be recycled meanwhile. `None` when
/// nothing is left; else what to report.
pub(super) fn kill_session(leader: u32) -> Option<String> {
    end_session(leader, END_GRACE, SCAN_BUDGET)
}

/// [`kill_session`] with its two times: the scan is repeated until none is
/// left, for at most `budget`, the `grace` before the kill included.
fn end_session(leader: u32, grace: Duration, budget: Duration) -> Option<String> {
    let started = Instant::now();
    let mut asked = BTreeSet::new();
    loop {
        let left = match members(leader) {
            Ok(left) => left,
            Err(e) => return Some(format!("the session's processes could not be listed: {e}")),
        };
        if left.is_empty() {
            return None;
        }
        if started.elapsed() >= budget {
            return Some(leftover_detail(&left));
        }
        let in_grace = started.elapsed() < grace;
        for &pid in &left {
            if !in_grace {
                let _ = super::kill(pid); // the next scan says whether it is left
            } else if asked.insert(pid) {
                let _ = super::terminate(pid); // the next scan says whether it is left
            }
        }
        std::thread::sleep(RESCAN_PAUSE);
    }
}

/// The live processes of `leader`'s session, without the leader itself. A
/// zombie runs nothing and is not one: macOS answers its `getsid` with
/// `ESRCH`, Linux names its state in `/proc`.
fn members(leader: u32) -> std::io::Result<Vec<u32>> {
    let session = libc::pid_t::try_from(leader).map_err(std::io::Error::other)?;
    Ok(all_pids()?
        .into_iter()
        .filter(|&pid| pid != leader && session_of(pid) == Some(session) && !is_zombie(pid))
        .collect())
}

fn session_of(pid: u32) -> Option<libc::pid_t> {
    let pid = libc::pid_t::try_from(pid).ok().filter(|&pid| pid > 0)?;
    // SAFETY: getsid reads one process's session id and touches no memory.
    let session = unsafe { libc::getsid(pid) };
    (session != -1).then_some(session)
}

#[cfg(target_os = "linux")]
fn all_pids() -> std::io::Result<Vec<u32>> {
    let mut pids = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        if let Some(pid) = entry?.file_name().to_str().and_then(|n| n.parse().ok()) {
            pids.push(pid);
        }
    }
    Ok(pids)
}

#[cfg(target_os = "macos")]
fn all_pids() -> std::io::Result<Vec<u32>> {
    // Room for the processes that start between the count and the listing.
    const SPARE: usize = 64;
    // SAFETY: a null buffer asks for the count alone.
    let mut room = pid_count(unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) })? + SPARE;
    loop {
        let mut pids: Vec<libc::pid_t> = vec![0; room];
        let bytes = libc::c_int::try_from(std::mem::size_of_val(pids.as_slice()))
            .map_err(std::io::Error::other)?;
        // SAFETY: `pids` is `bytes` writable bytes, and the kernel writes no more.
        let listed = pid_count(unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) })?;
        if listed < room {
            pids.truncate(listed);
            return Ok(pids
                .into_iter()
                .filter_map(|pid| u32::try_from(pid).ok())
                .collect());
        }
        // A full buffer may be a list cut short.
        room *= 2;
    }
}

/// What `proc_listallpids` answered: it reports a failure as 0 or less, and
/// this process is always there to be counted.
#[cfg(target_os = "macos")]
fn pid_count(answer: libc::c_int) -> std::io::Result<usize> {
    usize::try_from(answer)
        .ok()
        .filter(|&count| count > 0)
        .ok_or_else(std::io::Error::last_os_error)
}

#[cfg(target_os = "linux")]
fn is_zombie(pid: u32) -> bool {
    // `pid (name) state ...`: the name may itself hold spaces and brackets.
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with(['Z', 'X']))
    })
}

#[cfg(target_os = "macos")]
fn is_zombie(_pid: u32) -> bool {
    false // `getsid` already answered `ESRCH` for it
}

/// The one line that names what the kill left running.
fn leftover_detail(pids: &[u32]) -> String {
    let named: Vec<String> = pids.iter().take(NAMED_PIDS).map(u32::to_string).collect();
    let more = match pids.len().saturating_sub(NAMED_PIDS) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!(
        "still running after the kill: pid {}{more}",
        named.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_name_five_pids_then_count_the_rest() {
        assert_eq!(
            leftover_detail(&[2, 3, 4, 5, 6]),
            "still running after the kill: pid 2, 3, 4, 5, 6"
        );
        assert_eq!(
            leftover_detail(&[2, 3, 4, 5, 6, 7, 8]),
            "still running after the kill: pid 2, 3, 4, 5, 6 and 2 more"
        );
    }

    /// A session whose leader is the perl program `script`, and the pid the
    /// leader prints once that child is ready.
    fn session_with_a_child(script: &str) -> (std::process::Child, u32) {
        let mut command = std::process::Command::new("perl");
        command.args(["-e", script]);
        command.stdout(std::process::Stdio::piped());
        let mut leader = crate::procs::own_session(command).spawn().expect("spawns");
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(leader.stdout.take().expect("piped")),
            &mut line,
        )
        .expect("the child's pid");
        (leader, line.trim().parse().expect("a pid"))
    }

    fn end(mut leader: std::process::Child) {
        let _ = leader.kill(); // ends the fixture
        let _ = leader.wait(); // reaping only
    }

    #[test]
    fn neither_the_leader_nor_a_zombie_is_left() {
        // Perl reaps no child it does not wait for.
        let (leader, zombie) = session_with_a_child(
            "$| = 1; my $pid = fork; exit 0 unless $pid; print \"$pid\\n\"; sleep 600",
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut left = members(leader.id());
        while left.as_ref().is_ok_and(|left| !left.is_empty()) && Instant::now() < deadline {
            std::thread::sleep(RESCAN_PAUSE);
            left = members(leader.id());
        }
        let unreaped = crate::procs::alive(zombie);
        end(leader);
        assert_eq!(left.expect("listed"), Vec::<u32>::new());
        assert!(unreaped, "the child was a zombie, not gone");
    }

    #[test]
    fn a_process_gets_to_clean_up_before_it_is_killed() {
        let dir = crate::test_support::short_temp_dir("t69-lock");
        let lock = dir.join("index.lock");
        std::fs::write(&lock, "").expect("written");
        // The child prints its own pid once its handler is set, as a git
        // that holds a lock file has one.
        let (leader, _) = session_with_a_child(&format!(
            "$| = 1; if (!fork) {{ setpgrp(0, 0); $SIG{{TERM}} = sub {{ unlink '{}'; exit }}; \
             print \"$$\\n\"; sleep 600 }} sleep 600",
            lock.display()
        ));
        // A grace no loaded machine uses up: only the order is under test.
        let long = Duration::from_secs(60);
        let left = end_session(leader.id(), long, long);
        end(leader);
        assert_eq!(left, None);
        assert!(!lock.exists(), "it was killed before it could clean up");
    }

    #[test]
    fn a_process_that_ignores_the_request_is_killed() {
        let (leader, child) = session_with_a_child(
            "$| = 1; if (!fork) { setpgrp(0, 0); $SIG{TERM} = 'IGNORE'; \
             print \"$$\\n\"; sleep 600 } sleep 600",
        );
        let left = end_session(
            leader.id(),
            Duration::from_millis(100),
            Duration::from_secs(60),
        );
        let still_there = members(leader.id()).expect("listed").contains(&child);
        end(leader);
        assert_eq!(left, None);
        assert!(!still_there);
    }
}
