//! Why a ticket is held, and how often: the reason's class, and the holds
//! `events.json` records per ticket, a failed launch included. The third
//! counted hold bounces the ticket: nothing relaunches it until the person
//! rearms it.

use super::{hold_class, names_preview, HoldClass, Store};
use serde::{Deserialize, Serialize};

/// The counted holds that bounce a ticket: its sessions' holds and its drive
/// launches that failed to start add to one count, so this is also how many
/// passes a launch that always fails is tried.
pub const HOLD_CAP: usize = 3;

/// The most characters a recorded reason keeps.
pub const REASON_MAX: usize = 300;

/// What a hold reads when nobody gave a reason.
pub const NO_REASON: &str = "no reason reported";

/// What a hold's reason is about, as the digest counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonClass {
    Dirty,
    Budget,
    Sudo,
    Secret,
    Physical,
    PushRefused,
    Rework,
    Other,
}

/// Each class's needles, in the order [`ReasonClass::of`] reads them.
const NEEDLES: [(ReasonClass, &[&str]); 7] = [
    (ReasonClass::Dirty, &["dirty worktree"]),
    (ReasonClass::Budget, &["budget"]),
    (ReasonClass::Sudo, &["sudo"]),
    (
        ReasonClass::Secret,
        &["secret", "token", "credential", "password"],
    ),
    (ReasonClass::Physical, &["physical", "hardware", "device"]),
    (
        ReasonClass::PushRefused,
        &[
            "push refused",
            "push rejected",
            "push failed",
            "push-refused",
        ],
    ),
    (ReasonClass::Rework, &["rework"]),
];

impl ReasonClass {
    /// The class of `reason`: the first whose needle it holds, in any case.
    pub fn of(reason: &str) -> Self {
        let reason = reason.to_lowercase();
        NEEDLES
            .iter()
            .find(|(_, needles)| needles.iter().any(|needle| reason.contains(needle)))
            .map_or(Self::Other, |(class, _)| *class)
    }

    /// Whether a second session cannot settle a hold of this class.
    fn needs_judgement(self) -> bool {
        match self {
            Self::Sudo | Self::Secret | Self::Physical | Self::Rework => true,
            Self::Dirty | Self::Budget | Self::PushRefused | Self::Other => false,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Dirty => "dirty",
            Self::Budget => "budget",
            Self::Sudo => "sudo",
            Self::Secret => "secret",
            Self::Physical => "physical",
            Self::PushRefused => "push-refused",
            Self::Rework => "rework",
            Self::Other => "other",
        }
    }
}

/// Whether a `HELD` report needs a judgement run before its ticket starts
/// again (ADR-0026): a wait, a bare `HELD`, one naming the person or a
/// preview, or a cause a second session cannot settle. Each class is read on
/// its own, since [`ReasonClass::of`] stops at the first that matches.
// holds-until: a `HELD` report carries a typed reason instead of free text —
// until then a missed one costs one restart, since the second hold is judged.
pub fn needs_judgement(report: &str) -> bool {
    let line = report.trim().trim_matches(|c| c == '`' || c == '*');
    let bare = line.strip_prefix("HELD").is_some_and(|rest| {
        rest.trim_matches(|c: char| c == ':' || c.is_whitespace())
            .is_empty()
    });
    let lower = line.to_lowercase();
    let judged_class = NEEDLES.iter().any(|(class, needles)| {
        class.needs_judgement() && needles.iter().any(|needle| lower.contains(needle))
    });
    hold_class(line) == Some(HoldClass::Wait)
        || bare
        || lower.contains("person")
        || names_preview(line)
        || judged_class
}

/// The last `HELD` line of `answer`, without its backticks or emphasis.
pub fn held_line(answer: &str) -> Option<&str> {
    answer.lines().rev().find_map(|line| {
        let line = line.trim().trim_matches(|c| c == '`' || c == '*');
        let rest = line.strip_prefix("HELD")?;
        let ends =
            rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with(':');
        ends.then_some(line)
    })
}

/// One launch that ended held or without a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRecord {
    /// The event's key, so a launch is recorded once.
    pub event: String,
    /// One scrubbed line; [`NO_REASON`] when nothing gave one.
    pub reason: String,
    /// The reason is the ticket session's own `HELD` line.
    #[serde(default)]
    pub own: bool,
    /// Unix seconds it was recorded.
    pub at: i64,
    /// It counts toward [`HOLD_CAP`]; false for an exempt or forgiven one.
    #[serde(default)]
    pub counts: bool,
    /// The restart it earned (ADR-0026) was said and journalled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub salvaged: bool,
}

/// One ticket's recorded holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketHolds {
    pub records: Vec<HoldRecord>,
    /// The `ticket_bounced` line was appended.
    #[serde(default)]
    pub paged: bool,
}

impl TicketHolds {
    pub fn counted(&self) -> impl Iterator<Item = &HoldRecord> {
        self.records.iter().filter(|record| record.counts)
    }

    pub fn bounced(&self) -> bool {
        self.counted().count() >= HOLD_CAP
    }

    pub fn record(&self, event: &str) -> Option<&HoldRecord> {
        self.records.iter().find(|record| record.event == event)
    }

    pub fn record_mut(&mut self, event: &str) -> Option<&mut HoldRecord> {
        self.records.iter_mut().find(|record| record.event == event)
    }
}

impl Store {
    /// Records a hold of `ticket`; false when its event was already recorded.
    pub fn record_hold(&mut self, ticket: &str, record: HoldRecord) -> bool {
        let holds = self.holds.entry(ticket.to_string()).or_default();
        if holds.record(&record.event).is_some() {
            return false;
        }
        holds.records.push(record);
        true
    }

    pub fn bounced(&self, ticket: &str) -> bool {
        self.holds.get(ticket).is_some_and(TicketHolds::bounced)
    }

    /// The bounced tickets, sorted.
    pub fn bounced_tickets(&self) -> Vec<String> {
        self.holds
            .iter()
            .filter(|(_, holds)| holds.bounced())
            .map(|(ticket, _)| ticket.clone())
            .collect()
    }

    /// The holds of `ticket` that still count.
    pub fn counted_holds(&self, ticket: &str) -> usize {
        self.holds
            .get(ticket)
            .map_or(0, |holds| holds.counted().count())
    }

    /// Forgives the holds of `ticket`, so the count restarts and a later
    /// bounce pages again. The records stay, so no launch is counted twice.
    /// How many counted.
    pub fn forgive(&mut self, ticket: &str) -> usize {
        let Some(holds) = self.holds.get_mut(ticket) else {
            return 0;
        };
        let forgiven = holds.counted().count();
        for record in &mut holds.records {
            record.counts = false;
        }
        holds.paged = false;
        forgiven
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(event: &str) -> HoldRecord {
        HoldRecord {
            event: event.into(),
            reason: "HELD x".into(),
            own: true,
            at: 1,
            counts: true,
            salvaged: false,
        }
    }

    #[test]
    fn each_needle_gives_its_class_and_the_first_wins() {
        for (reason, class) in [
            ("HELD dirty worktree /w: 2 files", "dirty"),
            ("HELD over Budget", "budget"),
            ("needs sudo", "sudo"),
            ("needs a secret", "secret"),
            ("the TOKEN expired", "secret"),
            ("a credential", "secret"),
            ("a password", "secret"),
            ("a physical step", "physical"),
            ("hardware", "physical"),
            ("the device", "physical"),
            ("push refused", "push-refused"),
            ("push rejected", "push-refused"),
            ("push failed", "push-refused"),
            ("push-refused", "push-refused"),
            ("needs rework", "rework"),
            ("CI is red", "other"),
            ("sudo for a secret", "sudo"),
        ] {
            assert_eq!(ReasonClass::of(reason).word(), class, "{reason}");
        }
    }

    #[test]
    fn only_a_hold_a_second_session_may_settle_needs_no_judgement() {
        for report in [
            "HELD wait: x",
            "HELD",
            "`HELD:`",
            "HELD person: x",
            "HELD needs a preview approval",
            "HELD needs sudo",
            "HELD a secret",
            "HELD a physical step",
            "HELD needs rework",
            "HELD budget_exhausted; needs sudo",
        ] {
            assert!(needs_judgement(report), "{report}");
        }
        for report in ["HELD run x budget_exhausted", "HELD CI is red"] {
            assert!(!needs_judgement(report), "{report}");
        }
    }

    #[test]
    fn the_last_held_line_is_read_wherever_it_stands() {
        assert_eq!(held_line("a\n`HELD one`\ntail"), Some("HELD one"));
        assert_eq!(held_line("HELD a\nHELD: b"), Some("HELD: b"));
        assert_eq!(held_line("HELDX no\nDONE 1"), None);
    }

    #[test]
    fn a_release_alone_forgives_nothing() {
        let mut store = Store::default();
        for event in ["a", "b", "c"] {
            store.record_hold("t1", hold(event));
        }
        assert!(store.release("t1", 5));
        assert!(store.bounced("t1"));
    }

    #[test]
    fn the_third_counted_hold_bounces_and_forgiving_restarts_the_count() {
        let mut store = Store::default();
        assert!(store.record_hold("t1", hold("a")));
        assert!(!store.record_hold("t1", hold("a")), "once per event");
        assert!(store.record_hold("t1", hold("b")));
        let exempt = HoldRecord {
            counts: false,
            ..hold("w")
        };
        assert!(store.record_hold("t1", exempt));
        assert!(!store.bounced("t1"));
        assert!(store.record_hold("t1", hold("c")));
        assert_eq!(store.bounced_tickets(), ["t1"]);
        if let Some(holds) = store.holds.get_mut("t1") {
            holds.paged = true;
        }
        assert_eq!(store.forgive("t1"), 3);
        assert!(!store.bounced("t1") && !store.holds["t1"].paged);
        assert!(!store.record_hold("t1", hold("a")), "kept after forgiving");
        assert_eq!(store.forgive("t9"), 0);
    }
}
