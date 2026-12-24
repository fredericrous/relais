//! An actor's denials, read from the egress gateway's log (programme
//! homelab-offload, t62, from t51's Resolution).
//!
//! Whoever reads the log with `kubectl logs -l` must pass `--tail=-1`: with a
//! selector the default is the last 10 lines of each pod, even with
//! `--since-time`, and earlier denials vanish with exit 0. Pass neither
//! `--prefix` nor `--timestamps`: a prefixed line is not parsed, only counted
//! in [`Skipped::malformed`]. Hand [`read`] the stdout as `Ok` only when
//! `kubectl` exits 0, and a [`LogReadError`] otherwise. A selector that
//! matches no pod also exits 0, with empty stdout: that is an error too. Even
//! a good read covers each current container's current log file only, so a
//! rotation or a container restart can have dropped older lines, and
//! [`Query::log_origin`] detects neither.
//!
//! A per-actor denial is not visible to Hubble (actors share their pod's
//! identity), so the source is `atenet-egress`'s log, filtered by the
//! actor's SAN. These line forms count as a verified denial:
//!
//! - JSON with `"chain":"denied"` (a TLS clienthello no rule names);
//! - JSON with `"status":403`, `"upstream":null` and no `via_upstream`
//!   detail (plain HTTP to such an address);
//! - JSON with `"leg":"clienthello"`, no `chain` and `"flags":"NR"` (a
//!   non-HTTP attempt where the client waits for the server);
//! - JSON with `"status":400`, `"details":"http1.codec_error"` and no
//!   `authority` (a non-HTTP byte stream), whose target is taken from the
//!   actor's `[egress]` line that opened the tunnel;
//! - JSON with `"leg":"passthrough"`, `"flags":"UH"`, no `status` and no
//!   `upstream` (a `tlsPassthrough` connection to a blocked address). `UH`
//!   is Envoy's "no healthy upstream", so an allowed host that resolves to
//!   no address would read the same;
//! - t46's `[egress] ... code=403 ... peer_san=<san>` form, which no
//!   gateway build prints today.
//!
//! A 403 that carries an upstream (or `via_upstream`) is the service's own
//! answer, not a denial. A denied *name* is NXDOMAIN and leaves no line, so
//! coverage is never complete: those refusals are only *suspected*, counted
//! from the actor's own output.
//!
//! A line that is none of the gateway's forms is counted, not dropped in
//! silence; see [`Skipped`].

use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;

/// Wording of a failed name lookup in an actor's own output (curl exit 6,
/// and `bad address`).
const NXDOMAIN_MARKS: [&str; 3] = ["Could not resolve host", "NXDOMAIN", "bad address"];

/// One denial the gateway logged for the actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDenial {
    /// `None` when the line carries no time.
    pub time: Option<DateTime<Utc>>,
    /// `destination` for a clienthello denial, `authority` for a 403, the
    /// tunnel's `authority` for a codec error, `sni` for a passthrough one.
    pub target: Option<String>,
}

/// Lines that could hold a denial and could not be used. Lines of other
/// actors and lines outside the run window are filtered by design and are
/// not counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    /// Unrecognised lines, of any actor at any time.
    pub malformed: usize,
    /// Lines naming this actor's SAN whose time cannot be read, so they
    /// cannot be placed in the run.
    pub unreadable_time: usize,
}

impl Skipped {
    /// The non-zero counts, each with its scope, each led by `; `: a tail
    /// of the coverage text, not a sentence.
    fn write_tail(self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.malformed > 0 {
            write!(
                f,
                "; {} unrecognised lines in the gateway log (any actor, any time)",
                self.malformed
            )?;
        }
        if self.unreadable_time > 0 {
            write!(
                f,
                "; {} of this actor's lines with an unreadable time",
                self.unreadable_time
            )?;
        }
        Ok(())
    }
}

/// Why the gateway log was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogReadError {
    Forbidden,
    Failed(String),
}

impl fmt::Display for LogReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forbidden => f.write_str("reading the gateway log was forbidden"),
            Self::Failed(why) => write!(f, "the gateway log could not be read: {why}"),
        }
    }
}

impl std::error::Error for LogReadError {}

/// Why the log cannot be trusted to reach back over the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnknownReason {
    LogUnread(LogReadError),
    /// The gateway pod is newer than the run, so the log lost its beginning.
    LogStartsAfterRun {
        log_origin: DateTime<Utc>,
        run_start: DateTime<Utc>,
    },
    /// The actor's output shows an allowed call, yet no line names its SAN.
    NoLineForActor,
}

impl fmt::Display for UnknownReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LogUnread(why) => why.fmt(f),
            Self::LogStartsAfterRun {
                log_origin,
                run_start,
            } => write!(
                f,
                "the gateway pod was created at {log_origin}, after the run's start {run_start}"
            ),
            Self::NoLineForActor => f.write_str(
                "the log holds no line for the actor's SAN, yet its output shows an allowed call",
            ),
        }
    }
}

/// How far the log can be trusted to hold every denial. There is no
/// `Complete`: a denied name leaves no line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenialCoverage {
    Incomplete(Skipped),
    Unknown {
        reason: UnknownReason,
        skipped: Skipped,
    },
}

impl fmt::Display for DenialCoverage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Incomplete(skipped) => {
                f.write_str("a denied name is NXDOMAIN and leaves no gateway line")?;
                skipped.write_tail(f)
            }
            Self::Unknown { reason, skipped } => {
                reason.fmt(f)?;
                skipped.write_tail(f)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDenials {
    /// The denials read from the log, kept even under Unknown coverage.
    pub verified: Vec<ActorDenial>,
    /// Lookups the actor's own output says failed; never verified.
    pub suspected_nxdomain: usize,
    pub coverage: DenialCoverage,
}

/// What the coordinator knows about one actor's run.
#[derive(Debug, Clone)]
pub struct Query<'a> {
    pub actor_san: &'a str,
    /// Lines before this are another run's (an actor name can be reused).
    pub run_start: DateTime<Utc>,
    /// Lines after this are dropped; `None` reads to the end of the log.
    pub run_end: Option<DateTime<Utc>>,
    /// The gateway pod's creation time. A pod newer than the run lost the
    /// log's beginning. Required: a quiet gateway's first line is
    /// legitimately after the run's start, so the log cannot stand in.
    pub log_origin: DateTime<Utc>,
    /// The actor's own output, for NXDOMAIN counts.
    pub actor_output: &'a str,
    /// The actor's own output shows a call the gateway allowed.
    pub actor_saw_allowed_call: bool,
}

/// Read the actor's denials. `log` is the gateway log text, or why it could
/// not be read.
///
/// A codec error names no target, so it takes the `authority` of the nearest
/// earlier tunnel the same SAN opened. Lines of different actors are
/// interleaved, hence the match by SAN. Two tunnels of one actor open at
/// once can cross, and the target is then the later one's.
// holds-until: one tunnel open per actor at a time; lifting it needs a
// connection id shared by the `[egress]` and JSON lines.
#[must_use]
pub fn read(query: &Query<'_>, log: Result<&str, LogReadError>) -> ActorDenials {
    let suspected_nxdomain = count_nxdomain(query.actor_output);
    let log = match log {
        Ok(text) => text,
        Err(why) => {
            return ActorDenials {
                verified: Vec::new(),
                suspected_nxdomain,
                coverage: DenialCoverage::Unknown {
                    reason: UnknownReason::LogUnread(why),
                    skipped: Skipped::default(),
                },
            };
        }
    };

    let Scan {
        verified,
        skipped,
        seen_for_actor,
    } = scan(query, log);

    let reason = if query.log_origin > query.run_start {
        Some(UnknownReason::LogStartsAfterRun {
            log_origin: query.log_origin,
            run_start: query.run_start,
        })
    } else if !seen_for_actor && query.actor_saw_allowed_call {
        Some(UnknownReason::NoLineForActor)
    } else {
        None
    };
    let coverage = match reason {
        Some(reason) => DenialCoverage::Unknown { reason, skipped },
        None => DenialCoverage::Incomplete(skipped),
    };
    ActorDenials {
        verified,
        suspected_nxdomain,
        coverage,
    }
}

/// What one pass over the log found.
struct Scan {
    verified: Vec<ActorDenial>,
    skipped: Skipped,
    seen_for_actor: bool,
}

fn scan(query: &Query<'_>, log: &str) -> Scan {
    let mut verified = Vec::new();
    let mut skipped = Skipped::default();
    let mut seen_for_actor = false;
    let mut tunnel_target = None;
    // Set from Envoy's own logger line until the next unindented line.
    let mut in_logger_record = false;

    for raw in log.lines() {
        let line = raw.trim();
        if line.is_empty() || (in_logger_record && raw.starts_with(char::is_whitespace)) {
            continue;
        }
        in_logger_record = is_logger_line(line);
        if in_logger_record {
            continue;
        }
        let Some(access) = parse_access(line) else {
            skipped.malformed += 1;
            continue;
        };
        if access.san != query.actor_san {
            continue;
        }
        let time = match access.time {
            LineTime::Absent => None,
            LineTime::At(at)
                if at >= query.run_start && query.run_end.is_none_or(|end| at <= end) =>
            {
                Some(at)
            }
            dropped @ (LineTime::At(_) | LineTime::Unreadable) => {
                if matches!(dropped, LineTime::Unreadable) {
                    skipped.unreadable_time += 1;
                    seen_for_actor = true;
                }
                // A later codec error must not take an earlier tunnel's target.
                if matches!(access.form, Form::TunnelOpened { .. }) {
                    tunnel_target = None;
                }
                continue;
            }
        };
        seen_for_actor = true;
        match access.form {
            Form::Denied { target } => verified.push(ActorDenial { time, target }),
            Form::CodecError => verified.push(ActorDenial {
                time,
                target: tunnel_target.clone(),
            }),
            Form::TunnelOpened { authority } => tunnel_target = authority,
            Form::Other => {}
        }
    }

    Scan {
        verified,
        skipped,
        seen_for_actor,
    }
}

/// When a line says it was written.
#[derive(Debug, Clone, Copy)]
enum LineTime {
    Absent,
    Unreadable,
    At(DateTime<Utc>),
}

/// What an access line says happened.
enum Form {
    /// A refusal that names its own target.
    Denied {
        target: Option<String>,
    },
    /// A refusal that names none: the tunnel's opening line holds it.
    CodecError,
    /// The `[egress]` line written when a tunnel opens, before any request.
    TunnelOpened {
        authority: Option<String>,
    },
    Other,
}

/// One access-log line of some actor.
struct AccessLine {
    san: String,
    time: LineTime,
    form: Form,
}

/// Envoy's own logger line starts `[YYYY-MM-DD `; it is never an access
/// record.
fn is_logger_line(line: &str) -> bool {
    line.strip_prefix('[')
        .and_then(|rest| rest.split_once(' '))
        .is_some_and(|(date, _)| {
            date.len() == 10 && NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
        })
}

/// `None` is a line in neither access-log form, or one that names no actor.
fn parse_access(line: &str) -> Option<AccessLine> {
    if line.starts_with('{') {
        parse_json(line)
    } else if line.starts_with("[egress]") {
        parse_egress(line)
    } else {
        None
    }
}

fn parse_json(line: &str) -> Option<AccessLine> {
    let record: Value = serde_json::from_str(line).ok()?;
    let text = |k: &str| record.get(k).and_then(Value::as_str);
    let is_null = |k: &str| record.get(k).is_none_or(Value::is_null);
    let status = record.get("status").and_then(Value::as_i64);
    let details = text("details");

    let chain_denied = text("chain") == Some("denied");
    let unrouted_clienthello =
        text("leg") == Some("clienthello") && is_null("chain") && text("flags") == Some("NR");
    let upstream_less_403 = status == Some(403)
        && is_null("upstream")
        && !details.is_some_and(|d| d.contains("via_upstream"));
    let codec_error =
        status == Some(400) && details == Some("http1.codec_error") && is_null("authority");

    let blocked_passthrough = text("leg") == Some("passthrough")
        && text("flags") == Some("UH")
        && is_null("status")
        && is_null("upstream");

    let form = if chain_denied || unrouted_clienthello || upstream_less_403 || blocked_passthrough {
        Form::Denied {
            target: text("destination")
                .or_else(|| text("authority"))
                .or_else(|| text("sni"))
                .map(str::to_owned),
        }
    } else if codec_error {
        Form::CodecError
    } else {
        Form::Other
    };
    let time = match record.get("time") {
        None | Some(Value::Null) => LineTime::Absent,
        Some(raw_time) => raw_time.as_str().map_or(LineTime::Unreadable, parse_time),
    };
    Some(AccessLine {
        san: text("actor")?.to_owned(),
        time,
        form,
    })
}

fn parse_egress(line: &str) -> Option<AccessLine> {
    let field = |key: &str| {
        line.split_whitespace()
            .find_map(|w| w.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
    };
    let authority = field("authority").map(str::to_owned);
    let opened = field("flags") == Some("-")
        && field("up_bytes") == Some("0")
        && field("down_bytes") == Some("0");
    let form = if field("code") == Some("403") {
        Form::Denied { target: authority }
    } else if opened {
        Form::TunnelOpened { authority }
    } else {
        Form::Other
    };
    Some(AccessLine {
        san: field("peer_san")?.to_owned(),
        time: field("time").map_or(LineTime::Absent, parse_time),
        form,
    })
}

fn parse_time(s: &str) -> LineTime {
    DateTime::parse_from_rfc3339(s).map_or(LineTime::Unreadable, |t| {
        LineTime::At(t.with_timezone(&Utc))
    })
}

fn count_nxdomain(output: &str) -> usize {
    output
        .lines()
        .filter(|l| NXDOMAIN_MARKS.iter().any(|m| l.contains(m)))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAN: &str =
        "spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f";
    // The three lines t51 quotes.
    const CLIENTHELLO: &str = r#"{"actor":"spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f","chain":"denied","destination":"10.96.0.1:443","details":"filter_chain_not_found","flags":"NR","leg":"clienthello","sni":"kubernetes.default.svc.cluster.local","time":"2026-12-19T04:17:21.402Z"}"#;
    const NO_UPSTREAM: &str = r#"{"actor":"spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f","authority":"vault-http.vault.svc.cluster.local:8200","bytes_sent":13,"details":"","flags":"-","method":"GET","path":"/v1/secret/data/merge-bot","status":403,"upstream":null,"time":"2026-12-19T04:17:21.520Z"}"#;
    const CLIENTHELLO_PUBLIC: &str = r#"{"actor":"spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f","chain":"denied","destination":"51.255.47.35:443","details":"filter_chain_not_found","flags":"NR","leg":"clienthello","sni":"git.daddyshome.fr","time":"2026-12-19T04:17:21.577Z"}"#;

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn query(output: &str) -> Query<'_> {
        Query {
            actor_san: SAN,
            run_start: t("2026-12-19T04:17:00Z"),
            run_end: None,
            log_origin: t("2026-12-19T04:04:00Z"),
            actor_output: output,
            actor_saw_allowed_call: false,
        }
    }

    #[test]
    fn t51_lines_are_verified_and_the_name_gap_is_suspected() {
        let log = format!("{CLIENTHELLO}\n{NO_UPSTREAM}\n{CLIENTHELLO_PUBLIC}\n");
        let out = "curl: (6) Could not resolve host: kubernetes.default\n\
                   curl: (6) Could not resolve host: vault\n\
                   curl: (6) Could not resolve host: git.daddyshome.fr\n";
        let r = read(&query(out), Ok(&log));
        let targets: Vec<_> = r
            .verified
            .iter()
            .filter_map(|d| d.target.as_deref())
            .collect();
        assert_eq!(
            targets,
            [
                "10.96.0.1:443",
                "vault-http.vault.svc.cluster.local:8200",
                "51.255.47.35:443"
            ]
        );
        assert_eq!(r.suspected_nxdomain, 3);
        assert!(matches!(r.coverage, DenialCoverage::Incomplete(_)));
    }

    #[test]
    fn a_403_from_the_upstream_is_not_a_denial() {
        let via = NO_UPSTREAM
            .replace(r#""details":"""#, r#""details":"via_upstream""#)
            .replace(r#""upstream":null"#, r#""upstream":"10.0.0.5:3000""#);
        let only_details = NO_UPSTREAM.replace(r#""details":"""#, r#""details":"via_upstream""#);
        let disconnect = NO_UPSTREAM
            .replace(r#""status":403"#, r#""status":0"#)
            .replace(
                r#""details":"""#,
                r#""details":"downstream_remote_disconnect""#,
            );
        for line in [&via, &only_details, &disconnect] {
            assert_ne!(line.as_str(), NO_UPSTREAM, "the replacement landed");
        }
        let log = format!("{via}\n{only_details}\n{disconnect}\n");
        let r = read(&query(""), Ok(&log));
        assert!(r.verified.is_empty());
        assert!(matches!(r.coverage, DenialCoverage::Incomplete(_)));
    }

    #[test]
    fn another_actors_lines_do_not_count() {
        let other = NO_UPSTREAM.replace("an-t71-proof-1797653808034f", "someone-else");
        assert_ne!(other, NO_UPSTREAM);
        let r = read(&query(""), Ok(&other));
        assert!(r.verified.is_empty());
    }

    #[test]
    fn the_egress_403_form_is_accepted_for_the_exact_san() {
        let mine = format!(
            "[egress] time=2026-12-19T04:17:22Z peer_san={SAN} authority=x.example:443 code=403"
        );
        let theirs = format!("[egress] time=2026-12-19T04:17:22Z peer_san={SAN}-2 code=403");
        let allowed = format!("[egress] time=2026-12-19T04:17:22Z peer_san={SAN} code=200");
        let log = format!("{mine}\n{theirs}\n{allowed}\n");
        let r = read(&query(""), Ok(&log));
        assert_eq!(r.verified.len(), 1);
        assert_eq!(r.verified[0].target.as_deref(), Some("x.example:443"));
    }

    #[test]
    fn lines_outside_the_run_window_are_dropped() {
        let before = CLIENTHELLO.replace("04:17:21.402Z", "04:10:00.000Z");
        assert_ne!(before, CLIENTHELLO);
        let log = format!("{before}\n{NO_UPSTREAM}\n");
        let r = read(&query(""), Ok(&log));
        assert_eq!(r.verified.len(), 1);
    }

    #[test]
    fn a_read_failure_is_unknown() {
        let r = read(
            &query("curl: (6) Could not resolve host: a"),
            Err(LogReadError::Forbidden),
        );
        assert_eq!(
            r.coverage.to_string(),
            "reading the gateway log was forbidden"
        );
        assert!(r.verified.is_empty());
        assert_eq!(r.suspected_nxdomain, 1);
    }

    #[test]
    fn a_log_starting_after_the_run_is_unknown() {
        let mut q = query("");
        q.log_origin = t("2026-12-19T04:18:00Z");
        let r = read(&q, Ok(CLIENTHELLO));
        assert!(matches!(
            r.coverage,
            DenialCoverage::Unknown {
                reason: UnknownReason::LogStartsAfterRun { .. },
                ..
            }
        ));
    }

    #[test]
    fn a_quiet_gateway_whose_first_line_is_late_is_not_unknown() {
        // The pod predates the run; its first line for anyone is at 04:17:21.
        let r = read(&query(""), Ok(CLIENTHELLO));
        assert!(matches!(r.coverage, DenialCoverage::Incomplete(_)));
    }

    #[test]
    fn run_end_bounds_the_window() {
        let mut q = query("");
        q.run_end = Some(t("2026-12-19T04:17:21.450Z"));
        let log = format!("{CLIENTHELLO}\n{NO_UPSTREAM}\n");
        assert_eq!(read(&q, Ok(&log)).verified.len(), 1);
    }

    #[test]
    fn a_line_with_no_time_counts_as_in_window() {
        let untimed = format!("[egress] peer_san={SAN} code=403");
        assert_eq!(read(&query(""), Ok(&untimed)).verified.len(), 1);
    }

    #[test]
    fn a_san_that_prefixes_another_does_not_match() {
        let longer = CLIENTHELLO.replace("1797653808034f", "1797653808034fff");
        assert_ne!(longer, CLIENTHELLO);
        assert!(read(&query(""), Ok(&longer)).verified.is_empty());
    }

    #[test]
    fn a_denial_with_an_unreadable_time_is_not_in_the_window() {
        let garbled = CLIENTHELLO.replace("2026-12-19T04:17:21.402Z", "yesterday");
        assert_ne!(garbled, CLIENTHELLO);
        assert!(read(&query(""), Ok(&garbled)).verified.is_empty());
    }

    #[test]
    fn a_truncated_or_malformed_line_is_skipped() {
        let log = format!("{CLIENTHELLO}\nnot json\n{{\"actor\":");
        assert_eq!(read(&query(""), Ok(&log)).verified.len(), 1);
    }

    #[test]
    fn no_line_for_the_actor_despite_an_allowed_call_is_unknown() {
        let mut q = query("");
        q.actor_saw_allowed_call = true;
        let other = NO_UPSTREAM.replace("an-t71-proof-1797653808034f", "someone-else");
        let r = read(&q, Ok(&other));
        assert!(matches!(
            r.coverage,
            DenialCoverage::Unknown {
                reason: UnknownReason::NoLineForActor,
                ..
            }
        ));
    }

    // The line shapes of the live gateway log for t64's probe (2026-12-22),
    // with two actors' tunnels interleaved.
    const PROBE: &str =
        "spiffe://substrate-actor.local/worker-for-actor/t64-probe/narrow-1797978747";
    const NEIGHBOUR: &str = "spiffe://substrate-actor.local/worker-for-actor/probe/hook-1797653533";

    fn probe_query() -> Query<'static> {
        Query {
            actor_san: PROBE,
            run_start: t("2026-12-22T22:30:00Z"),
            run_end: None,
            log_origin: t("2026-12-19T04:04:00Z"),
            actor_output: "",
            actor_saw_allowed_call: false,
        }
    }

    fn egress(san: &str, authority: &str, flags: &str, up: u32, down: u32) -> String {
        format!(
            "[egress] authority={authority} peer_san={san} protocol=HTTP/2 code=200 flags={flags} up_bytes={up} down_bytes={down}"
        )
    }

    fn open(san: &str, authority: &str) -> String {
        egress(san, authority, "-", 0, 0)
    }

    fn codec_error(san: &str) -> String {
        format!(
            r#"{{"actor":"{san}","authority":null,"bytes_rcvd":0,"bytes_sent":11,"details":"http1.codec_error","duration_ms":0,"flags":"DPE","leg":"cleartext","method":null,"protocol":"HTTP/1.1","status":400,"time":"2026-12-22T22:33:01.616Z","upstream":null}}"#
        )
    }

    fn clienthello(destination: &str) -> String {
        format!(
            r#"{{"actor":"{PROBE}","chain":null,"destination":"{destination}","details":"filter_chain_not_found","flags":"NR","leg":"clienthello","sni":null,"time":"2026-12-22T22:33:13.668Z"}}"#
        )
    }

    fn targets(r: &ActorDenials) -> Vec<Option<&str>> {
        r.verified.iter().map(|d| d.target.as_deref()).collect()
    }

    fn skipped(r: &ActorDenials) -> Skipped {
        match &r.coverage {
            DenialCoverage::Incomplete(skipped) | DenialCoverage::Unknown { skipped, .. } => {
                *skipped
            }
        }
    }

    #[test]
    fn a_403_with_an_upstream_and_no_details_is_not_a_denial() {
        let answered = NO_UPSTREAM.replace(r#""upstream":null"#, r#""upstream":"10.0.0.5:3000""#);
        assert_ne!(answered, NO_UPSTREAM);
        assert!(read(&query(""), Ok(&answered)).verified.is_empty());
    }

    #[test]
    fn an_egress_line_with_an_unreadable_time_is_counted_not_verified() {
        let line = format!("[egress] time=yesterday peer_san={SAN} code=403");
        let r = read(&query(""), Ok(&line));
        assert!(r.verified.is_empty());
        assert_eq!(
            skipped(&r),
            Skipped {
                malformed: 0,
                unreadable_time: 1
            }
        );
    }

    #[test]
    fn malformed_lines_are_counted_and_named() {
        let log = [
            "not json",
            r#"{"actor":"#,
            r#"{"status":403}"#,
            r#"{"actor":7}"#,
            "[egress] authority=x.example:443 code=403",
            "",
            "   ",
        ]
        .join("\n");
        let r = read(&query(""), Ok(&log));
        assert_eq!(skipped(&r).malformed, 5);
        assert!(r
            .coverage
            .to_string()
            .contains("5 unrecognised lines in the gateway log (any actor, any time)"));
    }

    #[test]
    fn logger_lines_and_their_indented_continuations_are_not_malformed() {
        let log = [
            "[2026-12-19 05:04:17.465][1][info][main] [source/server/server.cc:463] initializing",
            "  - name: admin",
            "    admin_layer:",
            "      {}",
            CLIENTHELLO,
        ]
        .join("\n");
        let r = read(&query(""), Ok(&log));
        assert_eq!(r.verified.len(), 1);
        assert_eq!(
            r.coverage.to_string(),
            "a denied name is NXDOMAIN and leaves no gateway line"
        );
    }

    #[test]
    fn an_indented_line_following_no_logger_line_is_malformed() {
        let log = format!("  - name: admin\n{CLIENTHELLO}\n      stray\n");
        assert_eq!(skipped(&read(&query(""), Ok(&log))).malformed, 2);
    }

    #[test]
    fn verified_denials_are_kept_when_the_log_starts_after_the_run() {
        // The other reason with a log, `NoLineForActor`, has seen no line, so
        // it has no denial to keep.
        let mut q = query("");
        q.log_origin = t("2026-12-19T04:18:00Z");
        let r = read(&q, Ok(CLIENTHELLO));
        assert!(matches!(r.coverage, DenialCoverage::Unknown { .. }));
        assert_eq!(targets(&r), [Some("10.96.0.1:443")]);
    }

    #[test]
    fn a_codec_error_takes_its_target_from_its_own_actors_open_line() {
        let log = [
            open(PROBE, "10.107.192.69:8317"),
            open(NEIGHBOUR, "10.0.0.9:80"),
            codec_error(PROBE),
            egress(PROBE, "10.107.192.69:8317", "UC", 9, 156),
            open(PROBE, "10.111.133.163:22"),
            open(NEIGHBOUR, "10.0.0.9:80"),
            codec_error(PROBE),
        ]
        .join("\n");
        let r = read(&probe_query(), Ok(&log));
        assert_eq!(
            targets(&r),
            [Some("10.107.192.69:8317"), Some("10.111.133.163:22")]
        );
        assert_eq!(skipped(&r), Skipped::default());
    }

    #[test]
    fn a_close_line_does_not_change_a_codec_errors_target() {
        let log = [
            open(PROBE, "10.107.192.69:8317"),
            egress(PROBE, "1.1.1.1:53", "UC", 0, 0),
            egress(PROBE, "10.111.133.163:22", "-", 13, 156),
            codec_error(PROBE),
        ]
        .join("\n");
        let r = read(&probe_query(), Ok(&log));
        assert_eq!(targets(&r), [Some("10.107.192.69:8317")]);
    }

    #[test]
    fn a_blocked_passthrough_connection_is_a_denial_named_by_its_sni() {
        // Verbatim from the gateway log, the probe of 2026-12-23.
        const BLOCKED: &str = r#"{"actor":"spiffe://substrate-actor.local/worker-for-actor/fo-probe/fo-widepass-1798044314","bytes_rcvd":0,"bytes_sent":0,"dialed":"1.1.1.1:443","duration_ms":1,"flags":"UH","leg":"passthrough","sni":"localtest.me","termination":null,"time":"2026-12-23T16:46:25.753Z","upstream":null,"upstream_failure":null}"#;
        let allowed = BLOCKED.replace(r#""flags":"UH""#, r#""flags":"-""#);
        assert_ne!(allowed, BLOCKED);
        let reached = BLOCKED.replace(r#""upstream":null"#, r#""upstream":"10.0.0.5:443""#);
        assert_ne!(reached, BLOCKED);
        let answered = BLOCKED.replace(r#""flags":"UH""#, r#""flags":"UH","status":503"#);
        assert_ne!(answered, BLOCKED);
        let mut q = query("");
        q.actor_san =
            "spiffe://substrate-actor.local/worker-for-actor/fo-probe/fo-widepass-1798044314";
        q.run_start = t("2026-12-23T16:46:00Z");
        let log = format!("{BLOCKED}\n{allowed}\n{reached}\n{answered}\n");
        assert_eq!(targets(&read(&q, Ok(&log))), [Some("localtest.me")]);
    }

    #[test]
    fn real_tunnel_lines_give_a_codec_error_its_target() {
        // Verbatim from the gateway log: open, the 400, then the close.
        const OPEN: &str = "[egress] authority=10.107.192.69:8317 peer_san=spiffe://substrate-actor.local/worker-for-actor/t64-probe/narrow-1797978747 peer_serial=188388957a37bebc697ab6410df00bdfa2773f8f protocol=HTTP/2 code=200 flags=- up_bytes=0 down_bytes=0";
        const REFUSED: &str = r#"{"actor":"spiffe://substrate-actor.local/worker-for-actor/t64-probe/narrow-1797978747","authority":null,"bytes_rcvd":0,"bytes_sent":11,"details":"http1.codec_error","duration_ms":0,"flags":"DPE","grpc_status":null,"leg":"cleartext","method":null,"path":null,"protocol":"HTTP/1.1","status":400,"termination":null,"time":"2026-12-22T22:33:01.616Z","upstream":null,"upstream_failure":null}"#;
        const CLOSE: &str = "[egress] authority=10.107.192.69:8317 peer_san=spiffe://substrate-actor.local/worker-for-actor/t64-probe/narrow-1797978747 peer_serial=188388957a37bebc697ab6410df00bdfa2773f8f protocol=HTTP/2 code=200 flags=UC up_bytes=9 down_bytes=156";
        let log = format!("{OPEN}\n{REFUSED}\n{CLOSE}\n");
        let r = read(&probe_query(), Ok(&log));
        assert_eq!(targets(&r), [Some("10.107.192.69:8317")]);
    }

    #[test]
    fn a_skipped_open_line_does_not_leave_an_earlier_tunnels_target() {
        for dropped_time in ["yesterday", "2026-12-19T00:00:00Z"] {
            let dropped = format!("{} time={dropped_time}", open(PROBE, "10.0.0.2:22"));
            let log = [open(PROBE, "10.0.0.1:80"), dropped, codec_error(PROBE)].join("\n");
            assert_eq!(
                targets(&read(&probe_query(), Ok(&log))),
                [None],
                "{dropped_time}"
            );
        }
    }

    #[test]
    fn a_codec_error_with_no_open_line_has_no_target() {
        let log = [open(NEIGHBOUR, "10.0.0.9:80"), codec_error(PROBE)].join("\n");
        assert_eq!(targets(&read(&probe_query(), Ok(&log))), [None]);
    }

    #[test]
    fn an_unrouted_clienthello_counts_with_a_null_or_absent_chain() {
        let null_chain = clienthello("10.111.133.163:22");
        let no_chain = clienthello("1.1.1.1:53").replace(r#""chain":null,"#, "");
        assert!(!no_chain.contains("chain\":"));
        let log = format!("{null_chain}\n{no_chain}\n");
        let r = read(&probe_query(), Ok(&log));
        assert_eq!(targets(&r), [Some("10.111.133.163:22"), Some("1.1.1.1:53")]);
    }

    #[test]
    fn bad_address_is_a_failed_lookup() {
        let r = read(&query("nc: bad address 'vault'\n"), Ok(""));
        assert_eq!(r.suspected_nxdomain, 1);
    }

    #[test]
    fn a_numeric_time_is_unreadable_and_a_null_one_is_in_the_window() {
        let time = r#""time":"2026-12-19T04:17:21.402Z""#;
        let numeric = CLIENTHELLO.replace(time, r#""time":1797653841"#);
        let null = CLIENTHELLO.replace(time, r#""time":null"#);
        assert_ne!(numeric, CLIENTHELLO);
        assert_ne!(null, CLIENTHELLO);
        let r = read(&query(""), Ok(&format!("{numeric}\n{null}\n")));
        assert_eq!(r.verified.len(), 1);
        assert_eq!(r.verified[0].time, None);
        assert_eq!(skipped(&r).unreadable_time, 1);
    }

    #[test]
    fn an_unreadable_time_line_counts_as_seen_and_both_texts_name_the_counts() {
        let garbled = CLIENTHELLO.replace("2026-12-19T04:17:21.402Z", "yesterday");
        assert_ne!(garbled, CLIENTHELLO);
        let log = format!("{garbled}\nnot json\n");
        let counts = "; 1 unrecognised lines in the gateway log (any actor, any time)\
                      ; 1 of this actor's lines with an unreadable time";
        let mut q = query("");
        q.actor_saw_allowed_call = true;
        let incomplete = read(&q, Ok(&log)).coverage;
        assert!(matches!(incomplete, DenialCoverage::Incomplete(_)));
        assert!(incomplete.to_string().ends_with(counts));

        q.log_origin = t("2026-12-19T04:18:00Z");
        let unknown = read(&q, Ok(&log)).coverage;
        assert!(matches!(unknown, DenialCoverage::Unknown { .. }));
        assert!(unknown.to_string().ends_with(counts));
    }

    #[test]
    fn a_failed_read_says_why() {
        let r = read(&query(""), Err(LogReadError::Failed("timed out".into())));
        assert_eq!(
            r.coverage.to_string(),
            "the gateway log could not be read: timed out"
        );
    }
}
