//! The pager and the daily digest (fleet-orchestrator t19).
//!
//! The tick pages at once only what neither a rule nor a model run settles,
//! read from `<state>/orchestrator/events.jsonl`: a ticket still held after
//! its model run (`ticket_held`), a session given up after its retries
//! (`session_given_up`), the kill switch tripped (`kill_switch_tripped`).
//! Once a day it posts a digest written by code from the day's logs.
//!
//! This module is pure: the cursor scan, a line's page (its identity and
//! text), the state record, the digest's due day and its text. Files, the
//! webhook and curl live in the CLI (`cli/programme/notify.rs`).

use super::drive::{ReasonClass, HOLD_CAP};
use std::collections::BTreeMap;

use chrono::{DateTime, Days, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};

use super::watch::roots::shell_quote;

/// The webhook file's name, in greenlift's config directory.
pub const WEBHOOK_FILE: &str = "discord-sessions-webhook";
/// Discord refuses a `content` over 2,000 characters; this leaves room.
pub const MAX_CONTENT: usize = 1900;
/// The most pages one run posts; the rest wait for the next tick.
pub const PAGES_PER_RUN: usize = 5;
/// A line older than this is not paged (a webhook set up late, a tick that
/// was off for a day).
pub const FRESH_SECS: i64 = 24 * 3600;
/// How long a page's identity is kept.
pub const KEEP_SECS: i64 = 2 * 24 * 3600;
/// The local hour from which a day's digest is posted.
pub const DIGEST_HOUR: u32 = 8;
/// The most items a digest section lists before `… and N more`.
const SECTION_ITEMS: usize = 10;
/// The longest field a page or digest copies from a log line.
const FIELD_MAX: usize = 160;

/// What a day's spend was, as the tick last measured it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaySpend {
    pub spend_micros: i64,
    /// False when a session's cost was unknown: a lower bound.
    pub complete: bool,
}

/// `<state>/orchestrator/notify.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Bytes of `events.jsonl` already read, always at a line's end.
    pub offset: u64,
    /// The sha256 of the file's first line: another first line means the
    /// file was replaced, and it is read again from 0.
    #[serde(default)]
    pub head: Option<String>,
    /// Identities paged, with the `at` of their line.
    #[serde(default)]
    pub paged: BTreeMap<String, String>,
    /// Identities Discord refused (a 4xx other than 401, 403, 404, 429):
    /// not retried.
    #[serde(default)]
    pub failed: BTreeMap<String, String>,
    /// The last UTC day whose digest went out (or that the first run skips).
    #[serde(default)]
    pub digest_day: Option<String>,
    /// Each day's last measured spend, so the digest of a finished day
    /// still has it after `spend.json` rolled over.
    #[serde(default)]
    pub spend_by_day: BTreeMap<String, DaySpend>,
    /// The UTC day the tick last said the webhook file is absent.
    #[serde(default)]
    pub absent_said: Option<String>,
    #[serde(default)]
    pub last_ok_at: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl State {
    /// Forgets identities older than [`KEEP_SECS`] and spend older than
    /// yesterday.
    pub fn prune(&mut self, now: DateTime<Utc>) {
        let old = |at: &String| parse_at(at).is_none_or(|at| (now - at).num_seconds() > KEEP_SECS);
        self.paged.retain(|_, at| !old(at));
        self.failed.retain(|_, at| !old(at));
        let keep_from = yesterday(now).format("%Y-%m-%d").to_string();
        self.spend_by_day.retain(|day, _| *day >= keep_from);
    }

    /// Whether this identity was paged or refused already.
    pub fn seen(&self, identity: &str) -> bool {
        self.paged.contains_key(identity) || self.failed.contains_key(identity)
    }
}

/// The hash kept in [`State::head`].
pub fn head_hash(first_line: &[u8]) -> String {
    let digest = Sha256::digest(first_line);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One complete line of `events.jsonl`.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The offset just past its newline: where the cursor goes once the
    /// line is dealt with.
    pub end: u64,
    /// `None` when the line is not a JSON object.
    pub value: Option<Value>,
}

/// The complete lines of `bytes` from `from`; a torn tail (no newline yet)
/// is left for the next tick.
pub fn scan(bytes: &[u8], from: u64) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut start = usize::try_from(from).unwrap_or(usize::MAX).min(bytes.len());
    while let Some(at) = bytes[start..].iter().position(|byte| *byte == b'\n') {
        let text = &bytes[start..start + at];
        let parsed = serde_json::from_slice::<Value>(text)
            .ok()
            .filter(Value::is_object);
        start += at + 1;
        lines.push(Line {
            end: start as u64,
            value: parsed,
        });
    }
    lines
}

/// Where a run starts reading: the kept offset, or 0 when the file was
/// replaced (shorter than the offset, or another first line).
pub fn start_offset(state: &State, bytes: &[u8]) -> u64 {
    let first = bytes
        .iter()
        .position(|byte| *byte == b'\n')
        .map(|at| &bytes[..at]);
    let replaced = (bytes.len() as u64) < state.offset
        || match (first, &state.head) {
            (Some(line), Some(kept)) => head_hash(line) != *kept,
            _ => false,
        };
    if replaced {
        0
    } else {
        state.offset
    }
}

/// The offset just past the last complete line: where a first run starts,
/// so history is never paged.
pub fn end_of_complete(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |at| at as u64 + 1)
}

/// A page: what makes it the same event, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub identity: String,
    /// The line's `at`, kept beside the identity.
    pub at: String,
    pub text: String,
}

/// The page a line asks for, or `None` (a kind this pager does not page,
/// a line missing a field, a line older than [`FRESH_SECS`]).
///
/// The identity is the kind, its subject and the UTC day of its `at`: a
/// second identical event the same day is not paged. A kill-switch trip is
/// written only when no stop stands (`tick_ceiling`), so each trip follows
/// a lift and is its own episode: its `at` is in its subject.
pub fn page_of(event: &Value, now: DateTime<Utc>) -> Option<Page> {
    let kind = event.get("kind")?.as_str()?;
    let at_text = event.get("at")?.as_str()?;
    let at = parse_at(at_text)?;
    if (now - at).num_seconds() > FRESH_SECS {
        return None;
    }
    let day = at.format("%Y-%m-%d").to_string();
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    let (identity, text) = match kind {
        "ticket_held" => held_page(event, &day)?,
        "ticket_bounced" => bounced_page(event)?,
        // A hold past its review-by day, or one waiting on the person: one
        // page per ticket and key, whatever the day.
        "hold_review" => hold_review_page(event)?,
        // A fold judged a ticket to contradict the map's goal anchor (f116).
        "drift_contradicts" => drift_page(event, &day)?,
        "session_given_up" => given_up_page(event, &day)?,
        // A waiting session's model run held (t32). One page per wait: its
        // key, not the day, is the subject, so two waits a day page twice
        // and a line appended again never does.
        "wait_held" => {
            let session = field("session")?;
            let wait = field("event")?;
            let reason = field("reason")
                .filter(|reason| !reason.is_empty())
                .unwrap_or_else(|| "held".into());
            let cwd = event.get("cwd").and_then(Value::as_str);
            let text = format!(
                "HELD WAIT {session} - {reason}\nIts wait run could not settle it; resume it once its process ends:\n{}",
                crate::programme::watch::roots::resume_command(&session, cwd)
            );
            (format!("wait_held {wait}"), text)
        }
        // A dead network failed the drive's event runs: one page a day per
        // programme, since their attempts are not spent and they retry.
        "network_down" => {
            let programme = field("programme")?;
            let text = format!(
                "NETWORK DOWN {programme}\nModel runs cannot reach the API; they retry on their own once it is back."
            );
            (format!("network_down {programme} {day}"), text)
        }
        "kill_switch_tripped" => {
            let source = field("source").unwrap_or_else(|| "unknown".into());
            let reason = field("reason").unwrap_or_default();
            let text = format!(
                "STOPPED {source} - {reason}\nNothing starts or resumes until:\ngreenlift orchestrator start"
            );
            (format!("kill_switch_tripped {source} {at_text}"), text)
        }
        // A removed repository could not be cloned back for an hour (t71):
        // the tickets that name it wait.
        "repo_clone_failed" => {
            let repo = field("repo")?;
            let reason = field("reason").unwrap_or_else(|| "unknown".into());
            let command = field("command")?;
            let what = match field("tried").as_deref() {
                Some("question") => "ORIGIN DOES NOT ANSWER",
                _ => "CLONE FAILED",
            };
            let text = format!(
                "{what} {repo} - {reason}\nThe tickets that need it wait. It is tried again on its own; to try now:\n{command}"
            );
            (format!("repo_clone_failed {repo} {day}"), text)
        }
        // A stranded branch the pass holds: one page per head and reason.
        "stranded_held" => stranded_held_page(event)?,
        // Three passes in a row could not read one repository.
        "stranded_unread" => {
            let repo = field("repo")?;
            let reason = field("reason").unwrap_or_else(|| "unknown".into());
            let text = format!(
                "STRANDED WORK UNREAD {repo} - {reason}\ngreenlift programme stranded --dry-run --repo {}",
                shell_quote(&repo)
            );
            (format!("stranded_unread {repo} {day}"), text)
        }
        // The disk fell under its floor (t42): one page per episode, which
        // the tick bounds with its episode file; `at` makes the identity.
        "disk_low" => {
            let mount = field("mount").unwrap_or_else(|| "?".into());
            (format!("disk_low {at_text}"), disk_low_text(&mount, event))
        }
        // A bumped ticket the worktree budget has refused for hours: one
        // page per bump.
        "ticket_bump_stuck" => bump_stuck_page(event)?,
        _ => return None,
    };
    Some(Page {
        identity,
        at: at_text.to_string(),
        text,
    })
}

/// The page of a `session_given_up` line.
fn given_up_page(event: &Value, day: &str) -> Option<(String, String)> {
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    let session = field("session")?;
    let reason = field("reason").unwrap_or_else(|| "given up".into());
    let mut text = format!("GIVEN UP {session} - {reason}");
    let ticket = match (field("programme"), field("ticket")) {
        (Some(programme), Some(ticket)) => {
            let title = field("title").unwrap_or_else(|| ticket.clone());
            Some(format!("{programme}/{ticket}: {title}"))
        }
        (Some(programme), None) => Some(programme),
        (None, _) => event
            .get("programmes")
            .and_then(Value::as_array)
            .map(|all| {
                all.iter()
                    .filter_map(Value::as_str)
                    .map(clean)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|joined| !joined.is_empty()),
    };
    if let Some(ticket) = ticket {
        text.push_str(&format!("\n{ticket}"));
    }
    text.push_str(&format!("\nclaude --resume {session}"));
    Some((format!("session_given_up {session} {day}"), text))
}

/// The page of a `stranded_held` line, and the one line to paste: the
/// worktree of uncommitted files, else the pull request holding the line.
fn stranded_held_page(event: &Value) -> Option<(String, String)> {
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    // A URL or a path is pasted: never cut.
    let pasted = |name: &str| {
        event
            .get(name)
            .and_then(Value::as_str)
            .map(|text| text.chars().filter(|c| !c.is_control()).collect::<String>())
    };
    let (repo, branch) = (field("repo")?, field("branch")?);
    let head = field("head")?;
    let reason = field("reason")?;
    let mut text = format!("HELD {repo} {branch} - {reason}");
    // What releases it: the line the reason names.
    let release = if reason.starts_with("merge-after") {
        "name one merged PR in its merge-after: line to release it"
    } else {
        "remove the held: line (PR body or ticket Handoff) to release it"
    };
    if let Some(path) = pasted("path") {
        text.push_str(&format!("\ngit -C {} status", shell_quote(&path)));
    } else if let Some(url) = pasted("url") {
        let look = if url.starts_with("https://github.com/") {
            format!("gh pr view {}", shell_quote(&url))
        } else {
            url
        };
        text.push_str(&format!("\n{look}\n{release}"));
    } else {
        text.push_str(&format!("\n{release}"));
    }
    Some((
        format!("stranded_held {repo} {branch} {head} {reason}"),
        text,
    ))
}

/// The page of a `ticket_bump_stuck` line. Its identity is the ticket and
/// the bump's arrival.
fn bump_stuck_page(event: &Value) -> Option<(String, String)> {
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    let ticket = field("ticket")?;
    let detail = field("detail")?;
    let arrival = event.get("at_ms").and_then(Value::as_u64)?;
    let hours = event.get("waited_ms").and_then(Value::as_u64)? / 3_600_000;
    let text = format!(
        "BUMP WAITS {ticket} - {hours}h, {detail}\nFree places go to other repositories until disk space is back.\nList what can be freed; run it without --dry-run to free it:\ngreenlift programme reap --all --dry-run"
    );
    Some((format!("ticket_bump_stuck {ticket} {arrival}"), text))
}

/// The page of a `disk_low` event (t42).
fn disk_low_text(mount: &str, event: &Value) -> String {
    let gib = |name: &str| {
        event
            .get(name)
            .and_then(Value::as_u64)
            .map_or_else(|| "?".into(), super::disk_floor::human)
    };
    format!(
        "DISK LOW {mount} - {} free, floor {}\nThe tick starts nothing and sweeps worktrees; it resumes on its own once space is back.\nFree space, or run: greenlift programme reap --all",
        gib("free_bytes"),
        gib("floor_bytes")
    )
}

/// The JSON a webhook post carries: no mention ever pings.
pub fn body(text: &str) -> Value {
    json!({
        "content": cap(text, MAX_CONTENT),
        "allowed_mentions": { "parse": [] },
    })
}

/// `text` cut to `max` characters, the cut marked.
pub fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(2)).collect();
    cut.push_str("\n…");
    cut
}

/// The day before `now`'s UTC day.
pub fn yesterday(now: DateTime<Utc>) -> NaiveDate {
    now.date_naive()
        .checked_sub_days(Days::new(1))
        .unwrap_or_else(|| now.date_naive())
}

/// The day whose digest is due now, if any: yesterday (UTC), once the local
/// hour has reached [`DIGEST_HOUR`] and its digest has not gone out. A tick
/// that missed days posts only yesterday's. With no `digest_day` (a first
/// run) nothing is due: the caller records yesterday as done.
pub fn digest_due(state: &State, now: DateTime<Utc>, local_hour: u32) -> Option<NaiveDate> {
    let done = state.digest_day.as_deref()?;
    let day = yesterday(now);
    let done = NaiveDate::parse_from_str(done, "%Y-%m-%d").ok();
    let after_done = done.is_none_or(|done| day > done);
    (local_hour >= DIGEST_HOUR && after_done).then_some(day)
}

/// What a day's digest lists, gathered by the caller from the logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DigestInput {
    pub day: String,
    /// `programme ticket` per `launched` line of the drive's pass logs.
    pub started: Vec<String>,
    /// `programme ticket` per `done` line.
    pub closed: Vec<String>,
    /// From `ticket_held` lines.
    pub held: Vec<String>,
    /// The `ticket_held` lines of the day, by their reason's class.
    pub holds_by_class: BTreeMap<String, usize>,
    /// The tickets bounced now, from the programmes' `events.json`.
    pub bounced: Vec<String>,
    /// From `session_given_up` lines.
    pub given_up: Vec<String>,
    /// From `drift_contradicts` lines: maps paused, or held, by a drift.
    pub drift: Vec<String>,
    /// From `drift_missing` lines (anchored folds with no drift line) and
    /// `left_missing` lines (folds with no readable `left:` line).
    pub unchecked: Vec<String>,
    /// From `kill_switch_tripped` lines.
    pub stops: Vec<String>,
    /// Other `events.jsonl` kinds (t28's budget lines), counted.
    pub other: BTreeMap<String, usize>,
    /// From the watcher's `resumed` lines.
    pub resumed: Vec<String>,
    /// The clear-relay's `submit` lines; `None` when its logs are absent.
    pub relayed: Option<usize>,
    /// Attached sessions waiting or idle now, by their state.
    pub attached: Vec<String>,
    pub spend: Option<DaySpend>,
}

/// The digest's text, written by code, cut to [`MAX_CONTENT`].
pub fn digest_text(input: &DigestInput) -> String {
    let mut text = format!("Digest for {} (00:00-24:00 UTC)\n", input.day);
    let section = |text: &mut String, name: &str, items: &[String]| {
        text.push_str(&format!("{name} ({}): ", items.len()));
        if items.is_empty() {
            text.push_str("none\n");
            return;
        }
        let shown: Vec<&str> = items
            .iter()
            .take(SECTION_ITEMS)
            .map(String::as_str)
            .collect();
        text.push_str(&shown.join(", "));
        if items.len() > SECTION_ITEMS {
            text.push_str(&format!(" … and {} more", items.len() - SECTION_ITEMS));
        }
        text.push('\n');
    };
    section(&mut text, "started", &input.started);
    section(&mut text, "closed", &input.closed);
    // The bounced ones wait on the person: first, so the cut never hides them.
    let held: Vec<String> = input
        .bounced
        .iter()
        .map(|ticket| format!("{ticket} bounced"))
        .chain(
            input
                .held
                .iter()
                .filter(|ticket| !input.bounced.contains(ticket))
                .cloned(),
        )
        .collect();
    section(&mut text, "held", &held);
    if !input.holds_by_class.is_empty() {
        let classes: Vec<String> = input
            .holds_by_class
            .iter()
            .map(|(class, count)| format!("{class} {count}"))
            .collect();
        text.push_str(&format!("holds by class: {}\n", classes.join(", ")));
    }
    section(&mut text, "given up", &input.given_up);
    for (name, items) in [("drift", &input.drift), ("unchecked", &input.unchecked)] {
        if !items.is_empty() {
            section(&mut text, name, items);
        }
    }
    section(&mut text, "kill switch", &input.stops);
    section(&mut text, "resumed", &input.resumed);
    match input.relayed {
        Some(count) => text.push_str(&format!("relayed: {count}\n")),
        None => text.push_str("relayed: unknown (no clear-relay log)\n"),
    }
    for (kind, count) in &input.other {
        text.push_str(&format!("{kind}: {count}\n"));
    }
    section(&mut text, "attached, waiting or idle now", &input.attached);
    match input.spend {
        Some(spend) => text.push_str(&format!(
            "spend (notional, lower bound{}): USD {:.2}\n",
            if spend.complete {
                ""
            } else {
                "; a session's cost unknown"
            },
            spend.spend_micros as f64 / 1_000_000.0
        )),
        None => text.push_str("spend: not measured\n"),
    }
    cap(text.trim_end(), MAX_CONTENT)
}

impl DigestInput {
    /// Sorts the `events.jsonl` lines of its day into its sections.
    pub fn add_events(&mut self, lines: &[Value]) {
        for event in lines {
            let Some(at) = event.get("at").and_then(Value::as_str) else {
                continue;
            };
            if !at.starts_with(&self.day) {
                continue;
            }
            let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
            let named = || match (field("programme"), field("ticket")) {
                (Some(programme), Some(ticket)) => format!("{programme}/{ticket}"),
                (None, Some(ticket)) => ticket,
                (_, None) => field("session").unwrap_or_else(|| "?".into()),
            };
            match event.get("kind").and_then(Value::as_str) {
                Some("ticket_held") => {
                    self.held.push(named());
                    if let Some(class) = field("class") {
                        *self.holds_by_class.entry(class).or_default() += 1;
                    }
                }
                // Listed from the programmes' state, under `held`.
                Some("ticket_bounced") => {}
                Some("hold_review") => self.held.push(format!(
                    "{}/{} needs a decision on its hold",
                    field("programme_label")
                        .or_else(|| field("programme"))
                        .unwrap_or_else(|| "?".into()),
                    field("ticket").unwrap_or_else(|| "?".into()),
                )),
                Some("wait_held") => self.held.push(format!(
                    "wait {}",
                    field("session").unwrap_or_else(|| "?".into())
                )),
                Some("session_given_up") => self.given_up.push(named()),
                Some("drift_contradicts") => self.drift.push(format!(
                    "{} {}: drift contradicts - {}",
                    named(),
                    if field("until").is_some() {
                        "PAUSED"
                    } else {
                        "HELD, no pause"
                    },
                    cut(&drift_line(event), DIGEST_LINE_MAX)
                )),
                Some("drift_missing") => self.unchecked.push(format!(
                    "{} no drift line; check the fold's answer",
                    named()
                )),
                Some("left_hitl") => self.held.push(format!(
                    "{}: hitl ticket {}, only the person can run it",
                    named(),
                    field("hitl").unwrap_or_else(|| "?".into())
                )),
                Some("left_missing") => self
                    .unchecked
                    .push(format!("{} no left line; check the fold's answer", named())),
                Some("kill_switch_tripped") => self.stops.push(format!(
                    "{} at {}",
                    field("source").unwrap_or_else(|| "?".into()),
                    at.get(11..16).unwrap_or(at)
                )),
                Some(other) => *self.other.entry(clean(other)).or_default() += 1,
                None => {}
            }
        }
    }
}

/// A drive `pass.log` line of `day`: `launched <id> <session>` or
/// `done <id>`, after its RFC 3339 stamp. Returns the word and the ticket.
pub fn pass_line<'a>(line: &'a str, day: &str) -> Option<(&'a str, &'a str)> {
    let (stamp, text) = line.split_once(' ')?;
    if !stamp.starts_with(day) {
        return None;
    }
    let mut words = text.split(' ');
    let word = words.next()?;
    let ticket = words.next()?;
    matches!(word, "launched" | "done").then_some((word, ticket))
}

/// The slug of a drive state directory, `<12 hex repo key>-<slug>`.
pub fn slug_of_stem(stem: &str) -> &str {
    match stem.split_once('-') {
        Some((key, slug)) if key.len() == 12 && key.chars().all(|c| c.is_ascii_hexdigit()) => slug,
        _ => stem,
    }
}

/// A watcher `actions.log` line of `day` that resumed a session:
/// `<stamp> <slug> resumed <session> (…)`. Returns `slug session`.
pub fn resumed_line(line: &str, day: &str) -> Option<String> {
    let mut words = line.split(' ');
    let stamp = words.next()?;
    let slug = words.next()?;
    if !stamp.starts_with(day) || words.next()? != "resumed" {
        return None;
    }
    let session = words.next()?;
    Some(format!("{slug} {}", clean(session)))
}

/// An RFC 3339 instant.
pub fn parse_at(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// A drift line on a page: past this many characters it is cut with `...`.
const PAGE_LINE_MAX: usize = 160;
/// A drift line in the digest.
const DIGEST_LINE_MAX: usize = 80;

/// The page of a `ticket_held` line: its reason, whole, or the model run's
/// silence. A bounced ticket pages nothing here: `ticket_bounced` did.
fn held_page(event: &Value, day: &str) -> Option<(String, String)> {
    let event_field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    if event.get("bounced").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let programme = event_field("programme")?;
    let ticket = event_field("ticket")?;
    let title = event_field("title").unwrap_or_else(|| ticket.clone());
    let why = event
        .get("reason")
        .and_then(Value::as_str)
        .map_or_else(|| "Its model run could not settle it.".into(), whole);
    let mut text = format!("HELD {programme}/{ticket} - {title}\n{why}");
    if let Some(event) = event_field("event") {
        text.push_str(&format!("\nclaude --resume {event}"));
    }
    // A dirty worktree is not the day's model-run hold: it keeps its own
    // page, as a line written before the classes does.
    let class = event_field("class");
    let identity = match event_field("reason") {
        Some(reason)
            if class
                .as_deref()
                .is_none_or(|class| class == ReasonClass::Dirty.word()) =>
        {
            format!("ticket_held {programme}/{ticket} {day} {reason}")
        }
        _ => format!("ticket_held {programme}/{ticket} {day}"),
    };
    Some((identity, text))
}

/// The page of a `ticket_bounced` line: every counted hold, then the command
/// that lifts it, alone on the last line and never cut.
fn bounced_page(event: &Value) -> Option<(String, String)> {
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    let programme = field("programme")?;
    let ticket = field("ticket")?;
    let key = field("event")?;
    let repo_key = field("repo_key").unwrap_or_default();
    let rearm = whole(event.get("rearm")?.as_str()?);
    let mut said = format!("BOUNCED {programme}/{ticket}");
    let holds = event.get("holds").and_then(Value::as_array);
    for (at, hold) in holds.into_iter().flatten().enumerate() {
        let part = |name: &str| hold.get(name).and_then(Value::as_str).map(whole);
        said.push_str(&format!(
            "\n{}. {} [{}] {}",
            at + 1,
            part("at").unwrap_or_default(),
            part("class").unwrap_or_else(|| "other".into()),
            part("reason").unwrap_or_default()
        ));
    }
    let stopped = format!("Held {HOLD_CAP} times, so it will not start again. To let it start:");
    let room = MAX_CONTENT.saturating_sub(stopped.len() + rearm.chars().count() + 2);
    let text = format!("{}\n{stopped}\n{rearm}", cut(&said, room));
    Some((format!("ticket_bounced {repo_key} {ticket} {key}"), text))
}

/// A field read whole, with no control character.
fn whole(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The page of a `hold_review` line: the hold's reason, its date, what its
/// branch holds unmerged, and what to edit. Its identity carries the map
/// repository's key, so two repositories' maps of one slug page apart.
fn hold_review_page(event: &Value) -> Option<(String, String)> {
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    // Each repository's work and the path to edit are read whole: never cut.
    let whole = |name: &str| {
        event
            .get(name)
            .and_then(Value::as_str)
            .map(|text| text.chars().filter(|c| !c.is_control()).collect::<String>())
    };
    let slug = field("programme")?;
    let ticket = field("ticket")?;
    let key = field("review_by")?;
    let repo_key = field("repo_key").unwrap_or_default();
    let label = field("programme_label").unwrap_or_else(|| slug.clone());
    let reason = field("reason").unwrap_or_else(|| "held".into());
    let person = event.get("person").and_then(Value::as_bool) == Some(true);
    let when = match key.as_str() {
        _ if person => "waits on you".to_string(),
        "unreadable" => "its hold date cannot be read".to_string(),
        day => format!("held past {day}"),
    };
    let choices = if person {
        "remove the hold, or close"
    } else {
        "set held_until = \"YYYY-MM-DD\", remove the hold, or close"
    };
    let mut text = format!(
        "HOLD REVIEW {label}/{ticket} - {when}\n{}",
        cut(&reason, PAGE_LINE_MAX)
    );
    if let Some(branch) = whole("branch") {
        // Never cut: each repository's unmerged work is what the person
        // decides on.
        text.push_str(&format!("\nbranch: {branch}"));
    }
    match whole("file") {
        Some(file) => text.push_str(&format!(
            "\nedit {file}: {choices}; push the edit to origin"
        )),
        None => text.push_str(&format!("\n{choices}; push the edit to origin")),
    }
    Some((
        format!("hold_review {repo_key} {slug} {ticket} {key}"),
        text,
    ))
}

/// The page of a `drift_contradicts` line (f116): the map paused, or held
/// with no pause, and the decision that lifts it.
fn drift_page(event: &Value, day: &str) -> Option<(String, String)> {
    let field = |name: &str| event.get(name).and_then(Value::as_str).map(clean);
    let programme = field("programme")?;
    let ticket = field("ticket")?;
    let line = cut(&format!("{ticket}: {}", drift_line(event)), PAGE_LINE_MAX);
    let mut text = match field("until") {
        Some(until) => format!(
            "PAUSED {programme} - drift contradicts the goal anchor\n{line}\ndecide: {until}"
        ),
        None => format!(
            "HELD {programme} - drift contradicts the goal anchor, no pause seen\n{line}\n\
add a pause to docs/programmes/{programme}/map.md, then remove it"
        ),
    };
    if let Some(run) = field("event") {
        text.push_str(&format!("\nclaude --resume {run}"));
    }
    Some((
        format!("drift_contradicts {programme}/{ticket} {day}"),
        text,
    ))
}

/// A drift event's `line`, whole, with no control character.
fn drift_line(event: &Value) -> String {
    event
        .get("line")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

/// `text` cut to `max` characters, the last three `...` when it was cut.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(3)).collect();
    format!("{kept}...")
}

/// A field copied from a log line: no control character (a newline would
/// forge a line of the page), at most [`FIELD_MAX`] characters.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(FIELD_MAX)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        parse_at("2026-12-08T18:00:00Z").expect("now")
    }

    fn drift(kind: &str, at: &str, until: Option<&str>, line: &str) -> Value {
        json!({"at": at, "kind": kind, "programme": "p", "ticket": "t1",
               "line": line, "until": until, "event": "r1"})
    }

    #[test]
    fn a_drift_contradicts_line_pages_paused_with_its_decision_and_a_missing_one_never_pages() {
        let at = "2026-12-08T10:00:00+00:00";
        let page = page_of(
            &drift(
                "drift_contradicts",
                at,
                Some("greenlift:p/d1"),
                "builds a hold",
            ),
            now(),
        )
        .expect("paged");
        assert_eq!(page.identity, "drift_contradicts p/t1 2026-12-08");
        assert_eq!(
            page.text,
            "PAUSED p - drift contradicts the goal anchor\nt1: builds a hold\ndecide: greenlift:p/d1\nclaude --resume r1"
        );
        let held = page_of(&drift("drift_contradicts", at, None, "x"), now()).expect("paged");
        assert_eq!(
            held.text,
            "HELD p - drift contradicts the goal anchor, no pause seen\nt1: x\n\
add a pause to docs/programmes/p/map.md, then remove it\nclaude --resume r1"
        );
        let long = page_of(
            &drift("drift_contradicts", at, None, &"y".repeat(200)),
            now(),
        )
        .expect("paged");
        let line = long.text.lines().nth(1).expect("line");
        assert_eq!(line.chars().count(), PAGE_LINE_MAX);
        assert!(line.ends_with("..."));
        assert!(long.text.lines().all(|line| line.chars().count() <= 160));
        let stale = drift("drift_contradicts", "2026-11-01T10:00:00+00:00", None, "x");
        assert_eq!(page_of(&stale, now()), None);
        assert_eq!(page_of(&drift("drift_missing", at, None, ""), now()), None);
        assert_eq!(page_of(&drift("left_missing", at, None, ""), now()), None);
        assert_eq!(page_of(&drift("left_hitl", at, None, ""), now()), None);
        let mut digest = DigestInput {
            day: "2026-12-08".into(),
            ..DigestInput::default()
        };
        digest.add_events(&[
            drift("drift_contradicts", at, None, "builds a hold"),
            drift("drift_missing", at, None, ""),
            drift("left_missing", at, None, ""),
        ]);
        digest.add_events(&[drift("drift_contradicts", at, Some("greenlift:p/d1"), "y")]);
        assert_eq!(
            digest.drift,
            [
                "p/t1 HELD, no pause: drift contradicts - builds a hold",
                "p/t1 PAUSED: drift contradicts - y"
            ]
        );
        assert_eq!(
            digest.unchecked,
            [
                "p/t1 no drift line; check the fold's answer",
                "p/t1 no left line; check the fold's answer"
            ]
        );
        assert!(digest.held.is_empty() && digest.other.is_empty());
        let text = digest_text(&digest);
        assert!(text.contains("drift (2): p/t1 HELD, no pause"), "{text}");
        assert!(text.contains("unchecked (2): p/t1 no drift line"), "{text}");
    }

    #[test]
    fn a_filed_hitl_ticket_reaches_the_digest_as_a_step_only_the_person_can_run() {
        let mut digest = DigestInput {
            day: "2026-12-08".into(),
            ..DigestInput::default()
        };
        digest.add_events(&[
            json!({"at": "2026-12-08T10:00:00+00:00", "kind": "left_hitl",
            "programme": "p", "ticket": "t1", "hitl": "t82"}),
        ]);
        assert_eq!(
            digest.held,
            ["p/t1: hitl ticket t82, only the person can run it"]
        );
    }

    #[test]
    fn a_stranded_hold_pages_the_line_to_paste_once_per_head_and_reason() {
        let held = |extra: &str, value: &str| {
            let mut event = json!({"at": "2026-12-08T17:00:00Z", "kind": "stranded_held",
                "repo": "greenlift", "branch": "chore/x", "head": "abc", "reason": "held: ask"});
            event[extra] = value.into();
            page_of(&event, now()).expect("page")
        };
        let github = held("url", "https://github.com/a/b/pull/1");
        assert_eq!(
            github.text,
            "HELD greenlift chore/x - held: ask\ngh pr view https://github.com/a/b/pull/1\n\
             remove the held: line (PR body or ticket Handoff) to release it"
        );
        assert_eq!(
            github.identity,
            "stranded_held greenlift chore/x abc held: ask"
        );
        let forgejo = held("url", "https://git.example.org/a/b/pulls/1");
        assert_eq!(
            forgejo.text,
            "HELD greenlift chore/x - held: ask\nhttps://git.example.org/a/b/pulls/1\n\
             remove the held: line (PR body or ticket Handoff) to release it"
        );
        assert_eq!(
            held("path", "/w/my tree").text,
            "HELD greenlift chore/x - held: ask\ngit -C '/w/my tree' status"
        );
        let several = json!({"at": "2026-12-08T17:00:00Z", "kind": "stranded_held",
            "repo": "greenlift", "branch": "chore/x", "head": "abc",
            "reason": "merge-after names several PRs: a#1, b#2",
            "url": "https://git.example.org/a/b/pulls/1"});
        let page = page_of(&several, now()).expect("page");
        assert!(page
            .text
            .ends_with("name one merged PR in its merge-after: line to release it"));
    }

    #[test]
    fn a_hold_review_pages_its_reason_branch_and_file_once_per_repository() {
        let review = |repo_key: &str, label: &str| {
            json!({"at": "2026-12-08T17:00:00Z", "kind": "hold_review",
                "repo_key": repo_key, "programme": "follow-ups", "programme_label": label,
                "ticket": "f210", "reason": "relaunch refused by tooling",
                "review_by": "2026-12-07", "person": false,
                "branch": "prog/follow-ups/f210 (greengate: 2 unmerged commits)",
                "file": "docs/programmes/follow-ups/f210.md"})
        };
        let page = page_of(&review("k1", "relais/follow-ups"), now()).expect("page");
        assert_eq!(page.identity, "hold_review k1 follow-ups f210 2026-12-07");
        assert_eq!(
            page.text,
            "HOLD REVIEW relais/follow-ups/f210 - held past 2026-12-07\n\
             relaunch refused by tooling\n\
             branch: prog/follow-ups/f210 (greengate: 2 unmerged commits)\n\
             edit docs/programmes/follow-ups/f210.md: set held_until = \"YYYY-MM-DD\", remove the hold, or close; push the edit to origin"
        );
        // A branch line past FIELD_MAX keeps every repository's work.
        let mut long = review("k1", "relais/follow-ups");
        let line = format!(
            "prog/follow-ups/{} (relais: 1 unmerged commit; greengate: none; amont: 3 unmerged commits)",
            "f210-".repeat(30)
        );
        long["branch"] = json!(line);
        let page = page_of(&long, now()).expect("page");
        assert!(
            page.text.contains("amont: 3 unmerged commits)"),
            "{}",
            page.text
        );
        // The same slug, ticket and date in another repository pages apart.
        let other = page_of(&review("k2", "greengate/follow-ups"), now()).expect("page");
        assert_ne!(other.identity, page.identity);
        assert!(other
            .text
            .starts_with("HOLD REVIEW greengate/follow-ups/f210"));
        let mut person = review("k1", "relais/follow-ups");
        person["person"] = json!(true);
        person["review_by"] = json!("person");
        let page = page_of(&person, now()).expect("page");
        assert!(page
            .text
            .starts_with("HOLD REVIEW relais/follow-ups/f210 - waits on you\n"));
        assert!(page
            .text
            .ends_with(": remove the hold, or close; push the edit to origin"));
    }

    #[test]
    fn an_unread_repository_pages_once_a_day() {
        let event = json!({"at": "2026-12-08T17:00:00Z", "kind": "stranded_unread",
            "repo": "greenlift", "reason": "board exit 1"});
        let page = page_of(&event, now()).expect("page");
        assert_eq!(page.identity, "stranded_unread greenlift 2026-12-08");
        assert_eq!(
            page.text,
            "STRANDED WORK UNREAD greenlift - board exit 1\n\
             greenlift programme stranded --dry-run --repo greenlift"
        );
    }

    #[test]
    fn a_stuck_bump_pages_its_ticket_its_wait_and_reap_once_per_bump() {
        let event = |at: &str| {
            json!({"at": at, "kind": "ticket_bump_stuck", "ticket": "relais:p/t1",
                "detail": "worktree budget (relais allows 0)", "at_ms": 7,
                "waited_ms": 7 * 3_600_000_u64 + 5})
        };
        let page = page_of(&event("2026-12-08T17:59:00Z"), now()).expect("page");
        assert_eq!(
            page.text,
            "BUMP WAITS relais:p/t1 - 7h, worktree budget (relais allows 0)\n\
             Free places go to other repositories until disk space is back.\n\
             List what can be freed; run it without --dry-run to free it:\n\
             greenlift programme reap --all --dry-run"
        );
        let later = page_of(&event("2026-12-08T18:00:00Z"), now()).expect("page");
        assert_eq!(page.identity, later.identity);
    }

    #[test]
    fn a_disk_low_event_pages_with_free_space_and_the_remedy() {
        let event = json!({"at": "2026-12-08T17:59:00Z", "kind": "disk_low", "mount": "/",
            "free_bytes": 10_u64 * 1024 * 1024 * 1024, "floor_bytes": 20_u64 * 1024 * 1024 * 1024});
        let page = page_of(&event, now()).expect("page");
        assert_eq!(page.identity, "disk_low 2026-12-08T17:59:00Z");
        assert!(page
            .text
            .starts_with("DISK LOW / - 10.0 GiB free, floor 20.0 GiB\n"));
        assert!(page
            .text
            .ends_with("Free space, or run: greenlift programme reap --all"));
    }

    #[test]
    fn a_failed_clone_pages_the_repository_the_reason_and_the_command() {
        let event = json!({"at": "2026-12-08T17:59:00Z", "kind": "repo_clone_failed",
            "repo": "beta", "reason": "not found",
            "command": "greenlift programme repos clone beta"});
        let page = page_of(&event, now()).expect("page");
        assert_eq!(page.identity, "repo_clone_failed beta 2026-12-08");
        assert_eq!(
            page.text,
            "CLONE FAILED beta - not found\nThe tickets that need it wait. It is tried again on its own; to try now:\ngreenlift programme repos clone beta"
        );
        let mut asked = event;
        asked["tried"] = json!("question");
        let page = page_of(&asked, now()).expect("page");
        assert!(page
            .text
            .starts_with("ORIGIN DOES NOT ANSWER beta - not found\n"));
    }

    fn held(at: &str, ticket: &str, event: &str) -> Value {
        json!({"at": at, "kind": "ticket_held", "programme": "p", "ticket": ticket,
               "title": "A title", "event": event})
    }

    #[test]
    fn a_held_ticket_pages_its_title_and_the_resume_command() {
        let page = page_of(&held("2026-12-08T10:00:00+00:00", "t1", "s-1"), now()).expect("page");
        assert_eq!(page.identity, "ticket_held p/t1 2026-12-08");
        assert_eq!(
            page.text,
            "HELD p/t1 - A title\nIts model run could not settle it.\nclaude --resume s-1"
        );
    }

    #[test]
    fn a_classed_hold_keeps_its_day_s_page_and_shows_its_reason_whole() {
        let classed = |at: &str, reason: &str, class: &str| {
            let mut event = held(at, "t1", "s-1");
            event["reason"] = json!(reason);
            event["class"] = json!(class);
            page_of(&event, now()).expect("page")
        };
        let long = format!("HELD secret {}END", "x".repeat(250));
        let first = classed("2026-12-08T10:00:00+00:00", &long, "secret");
        assert!(first.text.contains(&long), "{}", first.text);
        let second = classed("2026-12-08T11:00:00+00:00", "HELD sudo", "sudo");
        assert_eq!(first.identity, "ticket_held p/t1 2026-12-08");
        assert_eq!(first.identity, second.identity);
        let dirty = classed(
            "2026-12-08T11:00:00+00:00",
            "HELD dirty worktree /w",
            "dirty",
        );
        assert_ne!(dirty.identity, first.identity);
        let mut bounced = held("2026-12-08T11:00:00+00:00", "t1", "s-1");
        bounced["bounced"] = json!(true);
        assert_eq!(page_of(&bounced, now()), None);
    }

    #[test]
    fn a_bounce_pages_every_hold_then_the_command_and_is_listed_as_bounced() {
        let bounce = |key: &str| {
            let hold = |reason: &str| json!({"at": "2026-12-08T09:00:00Z", "class": "other", "reason": reason});
            let long = format!("{}END", "y".repeat(290));
            json!({"at": "2026-12-08T10:00:00+00:00", "kind": "ticket_bounced",
                "programme": "p", "repo_key": "k", "ticket": "t1", "event": key,
                "holds": [hold("one"), hold(&long), hold("three")],
                "rearm": "greenlift programme rearm p --held --ticket t1"})
        };
        let page = page_of(&bounce("c"), now()).expect("page");
        assert!(page.text.starts_with("BOUNCED p/t1\n1. "), "{}", page.text);
        assert!(page.text.contains("yEND\n3. "), "{}", page.text);
        assert!(page
            .text
            .ends_with("\ngreenlift programme rearm p --held --ticket t1"));
        let again = page_of(&bounce("f"), now()).expect("page");
        assert_ne!(page.identity, again.identity);
        let mut digest = DigestInput {
            day: "2026-12-08".into(),
            bounced: vec!["p/t1".into()],
            ..DigestInput::default()
        };
        let mut line = held("2026-12-08T10:00:00+00:00", "t1", "s-1");
        line["class"] = json!("secret");
        digest.add_events(&[bounce("c"), line]);
        let text = digest_text(&digest);
        assert!(text.contains("held (1): p/t1 bounced\n"), "{text}");
        assert!(text.contains("holds by class: secret 1\n"), "{text}");
        assert!(digest.other.is_empty());
    }

    #[test]
    fn a_dirty_worktree_hold_pages_its_reason_apart_from_the_model_run_hold() {
        let plain = held("2026-12-08T10:00:00+00:00", "t1", "s-1");
        let mut dirty = held("2026-12-08T11:00:00+00:00", "t1", "s-1");
        dirty["reason"] = json!("HELD dirty worktree /w: 2 files");
        let (plain, dirty) = (
            page_of(&plain, now()).expect("plain"),
            page_of(&dirty, now()).expect("dirty"),
        );
        assert_ne!(plain.identity, dirty.identity);
        assert_eq!(
            dirty.text,
            "HELD p/t1 - A title\nHELD dirty worktree /w: 2 files\nclaude --resume s-1"
        );
    }

    #[test]
    fn a_relaunch_held_the_same_day_has_the_same_identity() {
        let first = page_of(&held("2026-12-08T10:00:00+00:00", "t1", "s-1"), now()).expect("a");
        let second = page_of(&held("2026-12-08T17:00:00+00:00", "t1", "s-2"), now()).expect("b");
        assert_eq!(first.identity, second.identity);
        let next_day = page_of(
            &held("2026-12-09T01:00:00+00:00", "t1", "s-3"),
            parse_at("2026-12-09T02:00:00Z").expect("t"),
        )
        .expect("c");
        assert_ne!(first.identity, next_day.identity);
    }

    #[test]
    fn a_line_older_than_a_day_or_of_another_kind_is_not_paged() {
        assert!(page_of(&held("2026-12-07T17:59:00+00:00", "t1", "s"), now()).is_none());
        let budget = json!({"at": "2026-12-08T10:00:00+00:00", "kind": "budget_warn"});
        assert!(page_of(&budget, now()).is_none());
        let no_ticket = json!({"at": "2026-12-08T10:00:00+00:00", "kind": "ticket_held"});
        assert!(page_of(&no_ticket, now()).is_none());
    }

    #[test]
    fn bump_events_are_counted_in_the_digest_and_never_paged() {
        let mut digest = DigestInput {
            day: "2026-12-08".into(),
            ..DigestInput::default()
        };
        let lines: Vec<Value> = [
            "ticket_bumped",
            "ticket_unbumped",
            "ticket_bump_launched",
            "ticket_bump_failed",
        ]
        .iter()
        .map(|kind| {
            json!({"at": "2026-12-08T10:00:00+00:00", "kind": kind, "ticket": "r:p/t1",
                       "by": "person", "why": "w"})
        })
        .collect();
        for line in &lines {
            assert!(page_of(line, now()).is_none(), "{line}");
        }
        digest.add_events(&lines);
        assert!(digest.held.is_empty() && digest.stops.is_empty());
        assert_eq!(digest.other.len(), 4, "{:?}", digest.other);
    }

    fn wait_held(at: &str, event: &str) -> Value {
        json!({"at": at, "kind": "wait_held", "source": "root", "session": "s",
               "wait_at": 1_700_000_000, "run": "r", "event": event,
               "cwd": "/w/my dir", "reason": "needs a secret"})
    }

    #[test]
    fn a_held_wait_pages_once_per_wait_with_the_resume_command() {
        let first = page_of(&wait_held("2026-12-08T10:00:00+00:00", "wait:s:1"), now()).expect("a");
        assert_eq!(first.identity, "wait_held wait:s:1");
        assert_eq!(
            first.text,
            "HELD WAIT s - needs a secret\nIts wait run could not settle it; resume it once its process ends:\ncd '/w/my dir' && claude --resume s"
        );
        // Appended again on a later day (a lost store write): the same page.
        let again = page_of(
            &wait_held("2026-12-09T01:00:00+00:00", "wait:s:1"),
            parse_at("2026-12-09T02:00:00Z").expect("t"),
        )
        .expect("b");
        assert_eq!(again.identity, first.identity);
        // A second wait the same day is its own page.
        let second =
            page_of(&wait_held("2026-12-08T11:00:00+00:00", "wait:s:2"), now()).expect("c");
        assert_ne!(second.identity, first.identity);
        // Freshness reads the harvest's `at`, not the wait's own time.
        assert!(page_of(&wait_held("2026-12-07T17:59:00+00:00", "wait:s:1"), now()).is_none());
        let bare = json!({"at": "2026-12-08T10:00:00+00:00", "kind": "wait_held",
                          "session": "s", "event": "wait:s:3"});
        assert_eq!(
            page_of(&bare, now()).expect("d").text,
            "HELD WAIT s - held\nIts wait run could not settle it; resume it once its process ends:\nclaude --resume s"
        );
        let mut digest = DigestInput {
            day: "2026-12-08".into(),
            ..DigestInput::default()
        };
        digest.add_events(&[wait_held("2026-12-08T10:00:00+00:00", "wait:s:1")]);
        assert_eq!(digest.held, ["wait s"]);
        assert!(digest.other.is_empty());
    }

    #[test]
    fn each_kill_switch_trip_is_its_own_episode() {
        let trip = |at: &str| {
            json!({"at": at, "kind": "kill_switch_tripped", "source": "ceiling",
                   "reason": "daily spend USD 41.07 passed the USD 25.00 ceiling"})
        };
        let one = page_of(&trip("2026-12-08T04:12:12+00:00"), now()).expect("one");
        let two = page_of(&trip("2026-12-08T04:59:58+00:00"), now()).expect("two");
        assert_ne!(one.identity, two.identity);
        assert!(one.text.starts_with("STOPPED ceiling - daily spend"));
        assert!(one.text.ends_with("\ngreenlift orchestrator start"));
    }

    #[test]
    fn a_given_up_session_names_its_ticket_and_resume_command() {
        let line = json!({"at": "2026-12-08T10:00:00+00:00", "kind": "session_given_up",
            "source": "drive", "programme": "p", "ticket": "t2", "title": "Two",
            "session": "abc", "reason": "2 event runs failed"});
        let page = page_of(&line, now()).expect("page");
        assert_eq!(page.identity, "session_given_up abc 2026-12-08");
        assert_eq!(
            page.text,
            "GIVEN UP abc - 2 event runs failed\np/t2: Two\nclaude --resume abc"
        );
        let watch = json!({"at": "2026-12-08T10:00:00+00:00", "kind": "session_given_up",
            "source": "watch", "session": "def", "programmes": ["a", "b"],
            "reason": "resumed 3 times in 24 h"});
        assert!(page_of(&watch, now()).expect("w").text.contains("\na, b\n"));
    }

    #[test]
    fn a_newline_inside_a_field_cannot_forge_a_line() {
        let line = held("2026-12-08T10:00:00+00:00", "t1\n@everyone", "s");
        let page = page_of(&line, now()).expect("page");
        assert!(page.text.starts_with("HELD p/t1@everyone - "));
        assert_eq!(body(&page.text)["allowed_mentions"]["parse"], json!([]));
    }

    #[test]
    fn the_scan_keeps_a_torn_tail_and_flags_a_bad_line() {
        let bytes = b"{\"a\":1}\nnot json\n{\"b\":";
        let lines = scan(bytes, 0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].end, 8);
        assert!(lines[0].value.is_some());
        assert_eq!(lines[1].end, 17);
        assert!(lines[1].value.is_none());
        assert_eq!(end_of_complete(bytes), 17);
        assert!(scan(bytes, 17).is_empty());
    }

    #[test]
    fn a_replaced_file_is_read_from_zero() {
        let bytes = b"{\"a\":1}\n{\"b\":2}\n";
        let state = State {
            offset: 8,
            head: Some(head_hash(b"{\"a\":1}")),
            ..State::default()
        };
        assert_eq!(start_offset(&state, bytes), 8);
        let other = State {
            head: Some(head_hash(b"{\"z\":0}")),
            ..state.clone()
        };
        assert_eq!(start_offset(&other, bytes), 0);
        let shorter = State {
            offset: 99,
            ..state
        };
        assert_eq!(start_offset(&shorter, bytes), 0);
    }

    #[test]
    fn the_digest_is_due_once_after_eight_for_yesterday_only() {
        let at = |text: &str| parse_at(text).expect("at");
        let first = State::default();
        assert_eq!(digest_due(&first, at("2026-12-08T09:00:00Z"), 9), None);
        let done = State {
            digest_day: Some("2026-12-06".into()),
            ..State::default()
        };
        assert_eq!(digest_due(&done, at("2026-12-08T06:59:00Z"), 7), None);
        let day = NaiveDate::from_ymd_opt(2026, 12, 7);
        assert_eq!(digest_due(&done, at("2026-12-08T07:00:00Z"), 8), day);
        let posted = State {
            digest_day: Some("2026-12-07".into()),
            ..State::default()
        };
        assert_eq!(digest_due(&posted, at("2026-12-08T10:00:00Z"), 11), None);
        // Three missed days: only yesterday's.
        let missed = State {
            digest_day: Some("2026-12-03".into()),
            ..State::default()
        };
        assert_eq!(digest_due(&missed, at("2026-12-08T10:00:00Z"), 11), day);
        // Just after the UTC rollover, a local hour already past 8 (UTC+9).
        assert_eq!(
            digest_due(&posted, at("2026-12-09T00:01:00Z"), 9),
            NaiveDate::from_ymd_opt(2026, 12, 8)
        );
    }

    #[test]
    fn the_digest_text_lists_each_section_and_cuts_long_ones() {
        let mut input = DigestInput {
            day: "2026-12-07".into(),
            started: (0..12).map(|n| format!("p t{n}")).collect(),
            relayed: Some(4),
            spend: Some(DaySpend {
                spend_micros: 41_070_000,
                complete: false,
            }),
            ..DigestInput::default()
        };
        input.add_events(&[
            held("2026-12-07T10:00:00+00:00", "t1", "s"),
            held("2026-12-08T10:00:00+00:00", "t9", "s"),
            json!({"at": "2026-12-07T04:12:12+00:00", "kind": "kill_switch_tripped",
                       "source": "ceiling"}),
            json!({"at": "2026-12-07T05:00:00+00:00", "kind": "budget_warn"}),
        ]);
        let text = digest_text(&input);
        assert_eq!(
            text,
            "Digest for 2026-12-07 (00:00-24:00 UTC)\n\
             started (12): p t0, p t1, p t2, p t3, p t4, p t5, p t6, p t7, p t8, p t9 … and 2 more\n\
             closed (0): none\n\
             held (1): p/t1\n\
             given up (0): none\n\
             kill switch (1): ceiling at 04:12\n\
             resumed (0): none\n\
             relayed: 4\n\
             budget_warn: 1\n\
             attached, waiting or idle now (0): none\n\
             spend (notional, lower bound; a session's cost unknown): USD 41.07"
        );
        input.held = (0..400)
            .map(|n| format!("programme-{n}/ticket-{n}"))
            .collect();
        input.closed = input.held.clone();
        assert!(digest_text(&input).chars().count() <= MAX_CONTENT);
    }

    #[test]
    fn log_lines_are_read_for_their_day() {
        assert_eq!(
            pass_line("2026-12-07T10:00:00+00:00 launched t1 abc", "2026-12-07"),
            Some(("launched", "t1"))
        );
        assert_eq!(
            pass_line("2026-12-07T10:00:00+00:00 done t1", "2026-12-07"),
            Some(("done", "t1"))
        );
        assert_eq!(
            pass_line("2026-12-07T10:00:00+00:00 pass launched=1", "2026-12-07"),
            None
        );
        assert_eq!(
            pass_line(
                "2026-12-07T10:00:00+00:00 capacity ready=1 free=0 demand=0 cushion=1 launched=0",
                "2026-12-07"
            ),
            None
        );
        assert_eq!(
            pass_line("2026-12-08T10:00:00+00:00 done t1", "2026-12-07"),
            None
        );
        assert_eq!(
            slug_of_stem("0123456789ab-fleet-orchestrator"),
            "fleet-orchestrator"
        );
        assert_eq!(slug_of_stem("odd"), "odd");
        assert_eq!(
            resumed_line(
                "2026-12-07T10:00:00Z p resumed abc (p): pid 9 in /w tickets=t1",
                "2026-12-07"
            ),
            Some("p abc".into())
        );
        assert_eq!(
            resumed_line(
                "2026-12-07T10:00:00Z p freed abc: 1 claims tickets=-",
                "2026-12-07"
            ),
            None
        );
    }

    #[test]
    fn prune_drops_old_identities_and_spend() {
        let mut state = State::default();
        state
            .paged
            .insert("old".into(), "2026-12-05T10:00:00+00:00".into());
        state
            .paged
            .insert("new".into(), "2026-12-08T10:00:00+00:00".into());
        state.failed.insert("bad".into(), "not a date".into());
        state.spend_by_day.insert(
            "2026-12-06".into(),
            DaySpend {
                spend_micros: 1,
                complete: true,
            },
        );
        state.spend_by_day.insert(
            "2026-12-07".into(),
            DaySpend {
                spend_micros: 2,
                complete: true,
            },
        );
        state.prune(now());
        assert_eq!(state.paged.keys().collect::<Vec<_>>(), vec!["new"]);
        assert!(state.failed.is_empty());
        assert_eq!(
            state.spend_by_day.keys().collect::<Vec<_>>(),
            vec!["2026-12-07"]
        );
    }
}
