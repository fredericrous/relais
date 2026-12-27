//! The pass records why each launch ended held, pages a bounced ticket once
//! and keeps it out of the walk.

use super::super::rearm;
use super::{finished_answer, Pass};
use greenlift_programme::programme::capacity::Priority;
use greenlift_programme::programme::drive::{
    self, Entry, HoldClass, HoldRecord, ReasonClass, NO_REASON, REASON_MAX,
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

/// Whether a hold is a launch's end, which may count, or a stranded branch's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoldSource {
    Launch,
    Stranded,
}

impl Pass<'_> {
    /// Records the launch of `key`, which ended held or without a report.
    /// `said` is the session's report line, `detail` what the event says.
    pub(super) fn note_hold(&mut self, ticket: &str, key: &str, said: Option<&str>, detail: &str) {
        self.record_reason(ticket, key, said, detail, HoldSource::Launch);
    }

    /// Records a stranded branch's reason, which never counts.
    pub(super) fn note_stranded(&mut self, ticket: &str, key: &str, detail: &str) {
        self.record_reason(ticket, key, None, detail, HoldSource::Stranded);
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
            reason: scrub(own.unwrap_or(detail)),
            own: own.is_some(),
            at: self.now,
            counts: source == HoldSource::Launch && !waits && !self.held_on.contains(ticket),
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
            self.report
                .say(format!("{ticket} bounced; next: {command}"));
        }
        if !bounced.is_empty()
            && self.ready.is_empty()
            && !self.dry_run
            && self.priority() == Priority::Ticket
        {
            self.record_demand(0);
        }
    }

    fn rearm_command(&self, ticket: &str) -> String {
        let repo_key = self.disk.repo_key.as_deref().unwrap_or_default();
        rearm::held_command(&self.state_dir, repo_key, self.slug, ticket)
    }
}

#[cfg(test)]
mod tests {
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
}
