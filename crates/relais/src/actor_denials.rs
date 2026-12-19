//! An actor's denials, read from the egress gateway's log (programme
//! homelab-offload, t62, from t51's Resolution).
//!
//! A per-actor denial is not visible to Hubble (actors share their pod's
//! identity), so the source is `atenet-egress`'s log, filtered by the
//! actor's SAN. Three line forms count as a verified denial:
//!
//! - JSON with `"chain":"denied"` (a TLS clienthello no rule names);
//! - JSON with `"status":403`, `"upstream":null` and no `via_upstream`
//!   detail (plain HTTP to such an address);
//! - t46's `[egress] ... code=403 ... peer_san=<san>` form, which no
//!   gateway build prints today.
//!
//! A 403 that carries an upstream (or `via_upstream`) is the service's own
//! answer, not a denial. A denied *name* is NXDOMAIN and leaves no line, so
//! coverage is never complete: those refusals are only *suspected*, counted
//! from the actor's own output.

use chrono::{DateTime, Utc};
use serde_json::Value;

/// Wording of a failed name lookup in an actor's own output (curl exit 6).
const NXDOMAIN_MARKS: [&str; 2] = ["Could not resolve host", "NXDOMAIN"];

/// One denial the gateway logged for the actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDenial {
    pub time: Option<String>,
    /// `destination` for a clienthello denial, `authority` for a 403.
    pub target: Option<String>,
}

/// How far the log can be trusted to hold every denial. There is no
/// `Complete`: a denied name leaves no line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenialCoverage {
    Incomplete(String),
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDenials {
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
#[must_use]
pub fn read(query: &Query<'_>, log: Result<&str, &str>) -> ActorDenials {
    let suspected_nxdomain = count_nxdomain(query.actor_output);
    let unknown = |why: String| ActorDenials {
        verified: Vec::new(),
        suspected_nxdomain,
        coverage: DenialCoverage::Unknown(why),
    };
    let log = match log {
        Ok(text) => text,
        Err(why) => return unknown(format!("the gateway log could not be read: {why}")),
    };

    let mut verified = Vec::new();
    let mut seen_for_actor = false;
    for line in log.lines() {
        let Some(parsed) = parse_line(line, query.actor_san) else {
            continue;
        };
        // A missing time is in the window (t46's form may carry none); a time
        // that is present but unreadable is not: it cannot be placed in the run.
        let in_window = match (&parsed.time, &parsed.time_text) {
            (Some(t), _) => *t >= query.run_start && query.run_end.is_none_or(|end| *t <= end),
            (None, None) => true,
            (None, Some(_)) => false,
        };
        if !parsed.ours || !in_window {
            continue;
        }
        seen_for_actor = true;
        if parsed.denied {
            verified.push(ActorDenial {
                time: parsed.time_text,
                target: parsed.target,
            });
        }
    }

    if query.log_origin > query.run_start {
        return unknown(format!(
            "the gateway pod was created at {}, after the run's start {}",
            query.log_origin, query.run_start
        ));
    }
    if !seen_for_actor && query.actor_saw_allowed_call {
        return unknown(
            "the log holds no line for the actor's SAN, yet its output shows an allowed call"
                .into(),
        );
    }
    ActorDenials {
        verified,
        suspected_nxdomain,
        coverage: DenialCoverage::Incomplete(
            "a denied name is NXDOMAIN and leaves no gateway line".into(),
        ),
    }
}

struct Line {
    /// The line names the actor's SAN.
    ours: bool,
    denied: bool,
    time: Option<DateTime<Utc>>,
    time_text: Option<String>,
    target: Option<String>,
}

fn parse_line(line: &str, san: &str) -> Option<Line> {
    let line = line.trim();
    if line.starts_with('{') {
        let v: Value = serde_json::from_str(line).ok()?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let time_text = text("time");
        let chain_denied = v.get("chain").and_then(Value::as_str) == Some("denied");
        let upstream_less_403 = v.get("status").and_then(Value::as_i64) == Some(403)
            && v.get("upstream").is_none_or(Value::is_null)
            && !v
                .get("details")
                .and_then(Value::as_str)
                .is_some_and(|d| d.contains("via_upstream"));
        return Some(Line {
            ours: v.get("actor").and_then(Value::as_str) == Some(san),
            denied: chain_denied || upstream_less_403,
            time: time_text.as_deref().and_then(parse_time),
            target: text("destination").or_else(|| text("authority")),
            time_text,
        });
    }
    if line.starts_with("[egress]") {
        let field = |key: &str| {
            line.split_whitespace()
                .find_map(|w| w.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
        };
        let time_text = field("time").map(str::to_owned);
        return Some(Line {
            ours: field("peer_san") == Some(san),
            denied: field("code") == Some("403"),
            time: time_text.as_deref().and_then(parse_time),
            target: field("authority").map(str::to_owned),
            time_text,
        });
    }
    None
}

fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.with_timezone(&Utc))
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
        parse_time(s).unwrap()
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
            Err("forbidden"),
        );
        assert!(matches!(r.coverage, DenialCoverage::Unknown(ref w) if w.contains("forbidden")));
        assert!(r.verified.is_empty());
        assert_eq!(r.suspected_nxdomain, 1);
    }

    #[test]
    fn a_log_starting_after_the_run_is_unknown() {
        let mut q = query("");
        q.log_origin = t("2026-12-19T04:18:00Z");
        let r = read(&q, Ok(CLIENTHELLO));
        assert!(matches!(r.coverage, DenialCoverage::Unknown(_)));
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
        assert!(matches!(r.coverage, DenialCoverage::Unknown(_)));
    }
}
