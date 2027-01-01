//! The pass records why each launch ended held, pages a bounced ticket once
//! and keeps it out of the walk.

use super::super::rearm;
use super::{finished_answer, Pass};
use greenlift_programme::programme::budget;
use greenlift_programme::programme::capacity::Priority;
use greenlift_programme::programme::drive::{
    self, Entry, HoldClass, HoldRecord, LaunchRow, ReasonClass, NO_REASON, REASON_MAX,
};
use greenlift_routing::router::capture::redact;
use serde_json::json;
use std::path::Path;

/// `text` as a recorded reason: one line, no control character, known secret
/// shapes replaced, then cut to [`REASON_MAX`] characters.
pub(super) fn scrub(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let plain: String = line.chars().filter(|c| !c.is_control()).collect();
    redact(&plain).0.chars().take(REASON_MAX).collect()
}

/// Whether the session's last answer is a size handoff's clear line.
pub(super) fn handed_off(answer: &str) -> bool {
    drive::held_line(answer).is_none()
        && answer
            .lines()
            .rev()
            .map(|line| line.trim().trim_matches(|c| c == '`' || c == '*'))
            .find(|line| !line.is_empty())
            .is_some_and(|line| line.starts_with("safe to /clear; next:"))
}

/// The reason of a `ticket_held` line: the ticket session's `HELD` line, else
/// the judgement run's last one, else what the event said.
pub(super) fn reason_of(record: Option<&HoldRecord>, entry: &Entry, runs_dir: &Path) -> String {
    if let Some(record) = record.filter(|record| record.own) {
        return record.reason.clone();
    }
    finished_answer(entry, runs_dir)
        .and_then(|answer| drive::held_line(&answer).map(scrub))
        .or_else(|| record.map(|record| record.reason.clone()))
        .filter(|reason| !reason.is_empty())
        .unwrap_or_else(|| NO_REASON.to_string())
}

/// Whether a hold may count: a launch's end may, a stranded branch and a size
/// handoff never do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoldSource {
    Launch,
    Uncounted,
}

impl Pass<'_> {
    /// Records the launch of `key`, which ended held or without a report.
    /// `said` is the session's report line, `detail` what the event says.
    pub(super) fn note_hold(&mut self, ticket: &str, key: &str, said: Option<&str>, detail: &str) {
        self.record_reason(ticket, key, said, detail, HoldSource::Launch);
    }

    /// Makes the ticket of an ended Mac launch ready again on its unmerged
    /// branch, as a budget relaunch is, when no judgement is needed
    /// (ADR-0026). Decided afresh each pass; true when the launch needs no
    /// event. `answer` is the session's last answer.
    pub(super) fn salvage(&mut self, row: &LaunchRow, answer: Option<&str>) -> bool {
        let ticket = row.ticket.as_str();
        let report = row.report.as_ref().map(|report| report.text.as_str());
        // A bare or emphasised `HELD` is no report line: read the answer too.
        let held = answer.and_then(drive::held_line);
        let judged = report
            .into_iter()
            .chain(held)
            .any(|line| drive::needs_judgement(line) || budget::held_on_budget(line));
        let unmerged = self
            .parked
            .iter()
            .any(|head| head.ticket == ticket && !head.merged);
        if judged
            || !unmerged
            || row.in_cluster()
            || !self.open.contains(ticket)
            || self.fleet_rows.kept_back.contains(ticket)
            || self.events.counted_holds(ticket) != 1
        {
            return false;
        }
        let Some(record) = self
            .events
            .holds
            .get_mut(ticket)
            .and_then(|holds| holds.record_mut(&row.session))
            .filter(|record| record.counts)
        else {
            return false;
        };
        let said = std::mem::replace(&mut record.salvaged, true);
        let reason = record.reason.clone();
        self.budget.relaunch.push(ticket.to_string());
        if !said {
            self.write_store();
            self.say_salvaged(ticket, &row.session, &reason);
        }
        true
    }

    /// Says and journals one restart.
    fn say_salvaged(&mut self, ticket: &str, session: &str, reason: &str) {
        self.report.say(format!(
            "salvage {ticket}: starts from its branch when a place is free; held: {reason}"
        ));
        if self.dry_run {
            return;
        }
        let line = json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "ticket_salvaged",
            "programme": self.slug,
            "ticket": ticket,
            "session": session,
            "reason": reason,
            "class": ReasonClass::of(reason).word(),
        });
        if let Err(error) =
            greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
        {
            self.warn(format!("could not record ticket_salvaged: {error}"));
        }
    }

    /// Records a drive launch of `ticket` that failed to start, once per
    /// pass. It counts toward [`drive::HOLD_CAP`] beside the ticket's held
    /// sessions, so a launch that always fails bounces after that many
    /// passes instead of running at every one.
    pub(super) fn note_failed_launch(&mut self, ticket: &str, why: &str) {
        let key = format!("launch-failed:{}", self.pass_session);
        let detail = format!("launch failed: {why}");
        self.record_reason(ticket, &key, None, &detail, HoldSource::Launch);
    }

    /// Records the reason of a stranded branch or a size handoff, which never
    /// counts.
    pub(super) fn note_uncounted(&mut self, ticket: &str, key: &str, detail: &str) {
        self.record_reason(ticket, key, None, detail, HoldSource::Uncounted);
    }

    fn record_reason(
        &mut self,
        ticket: &str,
        key: &str,
        said: Option<&str>,
        detail: &str,
        source: HoldSource,
    ) {
        let own = said.and_then(drive::held_line);
        let waits = said.and_then(drive::hold_class) == Some(HoldClass::Wait);
        let record = HoldRecord {
            event: key.to_string(),
            reason: Some(scrub(own.unwrap_or(detail)))
                .filter(|reason| !reason.is_empty())
                .unwrap_or_else(|| NO_REASON.to_string()),
            own: own.is_some(),
            at: self.now,
            counts: source == HoldSource::Launch && !waits && !self.held_on.contains(ticket),
            salvaged: false,
        };
        if self.events.record_hold(ticket, record) {
            self.write_store();
        }
    }

    /// Appends `ticket_bounced` for each bounced ticket not yet paged. The
    /// holds are on disk first, and `paged` is set only once the line is, so
    /// a failed append is tried again next pass.
    pub(super) fn page_bounced(&mut self) {
        if self.dry_run {
            return;
        }
        for ticket in self.events.bounced_tickets() {
            let Some(holds) = self.events.holds.get(&ticket) else {
                continue;
            };
            if holds.paged || !self.open.contains(&ticket) {
                continue;
            }
            let Some(third) = holds.counted().nth(drive::HOLD_CAP - 1) else {
                continue;
            };
            let counted: Vec<_> = holds
                .counted()
                .map(|record| {
                    let at = chrono::DateTime::from_timestamp(record.at, 0)
                        .map_or_else(String::new, |at| at.format("%Y-%m-%dT%H:%MZ").to_string());
                    json!({
                        "reason": record.reason,
                        "class": ReasonClass::of(&record.reason).word(),
                        "at": at,
                    })
                })
                .collect();
            let line = json!({
                "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                "kind": "ticket_bounced",
                "programme": self.slug,
                "repo_key": self.disk.repo_key,
                "ticket": ticket,
                "title": self.titles.get(&ticket),
                "event": third.event,
                "holds": counted,
                "rearm": self.rearm_command(&ticket),
            });
            if let Err(error) = self.events.write(&self.store_path) {
                self.warn(format!("could not write events.json: {error}"));
                continue;
            }
            if let Err(error) =
                greenlift_programme::programme::orchestrator::append_json(&self.state_dir, &line)
            {
                self.warn(format!("could not append ticket_bounced: {error}"));
                continue;
            }
            if let Some(holds) = self.events.holds.get_mut(&ticket) {
                holds.paged = true;
            }
            self.write_store();
        }
    }

    /// Takes each bounced ticket off the ready list and says how to lift it.
    /// A map this leaves with nothing to start takes its demand back.
    pub(super) fn drop_bounced(&mut self) {
        let bounced: Vec<String> = self
            .events
            .bounced_tickets()
            .into_iter()
            .filter(|ticket| self.open.contains(ticket))
            .collect();
        for ticket in &bounced {
            self.ready.retain(|id| id != ticket);
            let command = self.rearm_command(ticket);
            let holds = self.events.counted_holds(ticket);
            self.report.say(format!(
                "{ticket} bounced (held {holds} times); next: {command}"
            ));
        }
        if !bounced.is_empty()
            && self.ready.is_empty()
            && !self.dry_run
            && self.priority() == Priority::Ticket
        {
            self.record_demand(0);
        }
    }

    pub(super) fn rearm_command(&self, ticket: &str) -> String {
        let repo_key = self.disk.repo_key.as_deref().unwrap_or_default();
        rearm::held_command(&self.state_dir, repo_key, self.slug, ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::super::record;
    use super::*;

    #[test]
    fn a_reason_is_one_redacted_line_cut_on_a_character_boundary() {
        let token = format!("ghp_{}", "a1".repeat(12));
        let said = scrub(&format!("HELD needs\ta secret\u{7}\ntoken={token}"));
        assert!(!said.contains(&token), "{said}");
        assert!(said.starts_with("HELD needs a secret token="), "{said}");
        let long = scrub(&"é ".repeat(400));
        assert_eq!(long.chars().count(), REASON_MAX);
    }

    #[test]
    fn only_a_closing_clear_line_is_a_handoff() {
        assert!(handed_off(
            "done for now\nsafe to /clear; next: `resume x`\n"
        ));
        assert!(handed_off("**safe to /clear; next: `x`**"));
        assert!(handed_off("`safe to /clear; next: resume`"));
        assert!(!handed_off("safe to /clear; next: `x`\nHELD needs sudo"));
        assert!(!handed_off("HELD needs sudo\nsafe to /clear; next: `x`"));
        assert!(!handed_off("safe to /clear; parked: nothing due"));
    }

    #[test]
    fn a_reason_falls_back_from_the_session_to_the_judgement_run_to_the_event() {
        let runs = std::env::temp_dir().join(format!("greenlift-reason-{}", std::process::id()));
        std::fs::create_dir_all(&runs).expect("runs");
        let record = |own| HoldRecord {
            event: "e".into(),
            reason: "said by the event".into(),
            own,
            at: 1,
            counts: true,
            salvaged: false,
        };
        let entry = Entry::pending("s".into(), drive::EventKind::Held, None, 1);
        let own = reason_of(Some(&record(true)), &entry, &runs);
        assert_eq!(own, "said by the event");
        let detail = reason_of(Some(&record(false)), &entry, &runs);
        assert_eq!(detail, "said by the event");
        assert_eq!(reason_of(None, &entry, &runs), NO_REASON);
        let answer = json!({"type": "result", "subtype": "success", "is_error": false,
            "session_id": "s", "result": "read it\nHELD person: sudo"});
        std::fs::write(record::result_path(&runs, "s"), answer.to_string()).expect("answer");
        let judged = reason_of(Some(&record(false)), &entry, &runs);
        assert_eq!(judged, "HELD person: sudo");
        let own = reason_of(Some(&record(true)), &entry, &runs);
        assert_eq!(own, "said by the event");
        std::fs::remove_dir_all(&runs).expect("cleanup");
    }
}
