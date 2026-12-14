//! The holdout definitions a run resolved at preflight (ADR-0045 phase 3c,
//! SPEC §10): one row per holdout name, keyed by run, holding the resolved
//! definition and its digest. A successor intent reads its predecessor's
//! rows, so the evidence that judges a piece of work does not change with
//! machine.toml or the store's ref. The rows live in the ledger only.

use crate::error::SqlResultExt;
use rusqlite::params;

use greenlift_admission::holdout::{HoldoutSource, ResolvedHoldout};
use greenlift_core::acceptance::AcceptanceEntry;
use greenlift_core::ids::RunId;

use super::{Ledger, LedgerError, Result};

impl Ledger {
    /// Freeze `holdouts` as the run's definitions. Recording the same name
    /// again for the run replaces the row, so a re-entered preflight is safe.
    pub fn record_holdout_definitions(
        &self,
        run_id: &RunId,
        holdouts: &[(ResolvedHoldout, HoldoutSource)],
    ) -> Result<()> {
        let transaction = self.write_tx()?;
        for (holdout, source) in holdouts {
            let definition = serde_json::to_string(holdout).map_err(|e| LedgerError::Corrupt {
                what: "holdout definition".into(),
                detail: e.to_string(),
            })?;
            transaction
                .execute(
                    "INSERT OR REPLACE INTO holdout_definitions
                    (run_id, name, definition_json, digest, source)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        run_id.as_str(),
                        holdout.name,
                        definition,
                        holdout.digest,
                        source.as_str()
                    ],
                )
                .db()?;
        }
        transaction.commit().db()?;
        Ok(())
    }

    /// Drop the run's definition of an attached holdout that was skipped: a
    /// skipped holdout leaves no definition, so it neither judges the run nor
    /// passes to a successor.
    pub fn forget_attached_holdout_definition(&self, run_id: &RunId, name: &str) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM holdout_definitions WHERE run_id = ?1 AND name = ?2 AND source = ?3",
                params![run_id.as_str(), name, HoldoutSource::Attached.as_str()],
            )
            .db()?;
        Ok(())
    }

    /// The definitions a run froze, ordered by name; empty for a run that
    /// resolved no holdout.
    pub fn holdout_definitions(&self, run_id: &RunId) -> Result<Vec<ResolvedHoldout>> {
        self.definitions_where(run_id, None)
    }

    /// The definitions a run froze with source `attached`, ordered by name.
    pub fn attached_holdout_definitions(&self, run_id: &RunId) -> Result<Vec<ResolvedHoldout>> {
        self.definitions_where(run_id, Some(HoldoutSource::Attached))
    }

    /// The criteria that settle the run: the contract's own, then one
    /// mandatory criterion per attached holdout the ledger holds for the run
    /// and has not recorded as skipped.
    /// Every read that settles a criterion goes through here, so what the
    /// machine declaration says now never changes what judges a run.
    pub fn effective_acceptance(
        &self,
        run_id: &RunId,
        contract: &greenlift_core::contract::TaskContract,
    ) -> Result<Vec<AcceptanceEntry>> {
        let skipped = self.skipped_attached_holdouts(run_id)?;
        let mut entries = contract.acceptance.clone();
        entries.extend(
            self.attached_holdout_definitions(run_id)?
                .iter()
                .filter(|holdout| !skipped.contains(&holdout.name))
                .map(|holdout| greenlift_admission::holdout::attached_criterion(&holdout.name)),
        );
        Ok(entries)
    }

    fn definitions_where(
        &self,
        run_id: &RunId,
        source: Option<HoldoutSource>,
    ) -> Result<Vec<ResolvedHoldout>> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT definition_json FROM holdout_definitions
              WHERE run_id = ?1 AND (?2 IS NULL OR source = ?2) ORDER BY name",
            )
            .db()?;
        let stored = statement
            .query_map(
                params![run_id.as_str(), source.map(HoldoutSource::as_str)],
                |row| row.get::<_, String>(0),
            )
            .db()?
            .collect::<std::result::Result<Vec<_>, _>>()
            .db()?;
        stored
            .iter()
            .map(|json| {
                let holdout: ResolvedHoldout =
                    serde_json::from_str(json).map_err(|e| LedgerError::Corrupt {
                        what: "holdout definition".into(),
                        detail: e.to_string(),
                    })?;
                if let Some(attach) = &holdout.decl.attach {
                    attach.check().map_err(|detail| LedgerError::Corrupt {
                        what: format!("holdout definition `{}`", holdout.name),
                        detail,
                    })?;
                }
                Ok(holdout)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{run, task, temp_ledger};
    use super::*;

    fn stored_definition(attach: serde_json::Value) -> String {
        serde_json::json!({
            "name": "h",
            "repo": "r",
            "store": "s",
            "git_ref": "main",
            "sha": "abc",
            "decl": {
                "path": "p.rs",
                "overlay": "tests/holdout",
                "command": { "argv": ["true"], "junit": "j.xml" },
                "attach": attach,
            },
            "digest": "d",
        })
        .to_string()
    }

    fn store(ledger: &Ledger, run_id: &RunId, definition_json: &str) {
        ledger
            .conn
            .execute(
                "INSERT INTO holdout_definitions
                    (run_id, name, definition_json, digest, source)
                 VALUES (?1, 'h', ?2, 'd', 'attached')",
                params![run_id.as_str(), definition_json],
            )
            .expect("a stored definition");
    }

    #[test]
    fn a_stored_attach_is_revalidated_when_read_back() {
        let (ledger, _dir) = temp_ledger();
        let run_id = run("run-attach");
        ledger
            .insert_run(&run_id, "/repo", None, &task("run-attach"), "rk")
            .expect("run");
        store(
            &ledger,
            &run_id,
            &stored_definition(serde_json::json!({
                "task_types": ["feature"],
                "paths": ["src/**"],
            })),
        );
        assert_eq!(
            ledger
                .attached_holdout_definitions(&run_id)
                .expect("a valid attach loads")
                .len(),
            1
        );
        ledger
            .conn
            .execute("DELETE FROM holdout_definitions", [])
            .expect("clear");
        store(
            &ledger,
            &run_id,
            &stored_definition(serde_json::json!({ "task_types": [], "paths": ["src/**"] })),
        );
        let refused = ledger
            .attached_holdout_definitions(&run_id)
            .expect_err("an invalid attach is refused");
        assert!(
            matches!(refused, LedgerError::Corrupt { .. }),
            "{refused:?}"
        );
    }
}
