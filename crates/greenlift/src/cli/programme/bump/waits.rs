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
        let note = held.unreadable.map_or("", |_| " (it cannot be read)");
        return Some(Shown::live(
            Word::Paused,
            // The date first: the row is cut at its end.
            format!("paused until {}{note}: {}", held.until, held.reason),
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
    let unjudged = |detail: String| Shown::live(Word::Unjudged, detail);
    let kept = match Waits::in_state_dir(state).read(key) {
        Ok(kept) => kept.filter(|wait| wait.at_ms == entry.at_ms),
        Err(error) => {
            eprintln!("greenlift: warning: bump wait unread: {error}");
            return unjudged(
                "its wait file cannot be read; the next drive pass rewrites it".into(),
            );
        }
    };
    let Some(wait) = kept else {
        return unjudged("no drive pass has judged it yet".into());
    };
    let age = now_ms.saturating_sub(wait.judged_ms);
    if age > FRESH_MS {
        return unjudged(format!(
            "no drive pass has judged it for {}",
            format_age(age / 1000)
        ));
    }
    match wait.reason {
        None => unjudged("ready since the last drive pass; the next one judges it".into()),
        // No stop is in force: it was lifted after that pass.
        Some(Reason::Stopped) => {
            unjudged("the stop was lifted; the next drive pass judges it".into())
        }
        Some(reason) => Shown::live(
            Word::Judged {
                reason,
                since_ms: wait.since_ms,
                judged_ms: wait.judged_ms,
            },
            wait.detail,
        ),
    }
}
