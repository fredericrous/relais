//! What `greenlift programme bumps` says under a ready row: why the drive has
//! not started it, from the last pass's judgement or, when none can be made,
//! from what stops the passes now.

use std::path::Path;

use greenlift_programme::programme::bumps::waits::{Reason, Waits};
use greenlift_programme::programme::bumps::{Entry, TicketRef};
use greenlift_programme::programme::frontier::format_age;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::load::Programme;
use greenlift_programme::programme::orchestrator;
use serde_json::{json, Value};

/// A judgement older than this no longer says why the bump waits.
const FRESH_MS: u64 = 10 * 60 * 1000;

/// Where the words of a row come from.
enum Word {
    Judged {
        reason: Reason,
        since_ms: u64,
        judged_ms: u64,
    },
    Stopped,
    Paused,
    DueLater,
    Unjudged,
}

pub(super) struct Shown {
    word: Word,
    pub(super) detail: String,
}

impl Shown {
    fn live(word: Word, detail: String) -> Self {
        Self { word, detail }
    }

    pub(super) fn json(&self) -> Value {
        let (reason, since, judged) = match self.word {
            Word::Judged {
                reason,
                since_ms,
                judged_ms,
            } => (json!(reason), Some(since_ms), Some(judged_ms)),
            Word::Stopped => (json!("stopped"), None, None),
            Word::Paused => (json!("paused"), None, None),
            Word::DueLater => (json!("due_later"), None, None),
            Word::Unjudged => (json!("unjudged"), None, None),
        };
        json!({"reason": reason, "detail": self.detail, "since_ms": since, "judged_ms": judged})
    }
}

/// The stop, the pause or the due date that keeps every pass from judging
/// `key`.
fn held_now(
    state: &Path,
    gate: &Gate,
    programme: Option<&Programme>,
    key: &TicketRef,
) -> Option<Shown> {
    if orchestrator::stopped(state).is_some() {
        let detail = "orchestrator stopped; greenlift orchestrator start".to_string();
        return Some(Shown::live(Word::Stopped, detail));
    }
    let programme = programme?;
    let today = chrono::Local::now().date_naive();
    if let Some(held) = programme.paused(gate, today) {
        return Some(Shown::live(
            Word::Paused,
            format!("paused: {}", held.line()),
        ));
    }
    let due = programme.tickets.get(&key.id)?.due?;
    (due > today).then(|| Shown::live(Word::DueLater, format!("due {due}")))
}

pub(super) fn of(
    state: &Path,
    gate: &Gate,
    programme: Option<&Programme>,
    key: &TicketRef,
    entry: &Entry,
    now_ms: u64,
) -> Shown {
    if let Some(held) = held_now(state, gate, programme, key) {
        return held;
    }
    let kept = Waits::in_state_dir(state)
        .read(key)
        .unwrap_or_else(|error| {
            eprintln!("greenlift: warning: bump wait unread: {error}");
            None
        })
        .filter(|wait| wait.at_ms == entry.at_ms);
    let age = kept
        .as_ref()
        .map(|wait| now_ms.saturating_sub(wait.judged_ms));
    let fresh = kept.filter(|_| age.is_some_and(|age| age <= FRESH_MS));
    if let Some((wait, reason)) = fresh.and_then(|wait| {
        let reason = wait.reason?;
        Some((wait, reason))
    }) {
        let word = Word::Judged {
            reason,
            since_ms: wait.since_ms,
            judged_ms: wait.judged_ms,
        };
        return Shown::live(word, wait.detail);
    }
    match age {
        Some(age) => Shown::live(
            Word::Unjudged,
            format!("no drive pass has judged it for {}", format_age(age / 1000)),
        ),
        None => Shown::live(Word::Unjudged, "no drive pass has judged it yet".into()),
    }
}
