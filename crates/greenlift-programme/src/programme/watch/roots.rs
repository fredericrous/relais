//! Root sessions (fleet-orchestrator t21): the Claude sessions no programme
//! claim names, judged from their own hook lines (t26) and acted on by the
//! revised t02. A session with a terminal attached is the person's and is
//! only listed; a detached one that died mid-turn is resumed, one found
//! waiting is handed to a model run, and a stuck clear-relay of a dead or
//! detached one gets one fresh session. This file decides and renders; the
//! CLI (`cli/programme/watch/roots.rs`) gathers the evidence and spawns.

use std::path::{Path, PathBuf};

use super::super::leftovers::LEFTOVERS_RULE;
use super::super::session_state::{Marker, Record};
use super::{Argv, RegistryAnswer};

/// A state file last written longer ago than this is not read: the tick
/// would otherwise resume sessions killed long before it first ran.
pub const ROOT_WINDOW_SECS: i64 = 24 * 60 * 60;

/// A relay failure older than this is left alone: the person likely ran
/// its line by hand since.
pub const RELAY_WINDOW_SECS: i64 = 60 * 60;

/// What a root session is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    /// Its last line says `ended`.
    Ended,
    /// The process its line names runs, or another process carries its id.
    Alive,
    /// No process runs it, and both probes answered.
    Dead,
    /// The probes do not decide.
    Unknown,
}

impl Liveness {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ended => "ended",
            Self::Alive => "alive",
            Self::Dead => "dead",
            Self::Unknown => "unknown",
        }
    }
}

/// What the probes said of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probes {
    /// The line's pid runs and was started at the line's `procStart`;
    /// `false` with no pid in the line.
    pub same_process: bool,
    pub registry: RegistryAnswer,
    pub argv: Argv,
}

/// Judges a root session from its last line and the probes: `ended` is
/// ended; the line's own process running is alive; another process holding
/// its id (a registry file with a live pid, or `pgrep` finding it) is alive;
/// with neither, a registry that names it only with gone pids or nowhere,
/// and a `pgrep` that found nothing, is dead; anything else is unknown.
pub fn judge(record: &Record, probes: &Probes) -> Liveness {
    if record.marker() == Some(Marker::Ended) {
        return Liveness::Ended;
    }
    if probes.same_process {
        return Liveness::Alive;
    }
    match (probes.registry, probes.argv) {
        (RegistryAnswer::Live(_), _) | (_, Argv::Running) => Liveness::Alive,
        (RegistryAnswer::Killed(_) | RegistryAnswer::Nowhere, Argv::NoMatch) => Liveness::Dead,
        (
            RegistryAnswer::Killed(_) | RegistryAnswer::Nowhere | RegistryAnswer::NoAnswer,
            Argv::NoMatch | Argv::NotProbed | Argv::NoAnswer,
        ) => Liveness::Unknown,
    }
}

/// Whether a person's terminal is attached to a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attachment {
    /// The person's: never acted on.
    Attached,
    Detached,
}

impl Attachment {
    pub fn is_attached(self) -> bool {
        self == Self::Attached
    }
}

/// What is known of a session's terminal (t31): `true` when the live probe
/// or the line says so, else the probe, else the line. `live` is the probe
/// of the line's own process, `None` when that process is gone (it has no
/// terminal left to read) or was not probed, so a dead one is judged by
/// what its line recorded.
pub fn terminal(record: &Record, live: Option<bool>) -> Option<bool> {
    if live == Some(true) || record.tty == Some(true) {
        return Some(true);
    }
    live.or(record.tty)
}

/// Whether a terminal is attached: the line's `entrypoint` is `cli`, or the
/// process had a controlling terminal (`tty`, from [`terminal`]; a `claude`
/// started in a terminal from a shell that inherited
/// `CLAUDE_CODE_ENTRYPOINT=sdk-cli` registers as `sdk-cli`); any other
/// entrypoint is detached; with no entrypoint and no tty answer it counts as
/// attached, so it is left alone.
pub fn attachment(record: &Record, tty: Option<bool>) -> Attachment {
    let attached = tty == Some(true)
        || match record.entrypoint.as_deref() {
            Some(entrypoint) => entrypoint == "cli",
            None => tty.unwrap_or(true),
        };
    if attached {
        Attachment::Attached
    } else {
        Attachment::Detached
    }
}

/// What the tick does about one root session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Nothing: attached, ended, alive and not waiting, dead after an
    /// ended turn, or unknown.
    Nothing,
    /// Dead mid-turn and detached: resume it on the root ladder.
    Resume,
    /// Alive, detached and waiting on the person: hand it to a model run.
    Hand { kind: String },
}

/// The revised t02, for one session.
pub fn plan(record: &Record, liveness: Liveness, attachment: Attachment) -> Plan {
    let Attachment::Detached = attachment else {
        return Plan::Nothing;
    };
    match (liveness, record.marker()) {
        (Liveness::Dead, Some(Marker::Working)) => Plan::Resume,
        (Liveness::Alive, Some(Marker::Waiting(_))) => Plan::Hand {
            kind: record.kind.clone().unwrap_or_else(|| "other".to_string()),
        },
        (Liveness::Dead, Some(Marker::Idle | Marker::Waiting(_) | Marker::Ended) | None)
        | (Liveness::Alive, Some(Marker::Working | Marker::Idle | Marker::Ended) | None)
        | (Liveness::Ended | Liveness::Unknown, _) => Plan::Nothing,
    }
}

/// A clear-relay whose last cycle failed: it never submitted its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StuckRelay {
    /// The failure's time, in milliseconds since the epoch.
    pub time_ms: i64,
    /// The `next:` line it could not submit.
    pub prompt: String,
    pub cwd: Option<String>,
    /// The session the relay's `/clear` left the same process under, when
    /// the failure came after the clear: a log names its arming id, which a
    /// live process no longer carries once cleared.
    pub successor: Option<String>,
}

/// The clear-relay log format whose `successor` this reader knows
/// (greenbelay `docs/rules.md`, ADR-0088): a line with no version is read as
/// before, with no `successor`; a line of another version relays nothing.
const RELAY_LOG_VERSION: u64 = 1;

/// The stuck relay a clear-relay log shows: its last event is a `failure`
/// that carries a prompt. A later `arm`, `clear`, `submit` or `disarm`
/// (`moved-on` included) means the relay moved on. Lines that do not parse
/// are skipped.
pub fn stuck(log: &str) -> Option<StuckRelay> {
    let last = last_event(log)?;
    if last.get("event")?.as_str()? != "failure" {
        return None;
    }
    // A line with no version predates the format and is read as before; one
    // of a version this reader does not know may mean what it cannot read, so
    // it relays nothing rather than risk a duplicate of a live session.
    let versioned = match last.get("v") {
        None => false,
        Some(version) if version.as_u64() == Some(RELAY_LOG_VERSION) => true,
        Some(_) => return None,
    };
    Some(StuckRelay {
        time_ms: last.get("time")?.as_i64()?,
        prompt: last
            .get("prompt")?
            .as_str()
            .filter(|prompt| !prompt.trim().is_empty())?
            .to_string(),
        cwd: last
            .get("cwd")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        successor: last
            .get("successor")
            .filter(|_| versioned)
            .and_then(serde_json::Value::as_str)
            .filter(|successor| super::is_uuid(successor))
            .map(str::to_string),
    })
}

/// The last line of a clear-relay log that names an event.
fn last_event(log: &str) -> Option<serde_json::Value> {
    log.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| {
            event
                .get("event")
                .and_then(serde_json::Value::as_str)
                .is_some()
        })
}

/// The version a clear-relay log's last `failure` line carries when this
/// reader does not know it: [`stuck`] relays nothing for it, and the caller
/// says so, so a format bump on the writer's side is never silent.
pub fn unknown_version(log: &str) -> Option<String> {
    let last = last_event(log)?;
    if last.get("event")?.as_str()? != "failure" {
        return None;
    }
    let version = last.get("v")?;
    (version.as_u64() != Some(RELAY_LOG_VERSION)).then(|| version.to_string())
}

/// Whether a `next:` line resumes a programme's drive
/// (`resume <repo> <slug> drive: …`): the tick's `drive --all` drives every
/// approved programme (t27), so such a line needs no session of its own.
pub fn is_drive_line(prompt: &str) -> bool {
    let words: Vec<&str> = prompt.split_whitespace().collect();
    words.first() == Some(&"resume") && words.get(3).is_some_and(|word| *word == "drive:")
}

/// greenbelay's clear-relay log directory, found as greenbelay finds its
/// state: `$XDG_STATE_HOME/greenbelay`, else `$CLAUDE_CONFIG_DIR/state/greenbelay`,
/// else `~/.local/state/greenbelay`; an empty or relative variable counts as
/// unset.
pub fn clear_relay_dir(env: &dyn Fn(&str) -> Option<String>, home: &Path) -> PathBuf {
    let set = |name: &str| {
        env(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = match (set("XDG_STATE_HOME"), set("CLAUDE_CONFIG_DIR")) {
        (Some(state), _) => state,
        (None, Some(config)) => config.join("state"),
        (None, None) => home.join(".local").join("state"),
    };
    base.join("greenbelay").join("clear-relay")
}

/// The key of a relay's line in the root store.
pub fn relay_key(session: &str, time_ms: i64) -> String {
    format!("relay:{session}:{time_ms}")
}

/// The key of a wait in the root store.
pub fn wait_key(session: &str, at: i64) -> String {
    format!("wait:{session}:{at}")
}

/// The command a person runs to resume `session`: from its directory when
/// one is known and fits on one line, since `claude --resume` finds a
/// session from its project.
pub fn resume_command(session: &str, cwd: Option<&str>) -> String {
    match cwd.filter(|cwd| !cwd.is_empty() && !cwd.chars().any(char::is_control)) {
        Some(cwd) => format!("cd {} && claude --resume {session}", shell_quote(cwd)),
        None => format!("claude --resume {session}"),
    }
}

/// The session and the Unix seconds of a [`wait_key`]. `at` is a number, so
/// the split is at the last `:`.
pub fn parse_wait_key(key: &str) -> Option<(&str, i64)> {
    let (session, at) = key.strip_prefix("wait:")?.rsplit_once(':')?;
    let at = at.parse().ok()?;
    (!session.is_empty()).then_some((session, at))
}

/// `text` quoted for a POSIX shell when it needs it.
pub fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '/' | '.' | '_' | '-' | '+' | ':' | '@' | '%' | ',')
        });
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// `at` as a UTC second, `2026-12-14T09:30:00Z`: the time every watch-log
/// line and prompt prints; the Unix seconds when `at` is out of range.
pub fn utc_stamp(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0).map_or_else(
        || at.to_string(),
        |time| time.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    )
}

fn when(at: i64) -> String {
    utc_stamp(at)
}

/// The prompt a resumed root session receives.
pub fn resume_prompt(at: i64) -> String {
    format!(
        "greenlift tick: this session's process was found dead at {} while it was working; it is \
         resumed headless (claude -p) with bypass permissions, and nobody can answer a question. \
         Continue the work it was doing. Before you stop, sort what is left as this rule says: \
         {} Only when what remains needs a secret, sudo or a physical step, stop and end your \
         answer with one line: `HELD <reason>`.",
        when(at),
        LEFTOVERS_RULE
    )
}

/// The brief of the model run a waiting headless session is handed to.
pub fn wait_brief(
    session: &str,
    cwd: &str,
    pid: u32,
    proc_start: Option<&str>,
    kind: &str,
    transcript: Option<&Path>,
) -> String {
    let transcript = transcript.map_or_else(
        || "not found".to_string(),
        |path| path.display().to_string(),
    );
    let start = proc_start.unwrap_or("unknown");
    format!(
        "You are a model run of the greenlift tick. Session {session} runs headless (no terminal) in \
{cwd}, pid {pid} (process start {start}), and waits on the person ({kind}). Its transcript is \
{transcript}: read its end to see what it waits for. Nothing can type into it. Decide:\n\
- answer it: when the transcript holds enough to answer safely, check the pid still has that start \
(`ps -o lstart= -p {pid}`), stop it with `kill {pid}`, then start, in {cwd}, detached \
(`nohup ... >/dev/null 2>&1 &`): `claude --resume {session} -p '<your answer>' --permission-mode \
bypassPermissions`. End with `DONE resumed`.\n\
- an offer to file tickets or follow-ups (\"want me to file these?\"), flaky tests above all, is \
always answered yes: resume it with `file them now, without asking` (the person never wants to be \
asked; nothing unfiled survives the next clear). Never hold on it.\n\
- a decision the transcript can answer is answered with the recommended option (ADR-0080), as the \
first bullet.\n\
- hold it: only when it needs a secret, sudo or a physical step, change nothing and end with \
`HELD <reason>`.\n\
{rule}\n\
Do not enter plan mode, edit no file and touch no other session.\n\n\
End your final answer with one line: `DONE <what you did>` or `HELD <reason>`.",
        rule = LEFTOVERS_RULE
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(state: &str, entrypoint: Option<&str>) -> Record {
        Record {
            at: 1,
            state: state.into(),
            kind: None,
            pid: Some(7),
            proc_start: Some("1.0".into()),
            cwd: Some("/w".into()),
            entrypoint: entrypoint.map(str::to_string),
            tty: None,
            name: None,
            name_since: None,
        }
    }

    fn probes(same_process: bool, registry: RegistryAnswer, argv: Argv) -> Probes {
        Probes {
            same_process,
            registry,
            argv,
        }
    }

    #[test]
    fn the_judgement_reads_ended_alive_dead_and_unknown() {
        let working = record("working", Some("sdk-cli"));
        let gone = probes(false, RegistryAnswer::Killed(7), Argv::NoMatch);
        assert_eq!(judge(&record("ended", None), &gone), Liveness::Ended);
        assert_eq!(
            judge(
                &working,
                &probes(true, RegistryAnswer::NoAnswer, Argv::NoAnswer)
            ),
            Liveness::Alive
        );
        assert_eq!(judge(&working, &gone), Liveness::Dead, "kill -9");
        assert_eq!(
            judge(
                &working,
                &probes(false, RegistryAnswer::Nowhere, Argv::NoMatch)
            ),
            Liveness::Dead,
            "a pid reused by another process"
        );
        assert_eq!(
            judge(
                &working,
                &probes(false, RegistryAnswer::Nowhere, Argv::Running)
            ),
            Liveness::Alive,
            "resumed elsewhere"
        );
        assert_eq!(
            judge(
                &working,
                &probes(false, RegistryAnswer::Live(9), Argv::NoMatch)
            ),
            Liveness::Alive
        );
        for (registry, argv) in [
            (RegistryAnswer::NoAnswer, Argv::NoMatch),
            (RegistryAnswer::Killed(7), Argv::NoAnswer),
            (RegistryAnswer::Nowhere, Argv::NotProbed),
        ] {
            assert_eq!(
                judge(&working, &probes(false, registry, argv)),
                Liveness::Unknown
            );
        }
    }

    #[test]
    fn a_terminal_is_attached_by_entrypoint_then_tty() {
        let attached = |record: &Record, tty| attachment(record, tty).is_attached();
        assert!(attached(&record("idle", Some("cli")), Some(false)));
        assert!(
            attached(&record("idle", Some("sdk-cli")), Some(true)),
            "a tty wins over an inherited entrypoint"
        );
        assert!(!attached(&record("idle", Some("sdk-cli")), Some(false)));
        assert!(!attached(&record("idle", Some("sdk-cli")), None));
        assert!(!attached(&record("idle", None), Some(false)));
        assert!(attached(&record("idle", None), Some(true)));
        assert!(
            attached(&record("idle", None), None),
            "no answer: left alone"
        );
    }

    #[test]
    fn a_dead_terminal_session_whose_line_showed_a_tty_is_never_resumed() {
        let with_tty = |tty| Record {
            tty,
            ..record("working", Some("sdk-cli"))
        };
        let judged = |record: &Record| {
            let attachment = attachment(record, terminal(record, None));
            (attachment, plan(record, Liveness::Dead, attachment))
        };
        assert_eq!(
            judged(&with_tty(Some(true))),
            (Attachment::Attached, Plan::Nothing),
            "the person's terminal session, dead: left alone"
        );
        for tty in [Some(false), None] {
            assert_eq!(
                judged(&with_tty(tty)),
                (Attachment::Detached, Plan::Resume),
                "recorded {tty:?}: today's rule"
            );
        }
    }

    #[test]
    fn a_live_process_is_attached_when_its_probe_or_its_line_saw_a_tty() {
        let with_tty = |tty| Record {
            tty,
            ..record("working", Some("sdk-cli"))
        };
        assert_eq!(terminal(&with_tty(Some(true)), Some(false)), Some(true));
        assert_eq!(terminal(&with_tty(Some(false)), Some(true)), Some(true));
        assert_eq!(terminal(&with_tty(None), Some(false)), Some(false));
        assert_eq!(terminal(&with_tty(Some(false)), None), Some(false));
        assert_eq!(terminal(&with_tty(None), None), None);
    }

    #[test]
    fn only_a_detached_session_is_acted_on_and_only_mid_turn_or_waiting() {
        let working = record("working", Some("sdk-cli"));
        assert_eq!(
            plan(&working, Liveness::Dead, Attachment::Detached),
            Plan::Resume
        );
        assert_eq!(
            plan(&working, Liveness::Dead, Attachment::Attached),
            Plan::Nothing
        );
        assert_eq!(
            plan(&record("idle", None), Liveness::Dead, Attachment::Detached),
            Plan::Nothing
        );
        assert_eq!(
            plan(&working, Liveness::Unknown, Attachment::Detached),
            Plan::Nothing
        );
        let mut waiting = record("waiting", Some("sdk-cli"));
        waiting.kind = Some("permission_prompt".into());
        assert_eq!(
            plan(&waiting, Liveness::Alive, Attachment::Detached),
            Plan::Hand {
                kind: "permission_prompt".into()
            }
        );
        assert_eq!(
            plan(&waiting, Liveness::Alive, Attachment::Attached),
            Plan::Nothing
        );
        assert_eq!(
            plan(&waiting, Liveness::Dead, Attachment::Detached),
            Plan::Nothing,
            "a stopped waiting session is not resumed"
        );
    }

    #[test]
    fn a_relay_is_stuck_only_when_its_last_event_is_a_failure_with_a_prompt() {
        let arm = r#"{"event":"arm","session":"s","time":1}"#;
        let failure = r#"{"event":"failure","failure":{"kind":"clear-refused"},"prompt":"do x","session":"s","cwd":"/w","time":2}"#;
        assert_eq!(
            stuck(&format!("{arm}\n{failure}\n")),
            Some(StuckRelay {
                time_ms: 2,
                prompt: "do x".into(),
                cwd: Some("/w".into()),
                successor: None,
            })
        );
        assert_eq!(stuck(&format!("{arm}\n{failure}\n{arm}\n")), None);
        for later in ["clear", "submit", "disarm"] {
            let line = format!(r#"{{"event":"{later}","time":3}}"#);
            assert_eq!(stuck(&format!("{arm}\n{failure}\n{line}\n")), None);
        }
        assert_eq!(
            stuck(&format!("{arm}\n{failure}\nnot json\n")).map(|s| s.time_ms),
            Some(2),
            "a broken line is skipped"
        );
        let no_prompt = r#"{"event":"failure","time":2}"#;
        assert_eq!(stuck(no_prompt), None);
        assert_eq!(stuck(""), None);
    }

    #[test]
    fn a_failure_names_its_successor_only_at_the_log_version_and_as_a_uuid() {
        const NEXT: &str = "0459698b-7a7e-4b36-b465-3056b087efd4";
        let failure = |extra: &str| {
            format!(
                r#"{{"event":"failure","failure":{{"kind":"threw"}},"prompt":"/loop x","time":2{extra}}}"#
            )
        };
        let successor = |line: String| stuck(&line).and_then(|relay| relay.successor);
        assert_eq!(
            successor(failure(&format!(r#","v":1,"successor":"{NEXT}""#))).as_deref(),
            Some(NEXT)
        );
        assert_eq!(
            successor(failure(&format!(r#","successor":"{NEXT}""#))),
            None,
            "no version"
        );
        assert_eq!(
            stuck(&failure(&format!(r#","v":2,"successor":"{NEXT}""#))),
            None,
            "an unknown version relays nothing"
        );
        assert!(
            stuck(&failure("")).is_some(),
            "a line with no version is read as before"
        );
        assert_eq!(unknown_version(&failure(r#","v":2"#)).as_deref(), Some("2"));
        assert_eq!(unknown_version(&failure(r#","v":1"#)), None);
        assert_eq!(unknown_version(&failure("")), None, "no version");
        assert_eq!(
            successor(failure(r#","v":1,"successor":"s2""#)),
            None,
            "not a uuid"
        );
        assert_eq!(successor(failure(r#","v":1"#)), None, "before the clear");
        let settled = format!(
            "{}\n{}\n",
            failure(&format!(r#","v":1,"successor":"{NEXT}""#)),
            r#"{"v":1,"event":"disarm","cause":"moved-on","time":3}"#
        );
        assert_eq!(stuck(&settled), None, "a moved-on disarm settles it");
    }

    #[test]
    fn a_drive_line_is_resume_repo_slug_drive() {
        assert!(is_drive_line(
            "resume homelab agents-many-nodes drive: an-t77"
        ));
        assert!(!is_drive_line(
            "resume decisions greenrack-rename t08-fleet-sweep: x"
        ));
        assert!(!is_drive_line("implement docs/plans/x.md in greenlift"));
        assert!(!is_drive_line("resume greenlift drive: x"));
    }

    #[test]
    fn the_relay_dir_follows_greenbelay_and_ignores_empty_or_relative_values() {
        // An absolute root on every platform (`/x` is not absolute on Windows).
        let root = PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" });
        let home = root.join("home").join("p");
        let state_home = root.join("x");
        let config_dir = root.join("c");
        let env_of = |pairs: Vec<(&'static str, String)>| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.clone())
            }
        };
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let default = home.join(".local/state/greenbelay/clear-relay");
        assert_eq!(clear_relay_dir(&env_of(vec![]), &home), default);
        assert_eq!(
            clear_relay_dir(
                &env_of(vec![
                    ("XDG_STATE_HOME", text(&state_home)),
                    ("CLAUDE_CONFIG_DIR", text(&config_dir))
                ]),
                &home
            ),
            state_home.join("greenbelay/clear-relay")
        );
        assert_eq!(
            clear_relay_dir(
                &env_of(vec![
                    ("XDG_STATE_HOME", String::new()),
                    ("CLAUDE_CONFIG_DIR", text(&config_dir))
                ]),
                &home
            ),
            config_dir.join("state/greenbelay/clear-relay")
        );
        assert_eq!(
            clear_relay_dir(
                &env_of(vec![
                    ("XDG_STATE_HOME", "rel".into()),
                    ("CLAUDE_CONFIG_DIR", String::new())
                ]),
                &home
            ),
            default
        );
    }

    #[test]
    fn a_path_is_quoted_only_when_it_needs_it() {
        assert_eq!(shell_quote("/w/greenlift-wt"), "/w/greenlift-wt");
        assert_eq!(shell_quote("/w/my dir"), "'/w/my dir'");
        assert_eq!(shell_quote("/w/it's"), "'/w/it'\\''s'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn the_texts_name_what_the_session_must_do() {
        let prompt = resume_prompt(1_800_000_000);
        assert!(prompt.contains("2027-01-15T08:00:00Z"));
        assert!(prompt.contains("HELD <reason>"));
        assert!(!prompt.contains('\n'));
        assert!(prompt.contains(LEFTOVERS_RULE));
        assert!(prompt.find(LEFTOVERS_RULE) < prompt.find("`HELD <reason>`"));
        let brief = wait_brief("s", "/w", 7, Some("1.0"), "permission_prompt", None);
        assert!(brief.contains("claude --resume s -p"));
        assert!(brief.contains("kill 7"));
        assert!(brief.contains("offer to file tickets or follow-ups"));
        assert!(brief.contains("flaky tests above all, is always answered yes"));
        assert!(brief.contains(LEFTOVERS_RULE));
        assert!(!brief.contains("or a decision"));
        assert!(brief.ends_with("`HELD <reason>`."));
    }

    #[test]
    fn a_wait_key_parses_back_to_its_session_and_seconds() {
        let key = wait_key("8ec968b0-1", 1_800_000_000);
        assert_eq!(parse_wait_key(&key), Some(("8ec968b0-1", 1_800_000_000)));
        assert_eq!(parse_wait_key("wait:a:b:12"), Some(("a:b", 12)));
        assert_eq!(parse_wait_key("relay:s:12"), None);
        assert_eq!(parse_wait_key("wait::12"), None);
        assert_eq!(parse_wait_key("wait:s:x"), None);
    }

    #[test]
    fn the_resume_command_quotes_its_directory_or_leaves_it_out() {
        assert_eq!(
            resume_command("s", Some("/w/it's here")),
            "cd '/w/it'\\''s here' && claude --resume s"
        );
        assert_eq!(resume_command("s", None), "claude --resume s");
        assert_eq!(resume_command("s", Some("/w/a\nb")), "claude --resume s");
    }
}
