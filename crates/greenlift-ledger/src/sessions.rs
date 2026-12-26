//! Orchestrating sessions: predictions, features, per-session run lists and
//! orchestration usage.

use crate::error::SqlResultExt;
use rusqlite::params;

use greenlift_core::ids::{DispatchId, RunId};
use greenlift_core::lifecycle::State;
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_core::orchestration::{Speed, TranscriptSource};

use super::transitions::PROJECTED_STATUS;
use super::{Ledger, LedgerError, Result};

/// One orchestrating-session API message, ready to persist: the pure
/// [`greenlift_core::orchestration::UsageRecord`] plus its price and the identity
/// the transcript itself does not carry (which session, which file).
#[derive(Debug, Clone, PartialEq)]
pub struct OrchestrationUsageRow {
    pub message_id: String,
    pub session_id: String,
    pub transcript: TranscriptSource,
    pub model: String,
    pub speed: Speed,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_5m_tokens: u64,
    pub cache_write_1h_tokens: u64,
    pub cost: Option<MicroUsd>,
    pub pricing_version: Option<String>,
    pub completeness: CostCompleteness,
    pub at: String,
}

/// One root run's span, as [`Ledger::runs_window`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWindow {
    pub id: RunId,
    pub repo: String,
    /// The projected state.
    pub status: State,
    pub root_session: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

impl Ledger {
    /// What a learned artifact estimated for a run at routing time, so a
    /// report can compare the estimate with what happened (SPEC §16).
    pub fn record_prediction(
        &self,
        run_id: &RunId,
        artifact_id: &str,
        input_hash: &str,
        result: &serde_json::Value,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO predictions (run_id, artifact_id, input_hash, result_json, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    run_id.as_str(),
                    artifact_id,
                    input_hash,
                    serde_json::to_string(result).expect("prediction serializes"),
                    self.now()
                ],
            )
            .db()?;
        Ok(())
    }

    pub fn record_features(
        &self,
        dispatch_id: &DispatchId,
        features: &serde_json::Value,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO features (dispatch_id, feature_json, at) VALUES (?1, ?2, ?3)",
            params![
                dispatch_id.as_str(),
                serde_json::to_string(features).expect("features serialize"),
                self.now()
            ],
        ).db()?;
        Ok(())
    }

    /// All root runs created at or after `since` (RFC3339), newest first.
    /// Package runs are folded into their root's cost and are not listed
    /// twice.
    pub fn runs_since(&self, since: &str) -> Result<Vec<(RunId, String, String, String)>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT id, repo_path, {PROJECTED_STATUS}, created_at FROM runs
                 WHERE created_at >= ?1 AND parent_run IS NULL ORDER BY created_at DESC"
            ))
            .db()?;
        let rows = stmt
            .query_map([since], |row| {
                Ok((
                    RunId::from_stored(row.get::<_, String>(0)?),
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                ))
            })
            .db()?;
        rows.collect::<std::result::Result<Vec<_>, _>>().db()
    }

    /// Every root run created at or after `since` (RFC3339), oldest first,
    /// with the span its attempts cover. Read-only: this is the query
    /// behind `greenlift report runs`.
    ///
    /// `ended_at` is `None` while the run's projected state is not
    /// terminal, whatever its finished attempts say: an earlier attempt's
    /// end does not end a run that is still going. For a terminal run it is
    /// the latest attempt end; when an attempt never recorded its end (a
    /// crash, a retire) or no attempt ended, the run's own `updated_at`.
    pub fn runs_window(&self, since: &str) -> Result<Vec<RunWindow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, repo_path, {PROJECTED_STATUS}, root_session, created_at, updated_at,
                    (SELECT MIN(a.started_at) FROM attempts a WHERE a.run_id = runs.id),
                    (SELECT MAX(a.ended_at) FROM attempts a WHERE a.run_id = runs.id),
                    (SELECT COUNT(*) FROM attempts a WHERE a.run_id = runs.id AND a.ended_at IS NULL)
             FROM runs
             WHERE created_at >= ?1 AND parent_run IS NULL
             ORDER BY created_at, rowid"
        )).db()?;
        let rows = stmt
            .query_map([since], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })
            .db()?;
        let mut windows = Vec::new();
        for row in rows {
            let (id, repo, status, root_session, created, updated, first_start, last_end, open) =
                row.db()?;
            let status = State::parse(&status).map_err(|unknown| LedgerError::Corrupt {
                what: format!("the state of run {id}"),
                detail: unknown.to_string(),
            })?;
            // An attempt left open would end the run at an earlier
            // attempt's end, before its own last attempt started.
            let end = if open > 0 {
                Some(updated.clone())
            } else {
                last_end
            };
            windows.push(RunWindow {
                id: RunId::from_stored(id),
                repo,
                status,
                root_session,
                started_at: first_start.unwrap_or(created),
                ended_at: status.is_terminal().then(|| end.unwrap_or(updated)),
            });
        }
        Ok(windows)
    }

    /// The runs started from one Claude Code session (`runs.root_session`),
    /// newest first, at most `limit`.
    pub fn runs_of_session(&self, session: &str, limit: usize) -> Result<Vec<RunId>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id FROM runs WHERE root_session = ?1
                 ORDER BY created_at DESC, rowid DESC LIMIT ?2",
            )
            .db()?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt
            .query_map(params![session, limit], |row| row.get::<_, String>(0))
            .db()?;
        let ids = rows.collect::<std::result::Result<Vec<_>, _>>().db()?;
        Ok(ids
            .iter()
            .map(String::as_str)
            .map(RunId::from_stored)
            .collect())
    }

    /// Every session id that is the `root_session` of at least one run
    /// (SPEC §11): the population `greenlift usage import` and `greenlift
    /// report` import orchestration spend for. A worker's own session is
    /// never in here as a worker — only as whatever it happens to have
    /// been the root of, if anything — so a greenlift worker's spend, which
    /// is already paid for as a usage event of its run, is never
    /// double-counted as orchestration too.
    pub fn distinct_root_sessions(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT root_session FROM runs WHERE root_session IS NOT NULL")
            .db()?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0)).db()?;
        rows.collect::<std::result::Result<Vec<_>, _>>().db()
    }

    /// [`Self::distinct_root_sessions`], narrowed to sessions that are the
    /// `root_session` of a run created inside the window (SPEC §11): the
    /// same `created_at >= ?1` a report's own run population is windowed
    /// by ([`Self::runs_since`]). Without this, a session from long
    /// before the window — one already reported `unattributable` or
    /// `transcript missing` on every past `greenlift report` — would keep
    /// showing up in that count forever, on every window, rather than
    /// only the ones a person is actually looking at right now.
    pub fn distinct_root_sessions_since(&self, since: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT root_session FROM runs
                 WHERE root_session IS NOT NULL AND created_at >= ?1",
            )
            .db()?;
        let rows = stmt
            .query_map([since], |row| row.get::<_, String>(0))
            .db()?;
        rows.collect::<std::result::Result<Vec<_>, _>>().db()
    }

    /// One orchestration API message, priced (or not) and attributed to
    /// a session and the transcript file it came from. Returns whether a
    /// row was inserted or grew. A message imported while it was still
    /// streaming carries a partial `output_tokens`; a later import of the
    /// finished message raises it (and its cost), and nothing else ever
    /// changes an existing row — re-importing the same content is a no-op.
    /// A message a greenlift run already booked (`native_usage_messages`) is
    /// never inserted, and the check is part of the insert itself: an
    /// import that read the message as unbooked, racing a native run that
    /// books it and deletes any imported copy in one transaction, cannot
    /// slip the row in after that delete. One statement is atomic, so the
    /// message is counted once in either order.
    pub fn record_orchestration_usage(&self, row: &OrchestrationUsageRow) -> Result<bool> {
        let inserted = self
            .conn
            .execute(
                "INSERT INTO orchestration_usage
                (message_id, session_id, transcript, model, speed,
                 input_tokens, output_tokens, cache_read_tokens,
                 cache_write_5m_tokens, cache_write_1h_tokens,
                 cost_micros, pricing_version, completeness, at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14
             WHERE NOT EXISTS
                 (SELECT 1 FROM native_usage_messages WHERE message_id = ?1)
             ON CONFLICT(message_id) DO UPDATE SET
                 output_tokens = excluded.output_tokens,
                 cost_micros = excluded.cost_micros,
                 pricing_version = excluded.pricing_version,
                 completeness = excluded.completeness
             WHERE excluded.output_tokens > orchestration_usage.output_tokens",
                params![
                    row.message_id,
                    row.session_id,
                    row.transcript.label(),
                    row.model,
                    row.speed.as_str(),
                    row.input_tokens as i64,
                    row.output_tokens as i64,
                    row.cache_read_tokens as i64,
                    row.cache_write_5m_tokens as i64,
                    row.cache_write_1h_tokens as i64,
                    row.cost.map(MicroUsd::to_micros),
                    row.pricing_version,
                    serde_json::to_string(&row.completeness).expect("completeness serializes"),
                    row.at,
                ],
            )
            .db()?;
        Ok(inserted == 1)
    }
}

impl Ledger {
    /// Orchestration spend of the named sessions, windowed like
    /// [`Self::orchestration_spend_since`]. The ids are filtered here, not in
    /// SQL, so the list has no size bound.
    pub fn orchestration_spend_for_sessions_since(
        &self,
        sessions: &[String],
        since: &str,
    ) -> Result<(MicroUsd, CostCompleteness)> {
        let wanted: std::collections::HashSet<&str> = sessions.iter().map(String::as_str).collect();
        let mut stmt = self.conn.prepare(
            "SELECT session_id, cost_micros, completeness FROM orchestration_usage WHERE at >= ?1",
        ).db()?;
        let rows = stmt
            .query_map([since], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .db()?;
        let mut total = MicroUsd::ZERO;
        let mut parts = Vec::new();
        for row in rows {
            let (session, cost_micros, completeness) = row.db()?;
            if !wanted.contains(session.as_str()) {
                continue;
            }
            let completeness: CostCompleteness =
                serde_json::from_str(&completeness).map_err(|e| LedgerError::Corrupt {
                    what: "an orchestration usage row's completeness".into(),
                    detail: e.to_string(),
                })?;
            parts.push(completeness);
            if let Some(micros) = cost_micros {
                total = total.saturating_add(MicroUsd::from_micros(micros));
            }
        }
        Ok((total, CostCompleteness::worst(parts)))
    }

    /// [`Self::orchestration_spend_for_sessions_since`], per session: each
    /// named session that has rows in the window, with its priced total and
    /// the worst completeness of its rows. A session with no rows is absent.
    pub fn orchestration_spend_by_session_since(
        &self,
        sessions: &[String],
        since: &str,
    ) -> Result<std::collections::BTreeMap<String, (MicroUsd, CostCompleteness)>> {
        let bounds: Vec<(String, String)> = sessions
            .iter()
            .map(|session| (session.clone(), since.to_string()))
            .collect();
        self.orchestration_spend_by_session_bounded(&bounds)
    }

    /// [`Self::orchestration_spend_by_session_since`] with a bound per
    /// session: a row counts when its `at` is at or after its own session's
    /// bound (compared as text, as the ledger's ISO 8601 `at` sorts). A
    /// session named twice keeps its earlier bound. An empty list reads
    /// nothing.
    pub fn orchestration_spend_by_session_bounded(
        &self,
        bounds: &[(String, String)],
    ) -> Result<std::collections::BTreeMap<String, (MicroUsd, CostCompleteness)>> {
        let mut wanted: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for (session, since) in bounds {
            let bound = wanted.entry(session.as_str()).or_insert(since.as_str());
            if since.as_str() < *bound {
                *bound = since.as_str();
            }
        }
        let Some(earliest) = wanted.values().min().copied() else {
            return Ok(std::collections::BTreeMap::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT session_id, cost_micros, completeness, at FROM orchestration_usage WHERE at >= ?1",
        ).db()?;
        let rows = stmt
            .query_map([earliest], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .db()?;
        let mut by_session: std::collections::BTreeMap<String, (MicroUsd, CostCompleteness)> =
            std::collections::BTreeMap::new();
        for row in rows {
            let (session, cost_micros, completeness, at) = row.db()?;
            let Some(bound) = wanted.get(session.as_str()) else {
                continue;
            };
            if at.as_str() < *bound {
                continue;
            }
            let completeness: CostCompleteness =
                serde_json::from_str(&completeness).map_err(|e| LedgerError::Corrupt {
                    what: "an orchestration usage row's completeness".into(),
                    detail: e.to_string(),
                })?;
            let entry = by_session
                .entry(session)
                .or_insert((MicroUsd::ZERO, CostCompleteness::Actual));
            entry.1 = CostCompleteness::worst([entry.1, completeness]);
            if let Some(micros) = cost_micros {
                entry.0 = entry.0.saturating_add(MicroUsd::from_micros(micros));
            }
        }
        Ok(by_session)
    }

    pub fn predictions(&self, run_id: &RunId) -> Result<Vec<(String, String, serde_json::Value)>> {
        let mut stmt = self.conn.prepare(
            "SELECT artifact_id, input_hash, result_json FROM predictions WHERE run_id = ?1 ORDER BY id",
        ).db()?;
        let rows = stmt
            .query_map([run_id.as_str()], |row| {
                let text: String = row.get(2)?;
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    serde_json::from_str(&text).unwrap_or(serde_json::Value::Null),
                ))
            })
            .db()?;
        rows.collect::<std::result::Result<Vec<_>, _>>().db()
    }

    /// Orchestration spend attributed to the window by each message's OWN
    /// timestamp (SPEC §11), not by any run's `created_at` — a session
    /// that spans several days splits across windows correctly this way.
    pub fn orchestration_spend_since(&self, since: &str) -> Result<(MicroUsd, CostCompleteness)> {
        let mut stmt = self
            .conn
            .prepare("SELECT cost_micros, completeness FROM orchestration_usage WHERE at >= ?1")
            .db()?;
        let rows = stmt
            .query_map([since], |row| {
                Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, String>(1)?))
            })
            .db()?;
        let mut total = MicroUsd::ZERO;
        let mut parts = Vec::new();
        for row in rows {
            let (cost_micros, completeness) = row.db()?;
            let completeness: CostCompleteness =
                serde_json::from_str(&completeness).map_err(|e| LedgerError::Corrupt {
                    what: "an orchestration usage row's completeness".into(),
                    detail: e.to_string(),
                })?;
            parts.push(completeness);
            if let Some(micros) = cost_micros {
                total = total.saturating_add(MicroUsd::from_micros(micros));
            }
        }
        Ok((total, CostCompleteness::worst(parts)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{run, task, temp_ledger, usage_row};
    use greenlift_core::money::MicroUsd;

    #[test]
    fn runs_of_session_returns_only_that_session_newest_first_capped() {
        let (ledger, dir) = temp_ledger();
        for i in 0..25 {
            ledger
                .insert_run(
                    &run(&format!("run-a{i:02}")),
                    "/repo",
                    Some("sess-a"),
                    &task("a"),
                    "rk",
                )
                .expect("run a");
        }
        ledger
            .insert_run(&run("run-b"), "/repo", Some("sess-b"), &task("b"), "rk")
            .expect("run b");
        ledger
            .insert_run(&run("run-n"), "/repo", None, &task("n"), "rk")
            .expect("run n");
        let runs = ledger.runs_of_session("sess-a", 20).expect("runs");
        assert_eq!(runs.len(), 20);
        assert_eq!(runs[0].as_str(), "run-a24");
        assert_eq!(runs[19].as_str(), "run-a05");
        assert!(runs.iter().all(|r| r.as_str().starts_with("run-a")));
        let b = ledger.runs_of_session("sess-b", 20).expect("runs");
        assert_eq!(b, vec![run("run-b")]);
        assert!(ledger
            .runs_of_session("nobody", 20)
            .expect("runs")
            .is_empty());
        assert_eq!(
            ledger.run_root_session(&run("run-b")).expect("session"),
            Some("sess-b".to_string())
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A greenlift worker's own session is never in `distinct_root_sessions`
    /// as a worker — only ever as whatever it was the root of, if
    /// anything — so its spend, already paid for as a usage event of its
    /// run, is never imported and double-counted as orchestration too.
    #[test]
    fn distinct_root_sessions_only_names_sessions_that_started_a_run() {
        let (ledger, dir) = temp_ledger();
        ledger
            .insert_run(&run("run-a"), "/repo", Some("sess-root"), &task("a"), "rk")
            .expect("run with a root session");
        ledger
            .insert_run(&run("run-b"), "/repo", None, &task("b"), "rk")
            .expect("run with no root session");
        let sessions = ledger.distinct_root_sessions().expect("sessions");
        assert_eq!(sessions, vec!["sess-root".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A session from long before the report window must not keep
    /// showing up as `unattributable`/`transcript missing` on every
    /// later `greenlift report` (SPEC §11): `distinct_root_sessions_since`
    /// narrows those COUNTS to runs created inside the window. It never
    /// narrows what is imported — see `import_for_report` in main.rs.
    #[test]
    fn distinct_root_sessions_since_excludes_runs_created_before_the_window() {
        let (ledger, dir) = temp_ledger();
        ledger
            .insert_run(
                &run("run-old"),
                "/repo",
                Some("sess-old"),
                &task("old"),
                "rk",
            )
            .expect("old run");
        ledger
            .insert_run(
                &run("run-new"),
                "/repo",
                Some("sess-new"),
                &task("new"),
                "rk",
            )
            .expect("new run");
        ledger
            .conn
            .execute(
                "UPDATE runs SET created_at = '2020-01-01T00:00:00+00:00' WHERE id = 'run-old'",
                [],
            )
            .expect("backdate the old run");
        let sessions = ledger
            .distinct_root_sessions_since("2025-01-01T00:00:00+00:00")
            .expect("sessions");
        assert_eq!(sessions, vec!["sess-new".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Orchestration spend is attributed to the report window by each
    /// message's OWN timestamp, not by the run's `created_at` (SPEC
    /// §11): a session that spans several days splits across windows.
    #[test]
    fn orchestration_spend_is_windowed_by_message_timestamp() {
        let (ledger, dir) = temp_ledger();
        ledger
            .record_orchestration_usage(&usage_row("msg-early", "sess-1", "2026-09-01T00:00:00Z"))
            .expect("early insert");
        ledger
            .record_orchestration_usage(&usage_row("msg-late", "sess-1", "2026-09-20T00:00:00Z"))
            .expect("late insert");
        let (window_one, _) = ledger
            .orchestration_spend_since("2026-09-01T00:00:00Z")
            .expect("window one");
        let (window_two, _) = ledger
            .orchestration_spend_since("2026-09-10T00:00:00Z")
            .expect("window two");
        assert_eq!(window_one, MicroUsd::from_micros(2_000), "both messages");
        assert_eq!(
            window_two,
            MicroUsd::from_micros(1_000),
            "only the later one"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn spend_by_session_keeps_only_the_named_sessions_with_rows() {
        let (ledger, dir) = temp_ledger();
        for (id, session) in [("m1", "sess-1"), ("m2", "sess-1"), ("m3", "sess-2")] {
            ledger
                .record_orchestration_usage(&usage_row(id, session, "2026-09-20T00:00:00Z"))
                .expect("insert");
        }
        let wanted = vec!["sess-1".to_string(), "sess-3".to_string()];
        let by_session = ledger
            .orchestration_spend_by_session_since(&wanted, "2026-09-01T00:00:00Z")
            .expect("by session");
        assert_eq!(
            by_session.len(),
            1,
            "sess-2 is not named, sess-3 has no rows"
        );
        assert_eq!(by_session["sess-1"].0, MicroUsd::from_micros(2_000));
        std::fs::remove_dir_all(&dir).ok(); // a leftover temp dir fails nothing
    }

    #[test]
    fn spend_by_session_bounded_counts_each_session_from_its_own_bound() {
        let (ledger, dir) = temp_ledger();
        for (id, session, at) in [
            ("a1", "sess-a", "2026-09-20T10:00:00.000Z"),
            ("a2", "sess-a", "2026-09-20T12:00:00.000Z"),
            ("b1", "sess-b", "2026-09-20T10:00:00.000Z"),
            ("b2", "sess-b", "2026-09-20T12:00:00.000Z"),
            // In the bound's own second: a bare second sorts before its fractions.
            ("c1", "sess-c", "2026-09-20T11:30:32.364Z"),
            ("c2", "sess-c", "2026-09-20T11:30:31.999Z"),
        ] {
            ledger
                .record_orchestration_usage(&usage_row(id, session, at))
                .expect("insert");
        }
        let bounds = vec![
            ("sess-a".to_string(), "2026-09-20T11:00:00".to_string()),
            ("sess-b".to_string(), "2026-09-20T09:00:00".to_string()),
            ("sess-c".to_string(), "2026-09-20T11:30:32".to_string()),
        ];
        let by_session = ledger
            .orchestration_spend_by_session_bounded(&bounds)
            .expect("bounded");
        assert_eq!(
            by_session["sess-a"].0,
            MicroUsd::from_micros(1_000),
            "after 11:00 only"
        );
        assert_eq!(
            by_session["sess-b"].0,
            MicroUsd::from_micros(2_000),
            "both rows"
        );
        assert_eq!(
            by_session["sess-c"].0,
            MicroUsd::from_micros(1_000),
            ".364 in, :31 out"
        );
        let none = ledger
            .orchestration_spend_by_session_bounded(&[])
            .expect("empty");
        assert!(none.is_empty(), "an empty list reads nothing");
        std::fs::remove_dir_all(&dir).ok(); // a leftover temp dir fails nothing
    }
}
