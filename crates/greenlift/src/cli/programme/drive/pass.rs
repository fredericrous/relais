//! The pass's shared helpers and the `pass` entry.

use super::super::drift;
use super::super::holders::escaped;
use super::{alive, run_seen, Ran};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::drive::{self, Decision, Entry, PastRun, Store};
use greenlift_programme::programme::load::{RefHead, Source};
use greenlift_programme::programme::model::{MapDoc, MapStatus, Status};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn command(parts: &[&str], tail: &[&str]) -> Vec<String> {
    parts
        .iter()
        .chain(tail)
        .map(|part| (*part).to_string())
        .collect()
}

/// `text` as stderr lines under `head`. An error can span lines, as git's
/// stderr or a path does. Blank lines are dropped, and a bare carriage return
/// ends a line, or a terminal would write over the head.
fn under(head: &str, text: &str) -> Vec<String> {
    let head = escaped(head);
    text.split(['\n', '\r'])
        .filter(|line| !line.trim().is_empty())
        .map(|line| format!("{head}{}", escaped(line)))
        .collect()
}

/// The stderr lines of the drive for `text`.
pub(in crate::cli::programme) fn drive_lines(text: &str) -> Vec<String> {
    under("greenlift: ", text)
}

/// The stderr lines of a warning of the drive.
pub(super) fn drive_warning_lines(text: &str) -> Vec<String> {
    under("greenlift: warning: ", text)
}

/// The stderr lines of the pass over map `slug` for `text`.
pub(super) fn map_lines(slug: &str, text: &str) -> Vec<String> {
    under(&format!("greenlift: {slug}: "), text)
}

/// The stderr lines of a warning of the pass over map `slug`.
pub(super) fn map_warning_lines(slug: &str, text: &str) -> Vec<String> {
    under(&format!("greenlift: {slug}: warning: "), text)
}

/// Prints `lines`, each already headed, on stderr.
pub(super) fn tell(lines: &[String]) {
    for line in lines {
        crate::cli::ctx::say(line);
    }
}

pub(in crate::cli::programme) fn tell_drive(text: &str) {
    tell(&drive_lines(text));
}

pub(super) fn tell_map(slug: &str, text: &str) {
    tell(&map_lines(slug, text));
}

/// Prints a warning of the drive.
pub(in crate::cli::programme) fn tell_warning(text: &str) {
    tell(&drive_warning_lines(text));
}

/// The stderr lines of a text built elsewhere: one that opens with the drive's
/// head, or its warning head, carries it on every line, once, also where later
/// lines already had it; any other is one line, its control characters escaped.
fn headed_lines(text: &str) -> Vec<String> {
    for head in ["greenlift: warning: ", "greenlift: "] {
        if text.starts_with(head) {
            let bare: Vec<&str> = text
                .split(['\n', '\r'])
                .map(|line| line.strip_prefix(head).unwrap_or(line))
                .collect();
            return under(head, &bare.join("\n"));
        }
    }
    vec![escaped(text)]
}

/// Prints a text built elsewhere, see `headed_lines`.
pub(in crate::cli::programme) fn tell_headed(text: &str) {
    tell(&headed_lines(text));
}

/// Whether a retry of a dead-network run is free or counts as an attempt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RetryCost {
    Free,
    Counted,
}

/// The attempt count, earlier runs and free network retries a run of the
/// event's key starts with, given the last run recorded for it.
pub(super) fn next_attempt(
    previous: Option<&Entry>,
    decision: Decision,
    cost: RetryCost,
) -> (u32, Vec<PastRun>, u32) {
    match (previous, decision) {
        (None, _) => (1, Vec::new(), 0),
        (Some(entry), Decision::Retry) => {
            let mut earlier = entry.earlier.clone();
            earlier.push(PastRun {
                session: entry.session.clone(),
                started_at: entry.started_at,
                network: cost == RetryCost::Free,
            });
            if cost == RetryCost::Free {
                (entry.attempts, earlier, entry.network_retries + 1)
            } else {
                (entry.attempts + 1, earlier, entry.network_retries)
            }
        }
        (Some(entry), Decision::Rerun) => {
            let mut earlier = entry.earlier.clone();
            earlier.push(PastRun {
                session: entry.session.clone(),
                started_at: entry.started_at,
                network: false,
            });
            (1, earlier, 0)
        }
        (Some(entry), Decision::Run | Decision::Skip) => {
            (entry.attempts, entry.earlier.clone(), entry.network_retries)
        }
    }
}

/// What a command that did not exit 0 said first.
pub(super) fn first_line(ran: &std::io::Result<Ran>) -> String {
    match ran {
        Ok(ran) => ran.stderr.lines().next().map_or_else(
            || format!("exit {} with no message", ran.code),
            str::to_string,
        ),
        Err(error) => error.to_string(),
    }
}

/// Why a pass starts nothing on this map, in the order the checks run: not
/// approved or standing, paused, or local work in the checkout.
pub(super) fn skip_reason(
    map: &MapDoc,
    paused: Option<&greenlift_programme::programme::pause::Held>,
    source: &Source,
    slug: &str,
) -> Option<String> {
    if !matches!(
        map.status(),
        Some(MapStatus::Approved | MapStatus::Standing)
    ) {
        return Some(format!(
            "map is {} (the tick drives approved or standing maps; a hand drive runs the rest)",
            map.status_label()
        ));
    }
    if let Some(held) = paused {
        return Some(format!("paused: {}", held.line()));
    }
    if matches!(source, Source::WorkingTree) {
        return Some(format!(
            "local programme work in the checkout of {slug}: land or push it"
        ));
    }
    None
}

/// A map holding more than twice its `charter_tickets` ticket files.
pub(super) struct Tripwire {
    tickets: usize,
    charter: u32,
}

impl Tripwire {
    /// `None` when the map has no charter or is within it. The count takes
    /// every ticket file, closed ones included.
    pub(super) fn of(map: &MapDoc, tickets: usize) -> Option<Self> {
        let charter = map.charter_tickets?;
        let count = u64::try_from(tickets).unwrap_or(u64::MAX);
        (count > 2 * u64::from(charter)).then_some(Self { tickets, charter })
    }

    pub(super) fn line(&self) -> String {
        format!(
            "scope tripwire: {} tickets > 2 x charter_tickets {}; raise it or pause",
            self.tickets, self.charter
        )
    }
}

/// Appends `scope_tripwire` to `events.jsonl` once per `(tickets,
/// charter_tickets)` pair, or drops the marker when the map is back under
/// its charter. The event goes first, then the marker (temp file and
/// rename): a crash between them repeats one event and loses none, and an
/// unreadable marker counts as unseen.
pub(super) fn note_tripwire(
    state_dir: &Path,
    own_dir: &Path,
    slug: &str,
    tripwire: Option<&Tripwire>,
) -> std::io::Result<()> {
    let marker = own_dir.join("scope_tripwire");
    let Some(Tripwire { tickets, charter }) = tripwire else {
        return match std::fs::remove_file(&marker) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let key = format!("{tickets} {charter}");
    if std::fs::read_to_string(&marker).is_ok_and(|seen| seen.trim() == key) {
        return Ok(());
    }
    let line = json!({
        "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
        "kind": "scope_tripwire",
        "programme": slug,
        "tickets": tickets,
        "charter_tickets": charter,
    });
    greenlift_programme::programme::orchestrator::append_json(state_dir, &line)?;
    std::fs::create_dir_all(own_dir)?;
    let temp = own_dir.join("scope_tripwire.tmp");
    std::fs::write(&temp, format!("{key}\n"))?;
    std::fs::rename(&temp, &marker)
}

/// The drift read of a pass skipped for a pause, under the pass's lock; a
/// busy lock leaves it to the next pass.
pub(super) fn read_drift_while_paused(
    state_dir: &Path,
    repo_key: &str,
    slug: &str,
    doc: &MapDoc,
    held: &greenlift_programme::programme::pause::Held,
) {
    let map = drift::MapState {
        slug,
        anchored: doc.goal_anchor.is_some(),
        until: Some(&held.until),
    };
    let say = |what: &str, path: &Path, error: std::io::Error| {
        tell_map(
            slug,
            &format!("could not {what} {}: {error}", path.display()),
        );
    };
    let own_dir = drive::programme_dir(state_dir, repo_key, slug);
    // A map never driven has no state yet, so no fold answer to read.
    if !own_dir.exists() {
        return;
    }
    let lock_path = drive::lock_path(state_dir, repo_key, slug);
    // A busy lock is another pass, which reads the answers itself.
    let _lock = match LockFile::try_acquire_private(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return,
        Err(error) => return say("lock", &lock_path, error),
    };
    let store_path = own_dir.join("events.json");
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => return say("read", &store_path, error),
    };
    let read = drift::read(
        &mut store,
        &own_dir.join("runs"),
        map,
        &alive,
        &drift::Events(state_dir),
    );
    for line in read.lines.iter().chain(&read.warnings) {
        tell_map(slug, line);
    }
    if read.changed {
        if let Err(error) = store.write(&store_path) {
            say("write", &store_path, error);
        }
    }
}

/// The branch heads of the open tickets nothing holds (f106): the ones that
/// may be stranded (t46). A `held_on` ticket whose every cause reads closed
/// is in `released`. A head whose stranded event is being judged again
/// stays, held or not (f221).
pub(super) fn parked_heads(
    heads: Vec<RefHead>,
    tickets: &BTreeMap<String, greenlift_programme::programme::model::Ticket>,
    judged_again: &BTreeSet<String>,
    released: &BTreeSet<String>,
) -> Vec<RefHead> {
    heads
        .into_iter()
        .filter(|head| {
            let key = drive::stranded_key(&head.ticket, &head.tip);
            tickets.get(&head.ticket).is_some_and(|ticket| {
                is_open(ticket) && (!still_held(ticket, released) || judged_again.contains(&key))
            })
        })
        .collect()
}

fn is_open(ticket: &greenlift_programme::programme::model::Ticket) -> bool {
    ticket.status == Status::Open
}

/// Whether the ticket holds itself: a `held:` line under its `## Handoff`,
/// or a `held_on` entry, unless every such entry reads closed (`released`).
fn still_held(
    ticket: &greenlift_programme::programme::model::Ticket,
    released: &BTreeSet<String>,
) -> bool {
    ticket.has_hold() && !released.contains(&ticket.id)
}

/// The ids whose branches the pass judges (t53): those of the tickets
/// [`parked_heads`] can keep a head of.
pub(super) fn parkable_ids(
    tickets: &BTreeMap<String, greenlift_programme::programme::model::Ticket>,
    judged_again: &BTreeSet<String>,
    released: &BTreeSet<String>,
) -> BTreeSet<String> {
    tickets
        .iter()
        .filter(|(id, ticket)| {
            let any_head = drive::stranded_key(id, "");
            is_open(ticket)
                && (!still_held(ticket, released)
                    || judged_again.iter().any(|key| key.starts_with(&any_head)))
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// The heads that may be stranded (t46), and the stranded keys on record that
/// a failed branch listing must not let `settle` prune: the next good pass
/// would make a second event for the same head. A listing that fails parks
/// nothing and says so on stderr; the pass goes on.
pub(super) fn read_parked(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    loaded: &greenlift_programme::programme::load::Programme,
    events: &Store,
    runs_dir: &Path,
) -> (Vec<RefHead>, BTreeSet<String>) {
    let judged_again = events.stranded_judged_again(&|entry| run_seen(entry, runs_dir));
    let released = loaded.released_holds(gate);
    match loaded.branch_heads(
        gate,
        &parkable_ids(&loaded.tickets, &judged_again, &released),
    ) {
        Ok(heads) => (
            parked_heads(heads, &loaded.tickets, &judged_again, &released),
            BTreeSet::new(),
        ),
        Err(error) => {
            // A cut fails the whole pass, which says it once; a signal skips it.
            if !gate.was_cut() && !error.is_interrupted() {
                tell_map(
                    slug,
                    &format!(
                        "could not read the branches: {error}; stranded tickets skipped this pass"
                    ),
                );
            }
            let kept = events
                .events
                .keys()
                .filter(|key| key.starts_with(drive::STRANDED_PREFIX))
                .cloned()
                .collect();
            (Vec::new(), kept)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn control_characters_of_a_body_are_escaped_in_every_line() {
        let body = "p\u{1b}[2J\nq\tr\rs";
        let shown = [r"p\u{1b}[2J", r"q\tr", "s"];
        for (head, lines) in [
            ("greenlift: ", super::drive_lines(body)),
            ("greenlift: warning: ", super::drive_warning_lines(body)),
            ("greenlift: m: ", super::map_lines("m", body)),
            (
                "greenlift: m: warning: ",
                super::map_warning_lines("m", body),
            ),
            (
                "greenlift: ",
                super::headed_lines(&format!("greenlift: {body}")),
            ),
        ] {
            assert_eq!(lines, shown.map(|l| format!("{head}{l}")), "{head}");
        }
        assert_eq!(super::headed_lines("a\u{1b}b\tc"), [r"a\u{1b}b\tc"]);
        assert_eq!(super::headed_lines("a\nb"), [r"a\nb"]);
        assert_eq!(
            super::map_lines("a\u{1b}b", "x"),
            [r"greenlift: a\u{1b}b: x"]
        );
    }

    #[test]
    fn a_line_that_already_has_the_head_does_not_get_it_twice() {
        assert_eq!(
            super::headed_lines("greenlift: warning: a\ngreenlift: warning: b\nc"),
            [
                "greenlift: warning: a",
                "greenlift: warning: b",
                "greenlift: warning: c"
            ]
        );
        assert_eq!(
            super::headed_lines("greenlift: a\ngreenlift: b"),
            ["greenlift: a", "greenlift: b"]
        );
    }

    #[test]
    fn a_text_built_elsewhere_keeps_its_head_on_every_line() {
        assert_eq!(
            super::headed_lines("greenlift: warning: a\nb"),
            ["greenlift: warning: a", "greenlift: warning: b"]
        );
        assert_eq!(super::headed_lines("plain"), ["plain"]);
        let skipped = ["x".into(), "y".into()];
        let summary = greenlift_programme::programme::gitgate::skipped_summary(&skipped, Some(256));
        let lines = super::headed_lines(&summary);
        assert!(lines.len() > 1, "{lines:?}");
        for line in &lines {
            assert_eq!(line.matches("greenlift: ").count(), 1, "{lines:?}");
        }
    }

    #[test]
    fn every_line_of_a_warning_carries_the_head() {
        assert_eq!(
            super::under("greenlift: p: warning: ", "a\r\nb\rc"),
            [
                "greenlift: p: warning: a",
                "greenlift: p: warning: b",
                "greenlift: p: warning: c"
            ]
        );
    }
}
