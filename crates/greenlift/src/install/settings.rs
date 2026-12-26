//! Wiring the live hook into `settings.json` (SPEC §3, §23).
//!
//! `greenlift install --claude` alone writes four owned files and never
//! reads or writes `settings.json` at all — that file is a person's own,
//! hand-maintained, and wiring a hook into it is a separate, explicit
//! ask (`--hooks`). This module plans and applies exactly that: one
//! greenlift handler on each of the seven targets named in
//! [`crate::hook::TARGETS`], appended into whatever is already there
//! rather than replacing it.
//!
//! `settings.json` is not a template with a marked block the way the
//! agent and skill files are — it is arbitrary JSON a person edits by
//! hand, and there is no comment syntax to hide a marker in. So instead
//! of a hash-checked block, every write goes through a byte-for-byte
//! round trip first: parse the file, re-render it with `serde_json`
//! (`preserve_order` is deliberately off — see the crate's `Cargo.toml`
//! — so keys always sort, which is also what keeps `canonical_json_hash`
//! stable), and compare. A file that already looks like that survives an
//! edit losslessly; a hand-formatted one does not, and rewriting it
//! anyway would bury the one line greenlift actually wants to add inside a
//! reformatting nobody asked for. So an unrenderable file is refused
//! outright: nothing is written, and the fragment greenlift would have
//! added is printed for a person to paste in by hand.
//!
//! "Byte for byte" means exactly that, with one stated exception: the
//! trailing newline, which `serde_json`'s pretty printer does not emit
//! and nearly every editor adds. A file whose only difference from the
//! canonical rendering is that one newline is accepted, and [`render_like`]
//! then writes the tail it arrived with, so the accepted difference stays
//! a difference greenlift does not make. A file with trailing blank lines, a
//! `\r\n` tail or anything else in that position is refused like any
//! other unrenderable file, because greenlift cannot write it back as it
//! found it.
//!
//! Ownership of an existing array entry is never inferred and nothing is
//! ever deleted at that granularity: greenlift recognises only the leaf
//! hook object whose `command` is its own absolute binary path, and adds
//! or removes exactly that leaf. An entry object greenlift's own matcher
//! would have created — same event, same matcher string — is joined:
//! greenlift's command is appended into its `hooks` array rather than being
//! duplicated beside it. An entry on a DIFFERENT matcher is not joined
//! and gets its own entry, because a matcher is a statement about which
//! tool calls a handler wants to see and greenlift's is not that author's
//! to widen: joining `Bash` would make their block fire greenlift on every
//! shell command, or make greenlift's matcher govern their handler. Either
//! way the entry stops saying what it said. And no entry is ever
//! deleted, whoever put it there and however empty it ends up: an entry
//! this program did not create is not its call to remove, and it cannot
//! tell "empty because I un-joined it" from "empty because someone else
//! left it that way" apart.
//!
//! One exception, a migration: the greenlift that ran native workers through
//! the hook (#171) installed its tool matcher as `Agent|Task|SendMessage`
//! (`LEGACY_TOOL_MATCHER`) and a handler on `WorktreeCreate`
//! (`RETIRED_EVENT`). The plugin does that work now and the matcher is
//! `Agent|Task` again. Left alone, an upgraded file would run `greenlift
//! hook` twice for one Agent call, and a `WorktreeCreate` handler with no
//! code behind it would break Claude Code's own isolated agents. So
//! install removes greenlift's command from an entry on the legacy matcher
//! and from every `WorktreeCreate` entry, and such an entry goes only
//! when greenlift's command was its one hook; another hook on it stays, and
//! so does every foreign entry.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Extra slack the derived `PreToolUse` handler timeout carries beyond
/// the arithmetic of the wait and the wire timeouts: process startup and
/// teardown around the hook binary itself, and scheduling jitter. Named
/// rather than folded into either budget, because it belongs to neither.
pub const HANDLER_TIMEOUT_MARGIN: Duration = Duration::from_secs(5);

/// A modest, explicit timeout for every handler that is not `PreToolUse`.
/// None of them can hold a tool call open — `hook::decide`'s module doc:
/// only `PreToolUse` still can — so none needs the derived budget below.
/// But an ABSENT `timeout` field waits indefinitely (300 s measured on
/// Claude Code 2.1.282, and nothing suggests that is a ceiling — SPEC
/// §23), so every handler greenlift installs carries one explicitly, this
/// one included.
pub const OTHER_HANDLER_TIMEOUT: Duration = Duration::from_secs(10);

/// The matcher greenlift installs on the three tool events: the Agent tool
/// and its legacy name `Task` (the harness still sends either).
pub const TOOL_MATCHER: &str = "Agent|Task";

/// The tool matcher a greenlift that ran native workers through the hook
/// installed (it added `SendMessage`), migrated away on install.
pub const LEGACY_TOOL_MATCHER: &str = "Agent|Task|SendMessage";

/// The event that greenlift installed a handler on for the same reason, and no
/// longer does: Claude Code makes its own worktrees again. Install removes
/// greenlift's command from it, uninstall too, and doctor reports it.
pub const RETIRED_EVENT: &str = "WorktreeCreate";

/// The `PreToolUse` handler timeout the installer must write so greenlift
/// always answers before the harness stops listening. An expired hook is
/// not a refusal — it is an admission nobody decided (SPEC §23) — so the
/// hook has to stop polling at its own deadline (`queue_wait`) with
/// enough of this budget left to withdraw its own request and print a
/// refusal: a connect, and two coordinator round trips (the admit that
/// gave up, and the withdraw that follows it), plus a stated margin for
/// everything around the hook binary itself that is not the arithmetic
/// of waiting.
///
/// Derived, not chosen: raising `queue_wait_secs` without raising this
/// cannot compile-and-ship (see the test beside this function).
pub fn derived_pretooluse_timeout(queue_wait: Duration) -> Duration {
    queue_wait
        + crate::ipc::CONNECT_TIMEOUT
        + 2 * crate::coordinator::REQUEST_TIMEOUT
        + HANDLER_TIMEOUT_MARGIN
}

/// The handler timeout, in whole seconds, [`apply_hooks`] must record for
/// one event: the derived budget for `PreToolUse`, the modest explicit one
/// for everything else. Not a match over an enum — `event` is a plain name
/// out of [`HOOK_TARGETS`], never a type this crate owns — so there is no
/// exhaustiveness concern to trade away here.
fn handler_timeout_secs(event: &str, queue_wait: Duration) -> u64 {
    if event == "PreToolUse" {
        derived_pretooluse_timeout(queue_wait).as_secs()
    } else {
        OTHER_HANDLER_TIMEOUT.as_secs()
    }
}

/// The seven live targets, paired with the matcher greenlift installs for
/// each. The three tool-scoped events get [`TOOL_MATCHER`]; the four
/// lifecycle events get no matcher at all, because they are not tool
/// calls. This is the SAME set of names as [`crate::hook::TARGETS`] —
/// never a second list to keep in step by hand — differing only in the
/// matcher column, which is where it parts company with the probe: the
/// handlers `hook::probe` writes (`hook::settings_document`) install no
/// matcher on any of the seven, deliberately, and the comment there says
/// why. Matched to `Agent` alone, a probe would record the top-level
/// spawn and nothing a subagent then does.
pub const HOOK_TARGETS: [(&str, Option<&str>); 7] = [
    ("PreToolUse", Some(TOOL_MATCHER)),
    ("PostToolUse", Some(TOOL_MATCHER)),
    ("PostToolUseFailure", Some(TOOL_MATCHER)),
    ("SubagentStart", None),
    ("SubagentStop", None),
    ("SessionStart", None),
    ("SessionEnd", None),
];

/// The exact command greenlift installs: the absolute path of the binary
/// that is running, never a bare name resolved from PATH — a command
/// not found exits 127, which lands in Claude Code's non-blocking
/// bucket, and enforcement would disappear with nothing to notice it.
pub fn hook_command(greenlift_binary: &Path) -> String {
    format!("{} hook", greenlift_binary.display())
}

/// What one target's plan says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEventAction {
    /// greenlift's command is already on this event, with the timeout
    /// currently required: nothing to do.
    Current,
    /// greenlift's command sits on an entry with the legacy tool matcher: it
    /// moves to the current matcher's entry.
    MigrateMatcher,
    /// greenlift's command sits on [`RETIRED_EVENT`], which greenlift no longer
    /// handles: it is removed.
    RemoveRetired,
    /// greenlift's command is already on this event, but its recorded
    /// `timeout` is absent or no longer covers `queue_wait_secs`: it is
    /// corrected in place, nothing else about the entry changes.
    CorrectTimeout,
    /// greenlift's hook is already on this event's entry, but runs a greenlift
    /// binary at another path (an older install, a moved binary): it is
    /// pointed at this binary in place rather than a second one joining it.
    UpdatePath,
    /// An entry already matches greenlift's matcher; its command joins that
    /// entry's `hooks` array.
    JoinExisting,
    /// No entry matches greenlift's matcher; a new entry is appended.
    NewEntry,
}

impl HookEventAction {
    pub fn changes_anything(self) -> bool {
        !matches!(self, HookEventAction::Current)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookEventPlan {
    pub event: &'static str,
    pub action: HookEventAction,
}

/// What planning the hook wiring found.
#[derive(Debug, Clone, PartialEq)]
pub enum HooksPlan {
    /// The file (or its absence) is safe to edit: here is what each of
    /// the seven targets needs, and whether the retired event is to go.
    Ready { events: Vec<HookEventPlan> },
    /// The file cannot be re-rendered byte for byte, so nothing will be
    /// written. `paste_block` is the fragment a person can merge in by
    /// hand — or, when [`crate::install::InstallRoot::plan_hooks`] found
    /// a greenlift command already recorded in another settings file the
    /// harness merges with this one (issue #94), a note that there is
    /// nothing to paste: the fix there is to remove the other one, not to
    /// add a second.
    Unrenderable { reason: String, paste_block: String },
}

impl HooksPlan {
    pub fn applicable_count(&self) -> usize {
        match self {
            HooksPlan::Ready { events } => events
                .iter()
                .filter(|plan| plan.action.changes_anything())
                .count(),
            HooksPlan::Unrenderable { .. } => 0,
        }
    }
}

/// The canonical rendering of a settings document: `serde_json`'s own
/// pretty printer, with `preserve_order` off so an object's keys always
/// come out sorted. This is deliberately the ONLY spelling greenlift ever
/// writes, so a file this crate wrote always round-trips on the next run.
pub fn render_canonical(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("a parsed JSON Value always re-serializes")
}

/// Whether re-rendering `value` reproduces `original` byte for byte,
/// allowing the single trailing newline `serde_json`'s pretty printer
/// does not emit and almost every editor adds — and nothing else in that
/// position. Trailing blank lines, a `\r\n` tail or trailing spaces all
/// fail here, because greenlift would write a different tail than it found,
/// and "nothing else changes" has to include the last byte of the file.
fn round_trips(original: &str, value: &Value) -> bool {
    let rendered = render_canonical(value);
    original == rendered || original.strip_suffix('\n') == Some(rendered.as_str())
}

/// The bytes to write for an edited document, with the same tail the
/// original arrived with: a file that ended in a newline gets one back,
/// a file that did not, does not, and an absent file is created the way
/// every other text file here is — with one. [`round_trips`] accepts
/// exactly these two tails, so this can always reproduce the one it saw.
pub fn render_like(original: Option<&str>, value: &Value) -> String {
    let rendered = render_canonical(value);
    match original {
        Some(text) if !text.ends_with('\n') => rendered,
        _ => format!("{rendered}\n"),
    }
}

/// The fragment greenlift would add, for a person to paste in by hand when
/// the file itself is refused. Shows every target greenlift installs,
/// exactly as [`apply_hooks`] would add it to an empty document.
fn paste_block(greenlift_binary: &Path, queue_wait: Duration) -> String {
    let mut value = serde_json::json!({});
    apply_hooks(&mut value, greenlift_binary, queue_wait);
    render_canonical(&value)
}

/// What a person editing a refused file by hand must also remove: the
/// wiring greenlift retired, which an install would have migrated. A
/// `WorktreeCreate` hook that prints no path stops Claude Code's own
/// isolated agents, so it is never left unmentioned. Empty when the file
/// shows none (judged on the parsed document, or on the text when it does
/// not parse).
fn retired_wiring_note(text: &str, value: Option<&Value>, command: &str) -> String {
    let (retired, legacy) = match value {
        Some(value) => (
            entries(value, RETIRED_EVENT)
                .iter()
                .any(entry_has_greenlift_hook),
            ["PreToolUse", "PostToolUse", "PostToolUseFailure"]
                .iter()
                .any(|event| {
                    entries(value, event).iter().any(|entry| {
                        entry_matcher(entry) == Some(LEGACY_TOOL_MATCHER)
                            && entry_has_greenlift_hook(entry)
                    })
                }),
        ),
        None => (
            text.contains(RETIRED_EVENT),
            text.contains(LEGACY_TOOL_MATCHER),
        ),
    };
    let mut steps = Vec::new();
    // greenlift's hooks already wired at another binary's path: pasting a
    // block would run every hook twice; the path is what changes.
    for recorded in value
        .map(|value| hooks_elsewhere(value, command))
        .unwrap_or_default()
    {
        steps.push(format!(
            "greenlift's hooks are already in this file, running `{recorded}`: replace that \
             command with `{command}` wherever it appears; nothing needs pasting (a second \
             set would run every hook twice)"
        ));
    }
    if retired {
        steps.push(format!(
            "remove greenlift's `{RETIRED_EVENT}` entry (greenlift no longer answers it, and a \
             `{RETIRED_EVENT}` hook that prints no path stops Claude Code's own isolated agents)"
        ));
    }
    if legacy {
        steps.push(format!(
            "remove the greenlift command from the `{LEGACY_TOOL_MATCHER}` entries (the block \
             below adds it back on `{TOOL_MATCHER}`)"
        ));
    }
    if steps.is_empty() {
        String::new()
    } else {
        format!(". By hand, also: {}", steps.join("; "))
    }
}

/// The commands of greenlift hooks on the events greenlift installs that run a
/// greenlift binary other than `command`'s.
fn hooks_elsewhere(value: &Value, command: &str) -> std::collections::BTreeSet<String> {
    target_names()
        .into_iter()
        .flat_map(|event| entries(value, event).iter())
        .filter_map(|entry| entry.get("hooks").and_then(Value::as_array))
        .flatten()
        .filter(|hook| is_greenlift_hook(hook))
        .filter_map(|hook| hook.get("command").and_then(Value::as_str))
        .filter(|recorded| *recorded != command)
        .map(str::to_string)
        .collect()
}

/// Plan the hook wiring against a settings document that may not exist
/// yet (`existing_text: None`) or may be invalid or unrenderable JSON.
/// `queue_wait` is the admission wait currently configured
/// (`policy::HookAdmissionSettings::queue_behaviour`'s bound, zero for
/// `RefuseImmediately`): what the `PreToolUse` timeout must cover.
pub fn plan_hooks(
    existing_text: Option<&str>,
    greenlift_binary: &Path,
    queue_wait: Duration,
) -> HooksPlan {
    let value: Value = match existing_text {
        None => serde_json::json!({}),
        Some(text) => match serde_json::from_str(text) {
            Ok(value) => value,
            Err(e) => {
                return HooksPlan::Unrenderable {
                    reason: format!(
                        "settings.json is not valid JSON: {e}{}",
                        retired_wiring_note(text, None, &hook_command(greenlift_binary))
                    ),
                    paste_block: paste_block(greenlift_binary, queue_wait),
                }
            }
        },
    };
    if let Some(text) = existing_text {
        if !round_trips(text, &value) {
            return HooksPlan::Unrenderable {
                reason: format!(
                    "settings.json cannot be re-rendered byte for byte (its key order, \
                     spacing or formatting differs from greenlift's canonical JSON writer); \
                     editing it here would bury the change in reformatting nobody asked \
                     for{}",
                    retired_wiring_note(text, Some(&value), &hook_command(greenlift_binary))
                ),
                // Hooks already wired elsewhere are repointed, not added to.
                paste_block: if hooks_elsewhere(&value, &hook_command(greenlift_binary)).is_empty()
                {
                    paste_block(greenlift_binary, queue_wait)
                } else {
                    String::new()
                },
            };
        }
    }
    HooksPlan::Ready {
        events: plan_events(&value, greenlift_binary, queue_wait),
    }
}

fn plan_events(value: &Value, greenlift_binary: &Path, queue_wait: Duration) -> Vec<HookEventPlan> {
    let command = hook_command(greenlift_binary);
    let mut plans: Vec<HookEventPlan> = HOOK_TARGETS
        .iter()
        .map(|(event, matcher)| HookEventPlan {
            event,
            action: event_action(
                value,
                event,
                *matcher,
                &command,
                handler_timeout_secs(event, queue_wait),
            ),
        })
        .collect();
    if entries(value, RETIRED_EVENT)
        .iter()
        .any(entry_has_greenlift_hook)
    {
        plans.push(HookEventPlan {
            event: RETIRED_EVENT,
            action: HookEventAction::RemoveRetired,
        });
    }
    plans
}

/// The entries already on one event's array, or none if the key, the
/// `hooks` object, or the event's own array is absent.
fn entries<'a>(value: &'a Value, event: &str) -> &'a [Value] {
    value
        .pointer(&format!("/hooks/{event}"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// The `matcher` an entry carries, `None` for an absent, null or
/// non-string matcher — the same thing Claude Code itself treats as "no
/// matcher, run for every tool".
fn entry_matcher(entry: &Value) -> Option<&str> {
    entry.get("matcher").and_then(Value::as_str)
}

/// Whether an entry's `hooks` array already carries a command hook with
/// exactly this command string.
fn entry_has_command(entry: &Value, command: &str) -> bool {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|hook| {
            hook.get("type").and_then(Value::as_str) == Some("command")
                && hook.get("command").and_then(Value::as_str) == Some(command)
        })
}

/// The `timeout` recorded on the leaf hook object whose command is
/// `command`, if that leaf exists anywhere in this event's entries.
/// `Some(None)` means the leaf exists but carries no `timeout` field at
/// all — the absent-timeout case a re-run must correct.
fn entry_command_timeout_secs(entries: &[Value], command: &str) -> Option<Option<u64>> {
    entries.iter().find_map(|entry| {
        entry
            .get("hooks")?
            .as_array()?
            .iter()
            .find(|hook| {
                hook.get("type").and_then(Value::as_str) == Some("command")
                    && hook.get("command").and_then(Value::as_str) == Some(command)
            })
            .map(|hook| hook.get("timeout").and_then(Value::as_u64))
    })
}

/// The leaf hook object whose command is `command`, mutably, wherever it
/// sits among this event's entries — for [`apply_hooks`] to correct its
/// `timeout` in place rather than pushing a duplicate.
fn entry_command_hook_mut<'a>(array: &'a mut [Value], command: &str) -> Option<&'a mut Value> {
    array.iter_mut().find_map(|entry| {
        entry
            .get_mut("hooks")?
            .as_array_mut()?
            .iter_mut()
            .find(|hook| {
                hook.get("type").and_then(Value::as_str) == Some("command")
                    && hook.get("command").and_then(Value::as_str) == Some(command)
            })
    })
}

/// What one event needs. An entry is greenlift's to join when its matcher
/// is the same string greenlift installs — see the module doc on why a
/// different matcher is not widened but gets its own entry.
fn event_action(
    value: &Value,
    event: &str,
    matcher: Option<&str>,
    command: &str,
    required_timeout_secs: u64,
) -> HookEventAction {
    let entries = entries(value, event);
    if matcher == Some(TOOL_MATCHER)
        && entries.iter().any(|entry| {
            entry_matcher(entry) == Some(LEGACY_TOOL_MATCHER) && entry_has_greenlift_hook(entry)
        })
    {
        return HookEventAction::MigrateMatcher;
    }
    if let Some(recorded) = entry_command_timeout_secs(entries, command) {
        return if recorded == Some(required_timeout_secs) {
            HookEventAction::Current
        } else {
            HookEventAction::CorrectTimeout
        };
    }
    if entries
        .iter()
        .any(|entry| entry_matcher(entry) == matcher && entry_has_greenlift_hook(entry))
    {
        return HookEventAction::UpdatePath;
    }
    if entries.iter().any(|entry| entry_matcher(entry) == matcher) {
        HookEventAction::JoinExisting
    } else {
        HookEventAction::NewEntry
    }
}

/// Apply the wiring in place: join greenlift's command into a matching
/// entry, append a fresh entry, or correct an already-present entry's
/// `timeout`, for every event that is not already current. Returns the
/// events actually changed, in target order.
///
/// Never called on a document that has not just been confirmed to round
/// trip — the caller re-checks that at write time, the same way the file
/// install re-checks its own markers between plan and apply (C9).
pub fn apply_hooks(
    value: &mut Value,
    greenlift_binary: &Path,
    queue_wait: Duration,
) -> Vec<&'static str> {
    let command = hook_command(greenlift_binary);
    let mut changed = Vec::new();
    for (event, matcher) in HOOK_TARGETS {
        let required = handler_timeout_secs(event, queue_wait);
        let array = value
            .as_object_mut()
            .expect("a JSON document is always an object at its root here")
            .entry("hooks")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .expect("`hooks` is always an object")
            .entry(event)
            .or_insert_with(|| serde_json::json!([]))
            .as_array_mut()
            .expect("an event's hooks are always an array");
        let migrated = matcher == Some(TOOL_MATCHER)
            && drop_greenlift_hooks(array, |entry| {
                entry_matcher(entry) == Some(LEGACY_TOOL_MATCHER)
            });
        if migrated {
            changed.push(event);
        }
        if let Some(hook) = entry_command_hook_mut(array, &command) {
            let recorded = hook.get("timeout").and_then(Value::as_u64);
            if recorded != Some(required) {
                hook["timeout"] = serde_json::json!(required);
                if !migrated {
                    changed.push(event);
                }
            }
            continue;
        }
        // greenlift's hook at another binary's path: pointed at this one.
        let elsewhere = array
            .iter_mut()
            .filter(|entry| entry_matcher(entry) == matcher)
            .find_map(|entry| {
                entry
                    .get_mut("hooks")?
                    .as_array_mut()?
                    .iter_mut()
                    .find(|hook| is_greenlift_hook(hook))
            });
        if let Some(hook) = elsewhere {
            hook["command"] = Value::String(command.clone());
            hook["timeout"] = serde_json::json!(required);
            if !migrated {
                changed.push(event);
            }
            continue;
        }
        let joined = array
            .iter_mut()
            .find(|entry| entry_matcher(entry) == matcher);
        let hook_object =
            serde_json::json!({"type": "command", "command": command, "timeout": required});
        match joined {
            Some(entry) => {
                entry
                    .get_mut("hooks")
                    .and_then(Value::as_array_mut)
                    .expect("a matching entry always carries a `hooks` array")
                    .push(hook_object);
            }
            None => {
                let mut new_entry = serde_json::json!({"hooks": [hook_object]});
                if let Some(matcher) = matcher {
                    new_entry["matcher"] = Value::String(matcher.to_string());
                }
                array.push(new_entry);
            }
        }
        if !migrated {
            changed.push(event);
        }
    }
    if drop_retired_event(value) {
        changed.push(RETIRED_EVENT);
    }
    changed
}

/// Remove greenlift's command from every entry on [`RETIRED_EVENT`]; an entry
/// that held nothing else goes with it, and so does the event's array once
/// nothing is left in it. Returns whether any entry held the command.
fn drop_retired_event(value: &mut Value) -> bool {
    let Some(hooks) = value.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };
    let Some(array) = hooks.get_mut(RETIRED_EVENT).and_then(Value::as_array_mut) else {
        return false;
    };
    let removed = drop_greenlift_hooks(array, |_| true);
    if removed && array.is_empty() {
        hooks.remove(RETIRED_EVENT);
    }
    removed
}

fn is_command_hook(hook: &Value, command: &str) -> bool {
    hook.get("type").and_then(Value::as_str) == Some("command")
        && hook.get("command").and_then(Value::as_str) == Some(command)
}

/// Remove exactly what [`apply_hooks`] would have added: the leaf hook
/// object whose command is greenlift's own, wherever it sits, on the current
/// tool matcher or the legacy one, and on the retired event. Entry objects
/// and event arrays are never deleted, whatever they are left holding —
/// an entry greenlift did not create is not its call to remove, and it
/// cannot tell an entry it emptied apart from one that was already empty
/// before it ever touched the file. Returns the events actually changed.
pub fn remove_hooks(value: &mut Value, greenlift_binary: &Path) -> Vec<&'static str> {
    let command = hook_command(greenlift_binary);
    let mut changed = Vec::new();
    let events = target_names().into_iter().chain([RETIRED_EVENT]);
    for event in events {
        let Some(array) = value
            .pointer_mut(&format!("/hooks/{event}"))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        let mut touched = false;
        for entry in array.iter_mut() {
            // The retired wiring is greenlift's whatever path wrote it.
            let retired =
                event == RETIRED_EVENT || entry_matcher(entry) == Some(LEGACY_TOOL_MATCHER);
            let Some(hooks) = entry.get_mut("hooks").and_then(Value::as_array_mut) else {
                continue;
            };
            let before = hooks.len();
            hooks.retain(|hook| {
                !(is_command_hook(hook, &command) || (retired && is_greenlift_hook(hook)))
            });
            if hooks.len() != before {
                touched = true;
            }
        }
        if touched {
            changed.push(event);
        }
    }
    changed
}

/// What one target's removal plan says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookRemovalAction {
    /// greenlift's command is on this event; it would be removed.
    WouldRemove,
    /// greenlift's command is not on this event; nothing to do.
    NotPresent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRemovalPlan {
    pub event: &'static str,
    pub action: HookRemovalAction,
}

/// What planning `greenlift uninstall --claude --hooks` found. Shares
/// [`HooksPlan::Unrenderable`]'s reasoning: removing the leaf command
/// still rewrites the file, so a file that cannot be re-rendered
/// byte-for-byte is refused exactly the same way an install would be.
#[derive(Debug, Clone, PartialEq)]
pub enum HooksRemovalPlan {
    Ready { events: Vec<HookRemovalPlan> },
    Unrenderable { reason: String },
}

impl HooksRemovalPlan {
    pub fn applicable_count(&self) -> usize {
        match self {
            HooksRemovalPlan::Ready { events } => events
                .iter()
                .filter(|plan| plan.action == HookRemovalAction::WouldRemove)
                .count(),
            HooksRemovalPlan::Unrenderable { .. } => 0,
        }
    }
}

/// Plan removing greenlift's own hook commands from a settings document.
/// An absent file has nothing to remove — it is `Ready` with every
/// target `NotPresent`, never treated as an error.
pub fn plan_removal(existing_text: Option<&str>, greenlift_binary: &Path) -> HooksRemovalPlan {
    let value: Value = match existing_text {
        None => serde_json::json!({}),
        Some(text) => match serde_json::from_str(text) {
            Ok(value) => value,
            Err(e) => {
                return HooksRemovalPlan::Unrenderable {
                    reason: format!("settings.json is not valid JSON: {e}"),
                }
            }
        },
    };
    if let Some(text) = existing_text {
        if !round_trips(text, &value) {
            return HooksRemovalPlan::Unrenderable {
                reason: "settings.json cannot be re-rendered byte for byte, so removing \
                         greenlift's hook here would bury the change in reformatting nobody \
                         asked for; remove the greenlift command by hand instead"
                    .to_string(),
            };
        }
    }
    let command = hook_command(greenlift_binary);
    let events = target_names()
        .into_iter()
        .chain([RETIRED_EVENT])
        .map(|event| HookRemovalPlan {
            event,
            action: if entries(&value, event).iter().any(|entry| {
                entry_has_command(entry, &command)
                    || ((event == RETIRED_EVENT
                        || entry_matcher(entry) == Some(LEGACY_TOOL_MATCHER))
                        && entry_has_greenlift_hook(entry))
            }) {
                HookRemovalAction::WouldRemove
            } else {
                HookRemovalAction::NotPresent
            },
        })
        .collect();
    HooksRemovalPlan::Ready { events }
}

/// The set of event names [`HOOK_TARGETS`] installs must never drift
/// from the set [`crate::hook::TARGETS`] probes: they are read out of
/// two different places for two different reasons (SPEC criteria), and
/// nothing compiles that check for a reader — only a test does.
pub fn target_names() -> Vec<&'static str> {
    HOOK_TARGETS.iter().map(|(event, _)| *event).collect()
}

/// Every settings file Claude Code merges into one hook configuration
/// (issue #94, measured on 2.1.282), in the order this crate lists them:
/// the project's own `.claude/settings.json`, the project's
/// `.claude/settings.local.json`, then the user's `~/.claude/settings.json`.
/// Merged, not overridden — a handler recorded in more than one of these
/// fires more than once on every spawn — so a reader has to look at all of
/// them rather than stop at the first match. Shared by `doctor`'s
/// `hook-live`/`hook-timeout` findings and this module's own duplicate
/// check before an install writes a second handler.
pub fn settings_candidates(roots: MergedRoots<'_>) -> Vec<(&'static str, PathBuf)> {
    let mut candidates = Vec::new();
    if let Some(project) = roots.project {
        candidates.push((
            "project settings.json",
            project.join(".claude").join("settings.json"),
        ));
        candidates.push((
            "project settings.local.json",
            project.join(".claude").join("settings.local.json"),
        ));
    }
    if let Some(home) = roots.home {
        candidates.push((
            "user settings.json",
            home.join(".claude").join("settings.json"),
        ));
    }
    // A project inside the home directory, or a scope whose two roots
    // coincide, names the same file twice — and a duplicate in the list
    // reads as two handlers, which is exactly the finding this list
    // feeds. Deduplicated on the path, keeping the first label.
    let mut seen = std::collections::BTreeSet::new();
    candidates.retain(|(_, path)| seen.insert(path.clone()));
    candidates
}

/// The roots Claude Code merges settings from, named so the two cannot be
/// passed the wrong way round.
///
/// Both are independent of which scope an install WRITES to: the harness
/// merges the project's files and the user's regardless, so a `--user`
/// install still has to look at the project's (issue #94 was exactly this
/// — deriving one root from the install target meant a user-scope install
/// checked the home directory twice and the project never).
#[derive(Debug, Clone, Copy)]
pub struct MergedRoots<'a> {
    /// The directory the command was invoked in — NOT derived from where
    /// an install writes: for a project install the scope's own "home" IS
    /// the project root, so deriving either root from the target pointed
    /// one of them at the wrong place depending on scope (#94).
    pub project: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

/// The `PreToolUse` command greenlift itself would have recorded: a
/// `{"type":"command","command":"…"}` hook whose command ends in
/// ` hook` — the exact shape [`apply_hooks`] writes, read back rather than
/// reconstructed, so this never drifts from what install actually does.
/// `PreToolUse` is the only phase that can still refuse a tool call
/// (`hook::decide`'s module doc), so it is the only one worth exercising.
pub(crate) fn recorded_hook_command(settings_text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(settings_text).ok()?;
    let entries = value.pointer("/hooks/PreToolUse")?.as_array()?;
    entries.iter().find_map(|entry| {
        entry.get("hooks")?.as_array()?.iter().find_map(|hook| {
            if hook.get("type")?.as_str()? != "command" {
                return None;
            }
            let command = hook.get("command")?.as_str()?;
            command
                .trim_end()
                .ends_with(" hook")
                .then(|| command.to_string())
        })
    })
}

/// The `timeout` recorded on the same `PreToolUse` leaf
/// [`recorded_hook_command`] finds — `Some(None)` when the leaf exists
/// but carries no `timeout` field at all, which a settings file written
/// before `timeout` existed leaves exactly that way.
pub(crate) fn recorded_pretooluse_timeout_secs(settings_text: &str) -> Option<Option<u64>> {
    let value: Value = serde_json::from_str(settings_text).ok()?;
    let entries = value.pointer("/hooks/PreToolUse")?.as_array()?;
    entries.iter().find_map(|entry| {
        entry.get("hooks")?.as_array()?.iter().find_map(|hook| {
            if hook.get("type")?.as_str()? != "command" {
                return None;
            }
            let command = hook.get("command")?.as_str()?;
            command
                .trim_end()
                .ends_with(" hook")
                .then(|| hook.get("timeout").and_then(Value::as_u64))
        })
    })
}

/// Whether a settings file's greenlift wiring is the current set: a greenlift
/// command on the current tool matcher of `PreToolUse` and none on the
/// legacy one, and none on the retired `WorktreeCreate`. The command is
/// read back the way [`recorded_hook_command`] reads it. False for a file
/// an older greenlift wrote, which `greenlift install --claude` migrates.
pub(crate) fn wiring_is_current(settings_text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(settings_text) else {
        return false;
    };
    let greenlift_on = |event: &str, matcher: Option<&str>| {
        entries(&value, event)
            .iter()
            .filter(|entry| entry_matcher(entry) == matcher)
            .any(entry_has_greenlift_hook)
    };
    greenlift_on("PreToolUse", Some(TOOL_MATCHER))
        && !greenlift_on("PreToolUse", Some(LEGACY_TOOL_MATCHER))
        && !entries(&value, RETIRED_EVENT)
            .iter()
            .any(entry_has_greenlift_hook)
}

fn entry_has_greenlift_hook(entry: &Value) -> bool {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(is_greenlift_hook)
}

/// Whether a leaf hook is greenlift's, wherever its binary was when it was
/// written: a command hook running a program named `greenlift` with the
/// single argument `hook`. The retired wiring is matched this way, not by
/// the running binary's path, so a greenlift that moved since #171 wired the
/// file still finds and removes what it left.
fn is_greenlift_hook(hook: &Value) -> bool {
    hook.get("type").and_then(Value::as_str) == Some("command")
        && hook
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(is_greenlift_hook_command)
}

fn is_greenlift_hook_command(command: &str) -> bool {
    let mut words = command.split_whitespace();
    let (Some(program), Some("hook"), None) = (words.next(), words.next(), words.next()) else {
        return false;
    };
    // `relais` is greenlift's earlier name: the hooks it wired are ours to
    // rewrite, or `greenlift install` would leave a second hook firing.
    Path::new(program.trim_matches('"'))
        .file_name()
        .is_some_and(|name| name == "greenlift" || name == "relais")
}

/// Remove every greenlift hook (any path) from the entries `applies` to; an
/// entry left empty goes with it. Returns whether any was removed.
fn drop_greenlift_hooks(array: &mut Vec<Value>, applies: impl Fn(&Value) -> bool) -> bool {
    let mut removed = false;
    array.retain_mut(|entry| {
        if !applies(entry) || !entry_has_greenlift_hook(entry) {
            return true;
        }
        removed = true;
        let Some(hooks) = entry.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        hooks.retain(|hook| !is_greenlift_hook(hook));
        !hooks.is_empty()
    });
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::TARGETS;

    fn binary() -> &'static Path {
        Path::new("/opt/greenlift/bin/greenlift")
    }

    #[test]
    fn recorded_hook_command_finds_a_pretooluse_greenlift_command_and_ignores_others() {
        let settings = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Bash", "hooks": [{"type": "command", "command": "/usr/bin/lint"}]},
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": "/opt/greenlift/bin/greenlift hook --probe --record /tmp/x"},
                        {"type": "command", "command": "/opt/greenlift/bin/greenlift hook"}
                    ]}
                ]
            }
        })
        .to_string();
        assert_eq!(
            recorded_hook_command(&settings),
            Some("/opt/greenlift/bin/greenlift hook".to_string())
        );
    }

    #[test]
    fn recorded_hook_command_is_none_without_a_plain_hook_invocation() {
        let settings = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"hooks": [{"type": "command", "command": "/opt/greenlift/bin/greenlift hook --probe --record /tmp/x"}]}
                ]
            }
        })
        .to_string();
        assert_eq!(recorded_hook_command(&settings), None);
        assert_eq!(recorded_hook_command("{}"), None);
        assert_eq!(recorded_hook_command("not json"), None);
    }

    #[test]
    fn recorded_pretooluse_timeout_secs_reads_the_same_leaf_recorded_hook_command_does() {
        let settings = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": "/opt/greenlift/bin/greenlift hook", "timeout": 19}
                    ]}
                ]
            }
        })
        .to_string();
        assert_eq!(recorded_pretooluse_timeout_secs(&settings), Some(Some(19)));
    }

    /// An entry an older greenlift wrote, before `timeout` existed, carries
    /// no such field at all: distinguished from "no greenlift command
    /// recorded" (`None`) by `Some(None)`.
    #[test]
    fn recorded_pretooluse_timeout_secs_is_some_none_for_an_older_entry_with_no_field() {
        let settings = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": "/opt/greenlift/bin/greenlift hook"}
                    ]}
                ]
            }
        })
        .to_string();
        assert_eq!(recorded_pretooluse_timeout_secs(&settings), Some(None));
        assert_eq!(recorded_pretooluse_timeout_secs("{}"), None);
    }

    /// The three files the harness merges, in order, with the user scope
    /// included only when a home directory is given — a project-scope
    /// caller with no resolvable `$HOME` must not be refused over it.
    #[test]
    fn settings_candidates_lists_project_then_local_then_user_when_home_is_given() {
        let repo = Path::new("/repo");
        let home = Path::new("/home/dev");
        let candidates = settings_candidates(MergedRoots {
            project: Some(repo),
            home: Some(home),
        });
        assert_eq!(
            candidates,
            vec![
                (
                    "project settings.json",
                    repo.join(".claude").join("settings.json")
                ),
                (
                    "project settings.local.json",
                    repo.join(".claude").join("settings.local.json")
                ),
                (
                    "user settings.json",
                    home.join(".claude").join("settings.json")
                ),
            ]
        );
        assert_eq!(
            settings_candidates(MergedRoots {
                project: Some(repo),
                home: None
            })
            .len(),
            2
        );
    }

    #[test]
    fn the_installed_target_set_matches_the_probes_target_set() {
        let mut installed = target_names();
        installed.sort();
        let mut probed: Vec<&str> = TARGETS.to_vec();
        probed.sort();
        assert_eq!(
            installed, probed,
            "install and the compatibility record must name the same seven targets"
        );
    }

    #[test]
    fn tool_scoped_events_are_matched_to_the_agent_tool_and_its_legacy_name() {
        for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            let (_, matcher) = HOOK_TARGETS.iter().find(|(e, _)| *e == event).unwrap();
            assert_eq!(*matcher, Some("Agent|Task"), "{event}");
        }
        for event in [
            "SubagentStart",
            "SubagentStop",
            "SessionStart",
            "SessionEnd",
        ] {
            let (_, matcher) = HOOK_TARGETS.iter().find(|(e, _)| *e == event).unwrap();
            assert_eq!(*matcher, None, "{event} must install with no matcher");
        }
    }

    #[test]
    fn planning_an_absent_file_wants_all_seven_as_new_entries() {
        let plan = plan_hooks(None, binary(), Duration::from_secs(2));
        let HooksPlan::Ready { events } = plan else {
            panic!("an absent file is always renderable");
        };
        assert_eq!(events.len(), 7);
        assert!(events.iter().all(|e| e.action == HookEventAction::NewEntry));
    }

    #[test]
    fn applying_then_planning_again_finds_nothing_left_to_do() {
        let mut value = serde_json::json!({});
        let changed = apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert_eq!(changed.len(), 7, "{changed:?}");
        let rendered = render_canonical(&value);
        let plan = plan_hooks(Some(&rendered), binary(), Duration::from_secs(2));
        let HooksPlan::Ready { events } = plan else {
            panic!("greenlift's own canonical rendering always round-trips: {rendered}");
        };
        assert!(
            events.iter().all(|e| e.action == HookEventAction::Current),
            "a re-run over what greenlift itself wrote must be a no-op: {events:?}"
        );
    }

    #[test]
    fn a_foreign_hook_on_the_same_event_is_joined_not_duplicated_beside() {
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [{"type": "command", "command": "/usr/bin/someone-elses-tool"}]}
                ]
            }
        });
        let plan = plan_events(&value, binary(), Duration::from_secs(2));
        let pre = plan.iter().find(|e| e.event == "PreToolUse").unwrap();
        assert_eq!(pre.action, HookEventAction::JoinExisting);

        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        let entries = value["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(
            entries.len(),
            1,
            "joined into the existing block, not a second one beside it: {entries:?}"
        );
        let hooks = entries[0]["hooks"].as_array().unwrap();
        assert_eq!(hooks.len(), 2, "{hooks:?}");
        assert!(hooks
            .iter()
            .any(|h| h["command"] == "/usr/bin/someone-elses-tool"));
        assert!(hooks.iter().any(|h| h["command"] == hook_command(binary())));
    }

    #[test]
    fn a_different_matcher_on_the_same_event_gets_its_own_entry() {
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Bash", "hooks": [{"type": "command", "command": "/usr/bin/lint-bash"}]}
                ]
            }
        });
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        let entries = value["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(
            entries.len(),
            2,
            "a different matcher is not greenlift's to join: {entries:?}"
        );
    }

    #[test]
    fn uninstall_removes_only_the_leaf_command_never_the_entry() {
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": "/usr/bin/someone-elses-tool"},
                        {"type": "command", "command": hook_command(binary())}
                    ]}
                ]
            }
        });
        let changed = remove_hooks(&mut value, binary());
        assert_eq!(changed, vec!["PreToolUse"]);
        let entries = value["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(entries.len(), 1, "the foreign entry object survives");
        let hooks = entries[0]["hooks"].as_array().unwrap();
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0]["command"], "/usr/bin/someone-elses-tool");
    }

    #[test]
    fn uninstall_never_deletes_an_entry_it_leaves_empty() {
        // A foreign entry whose hooks array was already empty before
        // greenlift joined it: after un-joining, greenlift's own command is
        // gone but the entry — empty exactly as its author left it — is
        // not swept away, because greenlift cannot tell "I emptied this"
        // from "this was always empty" apart, and only the first would
        // ever be its call.
        let mut value = serde_json::json!({
            "hooks": {
                "SessionStart": [
                    {"hooks": [{"type": "command", "command": hook_command(binary())}]}
                ]
            }
        });
        remove_hooks(&mut value, binary());
        let entries = value["hooks"]["SessionStart"].as_array().unwrap();
        assert_eq!(
            entries.len(),
            1,
            "the entry object is left in place: {entries:?}"
        );
        assert!(entries[0]["hooks"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_hand_formatted_file_is_refused_rather_than_rewritten() {
        let hand_written = "{\n  \"hooks\": {\n    \"PreToolUse\":[]\n  }\n}\n";
        let plan = plan_hooks(Some(hand_written), binary(), Duration::from_secs(2));
        let HooksPlan::Unrenderable {
            reason,
            paste_block,
        } = plan
        else {
            panic!("mismatched spacing must be refused: {plan:?}");
        };
        assert!(reason.contains("re-rendered"), "{reason}");
        assert!(paste_block.contains("PreToolUse"), "{paste_block}");
    }

    /// The one tolerated difference and its boundary. A file that is
    /// greenlift's canonical rendering plus the newline nearly every editor
    /// adds is accepted, and is written back WITH that newline; the same
    /// rendering with no newline is also accepted, and written back
    /// without one. Anything else in that position — a blank line, a
    /// `\r\n` tail — is refused, because greenlift would give the file a
    /// tail it did not have, and this module promises it changes nothing
    /// it was not asked to.
    #[test]
    fn the_trailing_newline_is_the_only_tolerated_difference_and_is_preserved() {
        let mut value = serde_json::json!({});
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        let canonical = render_canonical(&value);

        let with_newline = format!("{canonical}\n");
        assert!(
            matches!(
                plan_hooks(Some(&with_newline), binary(), Duration::from_secs(2)),
                HooksPlan::Ready { .. }
            ),
            "a trailing newline is accepted"
        );
        assert_eq!(
            render_like(Some(&with_newline), &value),
            with_newline,
            "and written back with it"
        );

        assert!(
            matches!(
                plan_hooks(Some(&canonical), binary(), Duration::from_secs(2)),
                HooksPlan::Ready { .. }
            ),
            "no trailing newline is accepted too"
        );
        assert_eq!(
            render_like(Some(&canonical), &value),
            canonical,
            "and written back without one: greenlift does not add a tail it did not find"
        );

        for (label, text) in [
            ("a trailing blank line", format!("{canonical}\n\n")),
            ("a CRLF tail", format!("{canonical}\r\n")),
            ("trailing spaces", format!("{canonical}\n  ")),
        ] {
            assert!(
                matches!(
                    plan_hooks(Some(&text), binary(), Duration::from_secs(2)),
                    HooksPlan::Unrenderable { .. }
                ),
                "{label} must be refused: greenlift cannot write that tail back"
            );
        }

        // An absent file is created the way every other text file here
        // is: with a trailing newline.
        assert_eq!(render_like(None, &value), format!("{canonical}\n"));
    }

    #[test]
    fn invalid_json_is_refused_with_a_reason_naming_the_parse_error() {
        let plan = plan_hooks(Some("not json {{{"), binary(), Duration::from_secs(2));
        let HooksPlan::Unrenderable { reason, .. } = plan else {
            panic!("invalid JSON must be refused");
        };
        assert!(reason.contains("not valid JSON"), "{reason}");
    }

    #[test]
    fn the_canonical_renderer_sorts_keys_because_preserve_order_is_off() {
        let value = serde_json::json!({"z": 1, "a": 2});
        let rendered = render_canonical(&value);
        assert!(
            rendered.find("\"a\"").unwrap() < rendered.find("\"z\"").unwrap(),
            "keys must come out sorted, not in insertion order: {rendered}"
        );
    }

    #[test]
    fn the_command_is_always_the_binarys_absolute_path_never_a_bare_name() {
        assert_eq!(
            hook_command(Path::new("/opt/greenlift/bin/greenlift")),
            "/opt/greenlift/bin/greenlift hook"
        );
    }

    /// The derived formula covers the wait plus every wire timeout the
    /// hook's own polling can spend, plus a margin — for the SHIPPED
    /// defaults, not a hand-picked example. Reads the live constants
    /// rather than hardcoding a number, so raising `queue_wait_secs`'s
    /// default without raising this cannot compile-and-ship: the
    /// inequality is checked against whatever those constants currently
    /// are, not a snapshot of them.
    #[test]
    fn the_derived_pretooluse_timeout_covers_the_shipped_default_wait() {
        let queue_wait = Duration::from_secs(greenlift_policy::policy::DEFAULT_QUEUE_WAIT_SECS);
        let derived = derived_pretooluse_timeout(queue_wait);
        let floor =
            queue_wait + crate::ipc::CONNECT_TIMEOUT + 2 * crate::coordinator::REQUEST_TIMEOUT;
        assert!(
            derived >= floor,
            "derived {derived:?} must cover at least the wait plus the wire timeouts {floor:?}"
        );
        assert!(
            derived > floor,
            "and strictly more, by the stated margin: {derived:?} vs {floor:?}"
        );
    }

    /// Every handler [`apply_hooks`] installs carries an explicit
    /// `timeout` — an absent one waits indefinitely (SPEC §23) — and
    /// `PreToolUse`'s is exactly the derived formula, never a number
    /// duplicated at the call site.
    #[test]
    fn every_installed_handler_carries_the_timeout_the_formula_says_it_should() {
        let mut value = serde_json::json!({});
        let queue_wait = Duration::from_secs(7);
        apply_hooks(&mut value, binary(), queue_wait);
        for (event, _matcher) in HOOK_TARGETS {
            let hooks = value["hooks"][event][0]["hooks"].as_array().unwrap();
            let timeout = hooks[0]["timeout"]
                .as_u64()
                .unwrap_or_else(|| panic!("{event} has no timeout: {:?}", hooks[0]));
            let expected = if event == "PreToolUse" {
                derived_pretooluse_timeout(queue_wait).as_secs()
            } else {
                OTHER_HANDLER_TIMEOUT.as_secs()
            };
            assert_eq!(timeout, expected, "{event}");
        }
    }

    /// A re-run with a larger configured wait corrects the recorded
    /// `PreToolUse` timeout in place — joining nothing new, duplicating
    /// nothing — because a settings file whose timeout no longer covers
    /// the configured wait is exactly the state `doctor` must be able to
    /// catch, and installing over it is how it stops being true.
    #[test]
    fn reapplying_with_a_larger_queue_wait_corrects_a_stale_pretooluse_timeout() {
        let mut value = serde_json::json!({});
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        let old_timeout = value["hooks"]["PreToolUse"][0]["hooks"][0]["timeout"]
            .as_u64()
            .unwrap();

        let rendered = render_canonical(&value);
        let plan = plan_hooks(Some(&rendered), binary(), Duration::from_secs(30));
        let HooksPlan::Ready { events } = plan else {
            panic!("greenlift's own rendering always round-trips");
        };
        let pre = events.iter().find(|e| e.event == "PreToolUse").unwrap();
        assert_eq!(pre.action, HookEventAction::CorrectTimeout);
        // Every other event's timeout does not depend on the wait, so a
        // wait change alone must not touch them.
        assert!(events
            .iter()
            .filter(|e| e.event != "PreToolUse")
            .all(|e| e.action == HookEventAction::Current));

        let changed = apply_hooks(&mut value, binary(), Duration::from_secs(30));
        assert_eq!(changed, vec!["PreToolUse"]);
        let new_timeout = value["hooks"]["PreToolUse"][0]["hooks"][0]["timeout"]
            .as_u64()
            .unwrap();
        assert!(new_timeout > old_timeout, "{old_timeout} vs {new_timeout}");
        assert_eq!(
            new_timeout,
            derived_pretooluse_timeout(Duration::from_secs(30)).as_secs()
        );

        // Idempotent from here: re-planning at the same wait finds
        // nothing left to correct.
        let replan = plan_hooks(
            Some(&render_canonical(&value)),
            binary(),
            Duration::from_secs(30),
        );
        let HooksPlan::Ready { events } = replan else {
            panic!("greenlift's own rendering always round-trips");
        };
        assert!(events.iter().all(|e| e.action == HookEventAction::Current));
    }

    /// An entry the hook-side native path installed, on the legacy
    /// `SendMessage` matcher, is migrated on the next `--hooks` re-run:
    /// its command moves to the current matcher's entry, with a timeout,
    /// and the entry that held nothing else goes.
    #[test]
    fn reapplying_over_an_older_entry_migrates_it_to_the_current_matcher() {
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task|SendMessage", "hooks": [
                        {"type": "command", "command": hook_command(binary())}
                    ]}
                ]
            }
        });
        let plan = plan_events(&value, binary(), Duration::from_secs(2));
        let pre = plan.iter().find(|e| e.event == "PreToolUse").unwrap();
        assert_eq!(pre.action, HookEventAction::MigrateMatcher);

        let changed = apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert_eq!(
            changed.iter().filter(|e| **e == "PreToolUse").count(),
            1,
            "{changed:?}"
        );
        let entries = value["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0]["matcher"], "Agent|Task");
        assert_eq!(
            entries[0]["hooks"][0]["timeout"].as_u64().unwrap(),
            derived_pretooluse_timeout(Duration::from_secs(2)).as_secs()
        );
    }

    /// Over a file the old greenlift wrote, an install leaves exactly one
    /// greenlift command per event, and a foreign hook on the old entry stays.
    #[test]
    fn migration_leaves_one_greenlift_command_per_event_and_keeps_a_foreign_hook() {
        let command = hook_command(binary());
        let mut value = serde_json::json!({"hooks": {}});
        for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            value["hooks"][event] = serde_json::json!([
                {"matcher": "Agent|Task|SendMessage", "hooks": [
                    {"type": "command", "command": "/usr/bin/someone-elses-tool"},
                    {"type": "command", "command": command}
                ]}
            ]);
        }
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            let entries = value["hooks"][event].as_array().unwrap();
            let greenlift_count = entries
                .iter()
                .flat_map(|e| e["hooks"].as_array().unwrap())
                .filter(|h| h["command"] == command.as_str())
                .count();
            assert_eq!(greenlift_count, 1, "{event}: {entries:?}");
            let old = entries
                .iter()
                .find(|e| e["matcher"] == "Agent|Task|SendMessage")
                .expect("the foreign hook's entry stays");
            assert_eq!(old["hooks"].as_array().unwrap().len(), 1);
            assert_eq!(old["hooks"][0]["command"], "/usr/bin/someone-elses-tool");
        }
    }

    #[test]
    fn uninstall_leaves_no_greenlift_command_on_either_matcher() {
        let command = hook_command(binary());
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [{"type": "command", "command": command}]},
                    {"matcher": "Agent|Task|SendMessage", "hooks": [{"type": "command", "command": command}]}
                ]
            }
        });
        remove_hooks(&mut value, binary());
        assert!(!render_canonical(&value).contains(&command));
    }

    /// A file the hook-side native path wired — the `SendMessage` matcher
    /// and greenlift's `WorktreeCreate` entry — is migrated by the next
    /// install: greenlift's command leaves both, and every foreign entry on
    /// any event stays exactly as it was.
    #[test]
    fn install_migrates_the_native_hook_wiring_and_keeps_foreign_entries() {
        let command = hook_command(binary());
        let foreign_tree = serde_json::json!({"hooks": [
            {"type": "command", "command": "/usr/bin/their-worktree-tool", "timeout": 30}
        ]});
        let foreign_send = serde_json::json!({"matcher": "SendMessage", "hooks": [
            {"type": "command", "command": "/usr/bin/their-send-guard"}
        ]});
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task|SendMessage", "hooks": [
                        {"type": "command", "command": "/usr/bin/someone-elses-tool"},
                        {"type": "command", "command": command}
                    ]},
                    foreign_send
                ],
                "WorktreeCreate": [
                    {"hooks": [{"type": "command", "command": command, "timeout": 60}]},
                    foreign_tree
                ]
            }
        });
        let text = render_canonical(&value);
        let HooksPlan::Ready { events } = plan_hooks(Some(&text), binary(), Duration::from_secs(2))
        else {
            panic!("greenlift's own rendering always round-trips");
        };
        let retired = events.iter().find(|e| e.event == "WorktreeCreate").unwrap();
        assert_eq!(retired.action, HookEventAction::RemoveRetired);

        let changed = apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert!(changed.contains(&"WorktreeCreate"), "{changed:?}");
        assert_eq!(
            value["hooks"]["WorktreeCreate"],
            serde_json::json!([foreign_tree])
        );
        let pre = value["hooks"]["PreToolUse"].as_array().unwrap();
        assert!(pre.contains(&foreign_send), "{pre:?}");
        let old = pre
            .iter()
            .find(|e| e["matcher"] == "Agent|Task|SendMessage")
            .expect("the foreign hook's entry stays");
        assert_eq!(old["hooks"].as_array().unwrap().len(), 1);
        assert!(!wiring_is_current(&text));
        assert!(wiring_is_current(&render_canonical(&value)));

        // A second install has nothing left to migrate.
        let again = plan_hooks(
            Some(&render_canonical(&value)),
            binary(),
            Duration::from_secs(2),
        );
        let HooksPlan::Ready { events } = again else {
            panic!("greenlift's own rendering always round-trips");
        };
        assert!(events.iter().all(|e| e.action == HookEventAction::Current));
    }

    /// An event array that held only greenlift's `WorktreeCreate` entry goes
    /// with it, so the file ends with no `WorktreeCreate` key at all.
    #[test]
    fn install_drops_a_worktree_create_array_that_held_only_greenlift() {
        let mut value = serde_json::json!({"hooks": {"WorktreeCreate": [
            {"hooks": [{"type": "command", "command": hook_command(binary()), "timeout": 60}]}
        ]}});
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert!(value["hooks"].get("WorktreeCreate").is_none(), "{value}");
    }

    /// The #171 wiring written by a greenlift at another path (moved or
    /// reinstalled since) is migrated and removed all the same: install
    /// finds it by shape, not by the running binary's path.
    #[test]
    fn the_retired_wiring_of_a_greenlift_at_another_path_is_migrated_and_removed() {
        let old = "/old/path/greenlift hook";
        let fresh = || {
            serde_json::json!({"hooks": {
                "PreToolUse": [{"matcher": "Agent|Task|SendMessage", "hooks": [
                    {"type": "command", "command": old}
                ]}],
                "WorktreeCreate": [{"hooks": [{"type": "command", "command": old}]}]
            }})
        };
        let mut value = fresh();
        let text = render_canonical(&value);
        assert!(!wiring_is_current(&text));
        let HooksPlan::Ready { events } = plan_hooks(Some(&text), binary(), Duration::from_secs(2))
        else {
            panic!("greenlift's own rendering always round-trips");
        };
        assert!(events
            .iter()
            .any(|e| e.event == "WorktreeCreate" && e.action == HookEventAction::RemoveRetired));
        assert!(events
            .iter()
            .any(|e| e.event == "PreToolUse" && e.action == HookEventAction::MigrateMatcher));
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert!(value["hooks"].get("WorktreeCreate").is_none(), "{value}");
        let rendered = render_canonical(&value);
        assert!(!rendered.contains(old), "{rendered}");
        assert!(wiring_is_current(&rendered));

        // Uninstall removes it too.
        let mut value = fresh();
        let changed = remove_hooks(&mut value, binary());
        assert!(changed.contains(&"WorktreeCreate"), "{changed:?}");
        assert!(!render_canonical(&value).contains(old), "{value}");
        // A foreign program that merely ends in ` hook` is not greenlift's.
        assert!(!is_greenlift_hook_command("/usr/bin/git-hook hook"));
        assert!(!is_greenlift_hook_command(
            "/usr/bin/greenlift hook --probe"
        ));
        assert!(is_greenlift_hook_command(
            "/Users/me/.cargo/bin/greenlift hook"
        ));
    }

    /// greenlift's hooks wired by a greenlift at another path (an older install, a
    /// moved binary) are pointed at this binary in place: one hook per event,
    /// never a second one joining the first.
    #[test]
    fn hooks_running_another_greenlift_binary_are_repointed_not_duplicated() {
        let old = Path::new("/Users/me/.cargo/bin/greenlift");
        let mut value = serde_json::json!({});
        apply_hooks(&mut value, old, Duration::from_secs(2));
        let text = render_canonical(&value);
        let HooksPlan::Ready { events } = plan_hooks(Some(&text), binary(), Duration::from_secs(2))
        else {
            panic!("greenlift's own rendering always round-trips");
        };
        assert!(
            events
                .iter()
                .all(|e| e.action == HookEventAction::UpdatePath),
            "{events:?}"
        );
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        let rendered = render_canonical(&value);
        assert!(!rendered.contains(".cargo/bin/greenlift"), "{rendered}");
        for event in target_names() {
            let commands: Vec<&str> = entries(&value, event)
                .iter()
                .filter_map(|entry| entry.get("hooks").and_then(Value::as_array))
                .flatten()
                .filter_map(|hook| hook.get("command").and_then(Value::as_str))
                .collect();
            assert_eq!(commands, [hook_command(binary()).as_str()], "{event}");
        }
        let HooksPlan::Ready { events } =
            plan_hooks(Some(&rendered), binary(), Duration::from_secs(2))
        else {
            panic!("greenlift's own rendering always round-trips");
        };
        assert!(events.iter().all(|e| e.action == HookEventAction::Current));
    }

    /// A hand-formatted file whose greenlift hooks run another binary is refused
    /// with the one replacement to make by hand, not only a block to paste.
    #[test]
    fn a_refused_file_with_hooks_at_another_path_names_the_replacement() {
        let mut value = serde_json::json!({});
        apply_hooks(
            &mut value,
            Path::new("/Users/me/.cargo/bin/greenlift"),
            Duration::from_secs(2),
        );
        let text = serde_json::to_string_pretty(&value)
            .unwrap()
            .replace("  ", "    ");
        let HooksPlan::Unrenderable {
            reason,
            paste_block,
        } = plan_hooks(Some(&text), binary(), Duration::from_secs(2))
        else {
            panic!("a re-indented file is refused");
        };
        assert!(
            reason.contains("`/Users/me/.cargo/bin/greenlift hook`"),
            "{reason}"
        );
        assert!(
            reason.contains(&format!("`{}`", hook_command(binary()))),
            "{reason}"
        );
        assert!(reason.contains("nothing needs pasting"), "{reason}");
        assert!(
            paste_block.is_empty(),
            "no second set to paste: {paste_block}"
        );
    }

    /// A file install refuses to rewrite still tells the person what of
    /// the retired wiring to remove by hand.
    #[test]
    fn a_refused_file_with_the_retired_wiring_names_what_to_remove_by_hand() {
        let value = serde_json::json!({"hooks": {
            "PreToolUse": [{"matcher": "Agent|Task|SendMessage", "hooks": [
                {"type": "command", "command": "/old/path/greenlift hook"}
            ]}],
            "WorktreeCreate": [{"hooks": [{"type": "command", "command": "/old/path/greenlift hook"}]}]
        }});
        // Re-indented by hand: valid JSON that does not round-trip.
        let text = serde_json::to_string_pretty(&value)
            .unwrap()
            .replace("  ", "    ");
        let HooksPlan::Unrenderable { reason, .. } =
            plan_hooks(Some(&text), binary(), Duration::from_secs(2))
        else {
            panic!("a re-indented file is refused");
        };
        assert!(
            reason.contains("remove greenlift's `WorktreeCreate` entry"),
            "{reason}"
        );
        assert!(reason.contains("`Agent|Task|SendMessage`"), "{reason}");
        // And a refused file without it says nothing extra.
        let plain = serde_json::to_string_pretty(&serde_json::json!({"model": "x"}))
            .unwrap()
            .replace("  ", "    ");
        let HooksPlan::Unrenderable { reason, .. } =
            plan_hooks(Some(&plain), binary(), Duration::from_secs(2))
        else {
            panic!("a re-indented file is refused");
        };
        assert!(!reason.contains("By hand"), "{reason}");
    }

    /// Install never touches a `WorktreeCreate` hook that is not greenlift's.
    #[test]
    fn install_leaves_a_foreign_worktree_create_hook_alone() {
        let foreign = serde_json::json!([{"hooks": [
            {"type": "command", "command": "/usr/bin/their-worktree-tool"}
        ]}]);
        let mut value = serde_json::json!({"hooks": {"WorktreeCreate": foreign}});
        let changed = apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert!(!changed.contains(&"WorktreeCreate"), "{changed:?}");
        assert_eq!(value["hooks"]["WorktreeCreate"], foreign);
    }

    /// Uninstall removes either form, the retired entry included, and
    /// leaves the foreign leaf beside it.
    #[test]
    fn uninstall_removes_the_native_hook_wiring_too() {
        let command = hook_command(binary());
        let text = serde_json::json!({
            "hooks": {
                "PreToolUse": [{"matcher": "Agent|Task|SendMessage", "hooks": [
                    {"type": "command", "command": command}
                ]}],
                "WorktreeCreate": [{"hooks": [
                    {"type": "command", "command": "/usr/bin/their-worktree-tool"},
                    {"type": "command", "command": command}
                ]}]
            }
        });
        let rendered = render_canonical(&text);
        let HooksRemovalPlan::Ready { events } = plan_removal(Some(&rendered), binary()) else {
            panic!("greenlift's own rendering always round-trips");
        };
        let planned: Vec<&str> = events
            .iter()
            .filter(|e| e.action == HookRemovalAction::WouldRemove)
            .map(|e| e.event)
            .collect();
        assert_eq!(planned, vec!["PreToolUse", "WorktreeCreate"]);

        let mut value = text;
        let changed = remove_hooks(&mut value, binary());
        assert_eq!(changed, vec!["PreToolUse", "WorktreeCreate"]);
        assert!(!render_canonical(&value).contains(&command));
        assert_eq!(
            value["hooks"]["WorktreeCreate"][0]["hooks"][0]["command"],
            "/usr/bin/their-worktree-tool"
        );
    }

    #[test]
    fn wiring_is_current_only_on_the_plain_matcher_with_no_worktree_create() {
        let mut value = serde_json::json!({});
        apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert!(wiring_is_current(&render_canonical(&value)));
        let old = serde_json::json!({"hooks": {"PreToolUse": [
            {"matcher": "Agent|Task|SendMessage", "hooks": [{"type": "command", "command": hook_command(binary())}]}
        ]}});
        assert!(!wiring_is_current(&old.to_string()));
        let with_tree = serde_json::json!({"hooks": {
            "PreToolUse": [
                {"matcher": "Agent|Task", "hooks": [{"type": "command", "command": hook_command(binary())}]}
            ],
            "WorktreeCreate": [{"hooks": [{"type": "command", "command": hook_command(binary())}]}]
        }});
        assert!(!wiring_is_current(&with_tree.to_string()));
    }

    /// The current matcher with no `timeout` field: the timeout is added,
    /// with nothing to migrate (the legacy-matcher case is its own test).
    #[test]
    fn reapplying_over_a_current_entry_with_no_timeout_field_adds_one() {
        let mut value = serde_json::json!({
            "hooks": {
                "PreToolUse": [
                    {"matcher": "Agent|Task", "hooks": [
                        {"type": "command", "command": hook_command(binary())}
                    ]}
                ]
            }
        });
        let plan = plan_events(&value, binary(), Duration::from_secs(2));
        let pre = plan.iter().find(|e| e.event == "PreToolUse").unwrap();
        assert_eq!(pre.action, HookEventAction::CorrectTimeout);

        let changed = apply_hooks(&mut value, binary(), Duration::from_secs(2));
        assert!(
            changed.contains(&"PreToolUse"),
            "PreToolUse must be corrected: {changed:?}"
        );
        let timeout = value["hooks"]["PreToolUse"][0]["hooks"][0]["timeout"]
            .as_u64()
            .unwrap();
        assert_eq!(
            timeout,
            derived_pretooluse_timeout(Duration::from_secs(2)).as_secs()
        );
        let entries = value["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
    }
}
