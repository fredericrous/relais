//! The fold's drift line (f116, from f73 point 3): a pass reads each ended
//! fold run's answer once for its `drift:` line. A `contradicts` is appended
//! to `orchestrator/events.jsonl` as `drift_contradicts`, so the notifier
//! pages; when the map has no `pause` yet (the fold's PR did not land it),
//! the run's entry holds the drive until a pass sees a pause.
//! A fold briefed with the leftovers rule also owes a `left:` line; without
//! one, `left_missing` is appended.

use std::path::Path;

use greenlift_programme::programme::drive::{self, Drift, Entry, EventKind, Left, RunState, Store};
use greenlift_programme::programme::launch::{self as session, record};
use serde_json::{json, Value};

/// What one read of the store did.
#[derive(Debug, Default)]
pub(super) struct Read {
    /// The store changed and must be written.
    pub changed: bool,
    /// The lines the pass prints on stderr.
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

/// Where the drift events go: the orchestrator's events file in production,
/// a recorder in a test.
pub(super) trait Sink {
    fn append(&self, line: &Value) -> std::io::Result<()>;
}

/// `orchestrator/events.jsonl` under the state directory.
pub(super) struct Events<'a>(pub &'a Path);

impl Sink for Events<'_> {
    fn append(&self, line: &Value) -> std::io::Result<()> {
        greenlift_programme::programme::orchestrator::append_json(self.0, line)
    }
}

/// The map's state as a read needs it.
#[derive(Debug, Clone, Copy)]
pub(super) struct MapState<'a> {
    pub slug: &'a str,
    /// The map has a `## Goal anchor`: a fold answer without a drift line
    /// is recorded as `drift_missing`.
    pub anchored: bool,
    /// The `until` of the map's pause, while one holds it.
    pub until: Option<&'a str>,
}

/// Reads each ended, cleanly finished fold run's answer once, appends its
/// events, and, while the map is paused, clears every drift hold. An event
/// is appended before `drift_said` is set: a failed append is tried again
/// next pass, and a kill between the two duplicates a line the page identity
/// absorbs.
pub(super) fn read(
    store: &mut Store,
    runs_dir: &Path,
    map: MapState<'_>,
    alive: &dyn Fn(&Entry) -> bool,
    sink: &dyn Sink,
) -> Read {
    let mut read = Read::default();
    for entry in store.events.values_mut() {
        if entry.kind != EventKind::Done
            || entry.state != RunState::Started
            || entry.drift_said
            || alive(entry)
        {
            continue;
        }
        let Some(answer) = clean_answer(runs_dir, &entry.session) else {
            continue;
        };
        let ticket = ticket_of(entry).to_string();
        // The line a retry must not repeat (the contradicts hold) goes last: a
        // failed append earlier in the list repeats only recorded lines, which
        // the digest can then show twice.
        let mut findings = Vec::new();
        if entry.left_checked && !waits(&answer) {
            match drive::parse_left(&answer) {
                None | Some(Left::Unread) => findings.push(Finding::LeftMissing),
                Some(Left::Filed { hitl, .. }) => {
                    findings.extend(hitl.into_iter().map(Finding::LeftHitl));
                }
                Some(Left::Clear) => {}
            }
        }
        match drive::parse_drift(&answer) {
            Some((Drift::Contradicts, why)) => findings.push(Finding::Contradicts(why)),
            Some(_) => {}
            None if map.anchored => findings.push(Finding::Missing),
            None => {}
        }
        let mut appended = true;
        for finding in &findings {
            if let Err(error) = sink.append(&finding.event(map, &ticket, &entry.session)) {
                read.warnings
                    .push(format!("could not append {}: {error}", finding.kind()));
                appended = false;
                break;
            }
            if let Finding::Contradicts(why) = finding {
                read.lines.push(contradicts_line(map, &ticket, why));
                entry.drift_hold = map.until.is_none();
            }
        }
        if !appended {
            continue;
        }
        entry.drift_said = true;
        read.changed = true;
    }
    if map.until.is_some() {
        for entry in store.events.values_mut().filter(|entry| entry.drift_hold) {
            entry.drift_hold = false;
            read.changed = true;
        }
    }
    read
}

/// What a fold answer's drift line asks the pass to record.
enum Finding {
    /// `contradicts`, with its line.
    Contradicts(String),
    /// An anchored map's fold wrote no drift line.
    Missing,
    /// A fold briefed with the leftovers rule wrote no readable `left:` line.
    LeftMissing,
    /// A hitl ticket the fold filed, with its id: a step only the person can run.
    LeftHitl(String),
}

impl Finding {
    fn kind(&self) -> &'static str {
        match self {
            Self::Contradicts(_) => "drift_contradicts",
            Self::Missing => "drift_missing",
            Self::LeftMissing => "left_missing",
            Self::LeftHitl(_) => "left_hitl",
        }
    }

    /// Its `events.jsonl` line.
    fn event(&self, map: MapState<'_>, ticket: &str, run: &str) -> Value {
        let mut line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": self.kind(),
            "programme": map.slug,
            "ticket": ticket,
            "event": run,
        });
        match self {
            Self::Contradicts(why) => {
                line["line"] = json!(why);
                line["until"] = json!(map.until);
            }
            Self::LeftHitl(id) => line["hitl"] = json!(id),
            Self::Missing | Self::LeftMissing => {}
        }
        line
    }
}

/// Whether the fold answered `HELD wait`: it changed nothing, so it owes no
/// `left:` line.
fn waits(answer: &str) -> bool {
    drive::hold_class(answer) == Some(drive::HoldClass::Wait)
}

fn ticket_of(entry: &Entry) -> &str {
    entry.ticket.as_deref().unwrap_or("?")
}

/// The tickets whose `contradicts` holds the drive.
pub(super) fn holding(store: &Store) -> Vec<String> {
    store
        .events
        .values()
        .filter(|entry| entry.drift_hold)
        .map(|entry| ticket_of(entry).to_string())
        .collect()
}

/// The stderr lines of a pass the hold keeps from starting tickets: the
/// cause, then the way out.
pub(super) fn held_lines(slug: &str, tickets: &[String]) -> [String; 2] {
    [
        format!(
            "drift: held: {} contradicted the goal anchor, no pause seen",
            tickets.join(", ")
        ),
        format!("  add a pause to docs/programmes/{slug}/map.md, then remove it"),
    ]
}

fn contradicts_line(map: MapState<'_>, ticket: &str, why: &str) -> String {
    let then = match map.until {
        Some(until) => format!("map paused until {until}"),
        None => "no pause seen: the drive starts nothing".to_string(),
    };
    format!("drift: {ticket} contradicts the goal anchor ({why}); {then}")
}

/// The final answer of a run that ended cleanly: exit 0 (or none recorded)
/// and a result that is not an error.
fn clean_answer(runs_dir: &Path, run: &str) -> Option<String> {
    let exit = record::read_exit(&record::exit_path(runs_dir, run));
    let bytes = std::fs::read(record::result_path(runs_dir, run))
        .ok()
        .filter(|bytes| !bytes.is_empty())?;
    if drive::run_failed(exit.or(Some(0)), Some(&bytes), run) {
        return None;
    }
    session::read_result(&bytes, run).result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Recorder(RefCell<Vec<Value>>, bool);

    impl Sink for Recorder {
        fn append(&self, line: &Value) -> std::io::Result<()> {
            if self.1 {
                return Err(std::io::Error::other("disk full"));
            }
            self.0.borrow_mut().push(line.clone());
            Ok(())
        }
    }

    fn recorder() -> Recorder {
        Recorder(RefCell::new(Vec::new()), false)
    }

    fn fold(session: &str) -> Entry {
        let mut entry: Entry = serde_json::from_value(json!({
            "session": session, "state": "started", "kind": "done", "ticket": "t1",
            "started_at": 0, "pid": null, "process_start": null,
        }))
        .unwrap();
        entry.drift_said = false;
        entry
    }

    /// A store holding one fold run `run` whose result is `answer`.
    fn ended(runs: &Path, run: &str, answer: &str, is_error: bool) -> Store {
        let result =
            json!({"type": "result", "is_error": is_error, "session_id": run, "result": answer});
        std::fs::create_dir_all(runs).unwrap();
        std::fs::write(record::result_path(runs, run), result.to_string()).unwrap();
        let mut store = Store::default();
        store.events.insert("k".into(), fold(run));
        store
    }

    const UNPAUSED: MapState<'static> = MapState {
        slug: "p",
        anchored: true,
        until: None,
    };

    #[test]
    fn a_contradicts_answer_appends_one_event_holds_and_is_read_once() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-once");
        let runs = temp.join("runs");
        let mut store = ended(
            &runs,
            "r1",
            "folded\ndrift: contradicts — builds a hold\nDONE 7",
            false,
        );
        let sink = recorder();
        let first = read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
        assert!(first.changed);
        let lines = sink.0.borrow().clone();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["kind"], "drift_contradicts");
        assert_eq!(lines[0]["programme"], "p");
        assert_eq!(lines[0]["ticket"], "t1");
        assert_eq!(lines[0]["line"], "builds a hold");
        assert_eq!(lines[0]["until"], Value::Null);
        assert_eq!(lines[0]["event"], "r1");
        assert!(lines[0]["at"].as_str().is_some());
        assert!(
            first.lines[0].contains("no pause seen"),
            "{:?}",
            first.lines
        );
        assert_eq!(holding(&store), ["t1"]);
        let second = read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
        assert!(!second.changed);
        assert_eq!(sink.0.borrow().len(), 1, "a second pass appends none");
        assert_eq!(holding(&store), ["t1"]);
        // A paused pass clears the hold; removing the pause then leaves it clear.
        let paused = MapState {
            until: Some("greenlift:p/d1"),
            ..UNPAUSED
        };
        assert!(read(&mut store, &runs, paused, &|_| false, &sink).changed);
        assert!(holding(&store).is_empty());
        read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
        assert!(holding(&store).is_empty());
        assert_eq!(sink.0.borrow().len(), 1);
    }

    #[test]
    fn a_paused_map_records_until_and_holds_nothing() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-paused");
        let runs = temp.join("runs");
        let mut store = ended(&runs, "r1", "drift: contradicts - x\nDONE 7", false);
        let sink = recorder();
        let paused = MapState {
            until: Some("greenlift:p/d1"),
            ..UNPAUSED
        };
        let read = read(&mut store, &runs, paused, &|_| false, &sink);
        assert_eq!(sink.0.borrow()[0]["until"], "greenlift:p/d1");
        assert!(read.lines[0].ends_with("map paused until greenlift:p/d1"));
        assert!(holding(&store).is_empty());
    }

    #[test]
    fn serves_and_widens_append_nothing_and_a_missing_line_is_recorded_on_an_anchored_map() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-kinds");
        let runs = temp.join("runs");
        for answer in [
            "drift: serves - fine\nDONE 1",
            "drift: widens - more\nDONE 1",
        ] {
            let mut store = ended(&runs, "r1", answer, false);
            let sink = recorder();
            assert!(read(&mut store, &runs, UNPAUSED, &|_| false, &sink).changed);
            assert!(sink.0.borrow().is_empty(), "{answer}");
            assert!(store.events["k"].drift_said);
        }
        let mut store = ended(&runs, "r2", "DONE 1", false);
        let sink = recorder();
        read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
        assert_eq!(sink.0.borrow()[0]["kind"], "drift_missing");
        let mut plain = ended(&runs, "r3", "DONE 1", false);
        let sink = recorder();
        let unanchored = MapState {
            anchored: false,
            ..UNPAUSED
        };
        read(&mut plain, &runs, unanchored, &|_| false, &sink);
        assert!(sink.0.borrow().is_empty());
        assert!(plain.events["k"].drift_said);
    }

    fn checked(mut store: Store) -> Store {
        store.events.get_mut("k").unwrap().left_checked = true;
        store
    }

    fn kinds(sink: &Recorder) -> Vec<String> {
        sink.0
            .borrow()
            .iter()
            .map(|line| line["kind"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_checked_fold_without_a_left_line_records_left_missing_once_on_any_map() {
        let temp = greenlift_core::test_support::short_temp_dir("left-missing");
        let runs = temp.join("runs");
        let unanchored = MapState {
            anchored: false,
            ..UNPAUSED
        };
        let mut store = checked(ended(&runs, "r1", "folded\nDONE 1", false));
        let sink = recorder();
        assert!(read(&mut store, &runs, unanchored, &|_| false, &sink).changed);
        assert_eq!(kinds(&sink), ["left_missing"]);
        assert_eq!(sink.0.borrow()[0]["ticket"], "t1");
        assert!(!read(&mut store, &runs, unanchored, &|_| false, &sink).changed);
        assert_eq!(kinds(&sink).len(), 1, "a second pass appends none");
        let mut anchored = checked(ended(&runs, "r2", "drift: serves - ok\nDONE 1", false));
        let sink = recorder();
        read(&mut anchored, &runs, UNPAUSED, &|_| false, &sink);
        assert_eq!(kinds(&sink), ["left_missing"]);
        let mut unread = checked(ended(&runs, "r3", "left: unread\nDONE 1", false));
        let sink = recorder();
        read(&mut unread, &runs, unanchored, &|_| false, &sink);
        assert_eq!(kinds(&sink), ["left_missing"]);
    }

    #[test]
    fn a_left_line_or_a_legacy_entry_records_no_left_missing() {
        let temp = greenlift_core::test_support::short_temp_dir("left-ok");
        let runs = temp.join("runs");
        for answer in ["left: none\nDONE 1", "left: filed t2 ; hitl -\nDONE 1"] {
            let mut store = checked(ended(&runs, "r1", answer, false));
            let sink = recorder();
            read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
            let seen = kinds(&sink);
            assert_eq!(seen, ["drift_missing"], "{answer}");
        }
        let mut legacy = ended(&runs, "r2", "DONE 1", false);
        let sink = recorder();
        let unanchored = MapState {
            anchored: false,
            ..UNPAUSED
        };
        assert!(read(&mut legacy, &runs, unanchored, &|_| false, &sink).changed);
        assert!(sink.0.borrow().is_empty());
    }

    #[test]
    fn a_contradicts_fold_without_a_left_line_appends_both_events_once() {
        let temp = greenlift_core::test_support::short_temp_dir("left-both");
        let runs = temp.join("runs");
        let mut store = checked(ended(
            &runs,
            "r1",
            "drift: contradicts - bad\nDONE 1",
            false,
        ));
        let sink = recorder();
        let first = read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
        assert_eq!(kinds(&sink), ["left_missing", "drift_contradicts"]);
        assert_eq!(first.lines.len(), 1);
        assert_eq!(holding(&store), ["t1"]);
        read(&mut store, &runs, UNPAUSED, &|_| false, &sink);
        assert_eq!(kinds(&sink).len(), 2, "zero on a second pass");
    }

    #[test]
    fn a_filed_hitl_ticket_is_recorded_once_per_id_and_a_wait_answer_owes_no_left_line() {
        let temp = greenlift_core::test_support::short_temp_dir("left-hitl");
        let runs = temp.join("runs");
        let mut store = checked(ended(
            &runs,
            "r1",
            "left: filed t80 ; hitl T81, t82\nDONE 1",
            false,
        ));
        let sink = recorder();
        let anchorless = MapState {
            anchored: false,
            ..UNPAUSED
        };
        read(&mut store, &runs, anchorless, &|_| false, &sink);
        assert_eq!(kinds(&sink), ["left_hitl", "left_hitl"]);
        assert_eq!(sink.0.borrow()[0]["hitl"], "T81");
        assert_eq!(sink.0.borrow()[1]["hitl"], "t82");
        read(&mut store, &runs, anchorless, &|_| false, &sink);
        assert_eq!(kinds(&sink).len(), 2, "zero on a second pass");
        let mut waiting = checked(ended(&runs, "r2", "HELD wait: CI pending", false));
        let sink = recorder();
        read(&mut waiting, &runs, anchorless, &|_| false, &sink);
        assert!(kinds(&sink).is_empty());
    }

    #[test]
    fn a_failed_running_or_unwritable_run_is_left_for_a_later_pass() {
        let temp = greenlift_core::test_support::short_temp_dir("drift-skip");
        let runs = temp.join("runs");
        let mut failed = ended(&runs, "r1", "drift: contradicts - x", true);
        let sink = recorder();
        assert!(!read(&mut failed, &runs, UNPAUSED, &|_| false, &sink).changed);
        assert!(sink.0.borrow().is_empty());
        let mut running = ended(&runs, "r2", "drift: contradicts - x\nDONE 7", false);
        assert!(!read(&mut running, &runs, UNPAUSED, &|_| true, &sink).changed);
        let mut store = ended(&runs, "r3", "drift: contradicts - x\nDONE 7", false);
        let full = Recorder(RefCell::new(Vec::new()), true);
        let read = read(&mut store, &runs, UNPAUSED, &|_| false, &full);
        assert!(!read.changed);
        assert!(read.warnings[0].contains("drift_contradicts"));
        assert!(!store.events["k"].drift_said);
        assert!(holding(&store).is_empty());
    }
}
