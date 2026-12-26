//! Typed final-outcome feedback (SPEC §20).
//!
//! After acceptance, a candidate's later life — merged unchanged, needed
//! a correction, backed out, or a later confirmed regression — is
//! attributed to the candidate AND the strategy that actually produced
//! it, never floated as an unscoped opinion. Absence of feedback is not
//! a positive label; nothing here records that.

use serde::{Deserialize, Serialize};

use crate::policy::Tier;

/// What actually happened to an accepted candidate later (SPEC §20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    /// Merged and unchanged.
    AcceptedUnchanged,
    /// Needed a correction; carries a [`CorrectionMagnitude`].
    Corrected,
    /// Backed out.
    Reverted,
    /// A later user-reported regression was confirmed.
    ConfirmedRegression,
    /// A person's statement that the accepted candidate was abandoned
    /// for reasons unrelated to its quality, so it was never shipped.
    /// Never inferred. Distinct from [`OutcomeKind::Reverted`], which
    /// was shipped and then backed out (issue #99).
    NeverShipped,
}

impl OutcomeKind {
    /// Every variant, for a caller that has to enumerate them — the
    /// round-trip property test, and the labelling test that pairs each
    /// kind against the one predicate that classifies it.
    ///
    /// The length is fixed, so a variant added to the enum without being
    /// added here does not compile the `match` that walks it. Same shape
    /// as [`greenlift_core::lifecycle::State::ALL`].
    pub const ALL: [Self; 5] = [
        Self::AcceptedUnchanged,
        Self::Corrected,
        Self::Reverted,
        Self::ConfirmedRegression,
        Self::NeverShipped,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AcceptedUnchanged => "accepted_unchanged",
            Self::Corrected => "corrected",
            Self::Reverted => "reverted",
            Self::ConfirmedRegression => "confirmed_regression",
            Self::NeverShipped => "never_shipped",
        }
    }

    /// The inverse of [`OutcomeKind::as_str`]. `None` is a name this
    /// greenlift does not know — a newer greenlift's kind, or a hand-edited row.
    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "accepted_unchanged" => Some(Self::AcceptedUnchanged),
            "corrected" => Some(Self::Corrected),
            "reverted" => Some(Self::Reverted),
            "confirmed_regression" => Some(Self::ConfirmedRegression),
            "never_shipped" => Some(Self::NeverShipped),
            _ => None,
        }
    }

    /// Whether an accepted change is still standing under this outcome —
    /// the primary "cost per accepted change" denominator is only
    /// meaningful for changes that were not later taken back. Only
    /// `reverted` withdraws the change itself; a correction or a
    /// confirmed regression are later facts about a change that is still
    /// in the tree. A never-shipped change is not in the tree at all, so
    /// it does not stand either.
    pub fn withdraws_acceptance(self) -> bool {
        match self {
            Self::Reverted | Self::NeverShipped => true,
            Self::AcceptedUnchanged | Self::Corrected | Self::ConfirmedRegression => false,
        }
    }

    /// Whether a person said the accepted change was never shipped,
    /// which takes it out of the accepted count altogether — unlike a
    /// `reverted` change, which was accepted, shipped and taken back.
    /// Its cost stays in the numerator: the money was spent.
    pub fn leaves_accepted(self) -> bool {
        match self {
            Self::NeverShipped => true,
            Self::AcceptedUnchanged
            | Self::Corrected
            | Self::Reverted
            | Self::ConfirmedRegression => false,
        }
    }
}

/// A correction's size, in the fraction of the accepted candidate's
/// content the correction touched — `0.0` excluded, since "corrected"
/// with nothing changed is "accepted unchanged" mislabeled.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
// Deserialized THROUGH the constructor: a derived impl would let a
// stored `0.0` or a negative back in as a valid typed value, so a row
// nobody could have written through `new` would read as one that was.
#[serde(try_from = "f64")]
pub struct CorrectionMagnitude(f64);

impl TryFrom<f64> for CorrectionMagnitude {
    type Error = MagnitudeError;

    fn try_from(value: f64) -> std::result::Result<Self, Self::Error> {
        Self::new(value)
    }
}

/// Why a magnitude value could not be recorded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MagnitudeError {
    /// Not a finite, positive number.
    NotPositive(f64),
}

impl std::fmt::Display for MagnitudeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPositive(value) => {
                write!(
                    f,
                    "a correction magnitude must be a positive number, got {value}"
                )
            }
        }
    }
}

impl std::error::Error for MagnitudeError {}

impl CorrectionMagnitude {
    pub fn new(value: f64) -> Result<Self, MagnitudeError> {
        if value.is_finite() && value > 0.0 {
            Ok(Self(value))
        } else {
            Err(MagnitudeError::NotPositive(value))
        }
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

/// The strategy that actually produced a candidate — read off the
/// ledger's attempt and usage records, never asked of the user (SPEC
/// §20: feedback is attributed to the strategy, and only the ledger
/// knows what actually ran).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Strategy {
    /// The tier the run's first attempt was dispatched at.
    pub tier: Tier,
    /// Distinct models that actually ran, from usage events.
    pub models: Vec<String>,
    /// Whether the ladder moved to an escalation attempt.
    pub escalated: bool,
}

/// Everything an outcome carries beyond its kind: the exact candidate,
/// the strategy that produced it, an optional correction magnitude,
/// evidence references and who is recording it (SPEC §20).
///
/// `candidate_sha` is optional: a run accepted through a person's
/// approval (`greenlift decide --answer approve`) on a contract interrupted
/// before verification never wrote a receipt, and a receipt is the only
/// place a candidate identity comes from. Feedback about such a run is
/// still worth recording; it just has no candidate to name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeDetail {
    pub candidate_sha: Option<String>,
    pub strategy: Strategy,
    pub correction_magnitude: Option<CorrectionMagnitude>,
    pub evidence: Vec<String>,
    pub actor: String,
    /// Free-text context for this outcome (issue #98), the same shape as
    /// `greenlift decide --note`. Additive: `#[serde(default)]` so a row
    /// stored before this field existed still reads back as `None`.
    #[serde(default)]
    pub note: Option<String>,
    /// Who or what produced the row: `detected` for a revert greenlift found
    /// in git itself (`learn::revert`). Additive like `note`: a row stored
    /// before this field existed reads back as `None`, and `None` is not
    /// written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// `OutcomeDetail::source` of an outcome the orchestrator reported through
/// the plugin: stored only when the plugin's decide nonce verified
/// (`greenlift feedback --proof-stdin`, ADR-0004).
pub const SOURCE_ORCHESTRATOR: &str = "orchestrator";

/// `OutcomeDetail::source` of an outcome recorded from a command line
/// without a verified plugin nonce: it labels like any outcome and is left
/// out of the orchestrator-against-git agreement.
pub const SOURCE_CLI: &str = "cli";

/// A typed outcome: a kind together with the detail its kind requires.
/// Constructed only through [`Outcome::new`], so a stored row can never
/// carry a magnitude a `reverted` outcome refuses, or lack one a
/// `corrected` outcome requires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub kind: OutcomeKind,
    pub detail: OutcomeDetail,
}

/// Why an outcome could not be constructed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutcomeError {
    /// This kind requires a correction magnitude and none was given.
    MagnitudeRequired(OutcomeKind),
    /// This kind refuses a correction magnitude and one was given.
    MagnitudeRefused(OutcomeKind),
}

impl std::fmt::Display for OutcomeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MagnitudeRequired(kind) => write!(
                f,
                "outcome `{}` requires a correction magnitude",
                kind.as_str()
            ),
            Self::MagnitudeRefused(kind) => write!(
                f,
                "outcome `{}` refuses a correction magnitude",
                kind.as_str()
            ),
        }
    }
}

impl std::error::Error for OutcomeError {}

impl Outcome {
    pub fn new(kind: OutcomeKind, detail: OutcomeDetail) -> Result<Self, OutcomeError> {
        let has_magnitude = detail.correction_magnitude.is_some();
        match kind {
            OutcomeKind::Corrected if !has_magnitude => Err(OutcomeError::MagnitudeRequired(kind)),
            OutcomeKind::Corrected => Ok(Self { kind, detail }),
            OutcomeKind::AcceptedUnchanged
            | OutcomeKind::Reverted
            | OutcomeKind::ConfirmedRegression
            | OutcomeKind::NeverShipped
                if has_magnitude =>
            {
                Err(OutcomeError::MagnitudeRefused(kind))
            }
            OutcomeKind::AcceptedUnchanged
            | OutcomeKind::Reverted
            | OutcomeKind::ConfirmedRegression
            | OutcomeKind::NeverShipped => Ok(Self { kind, detail }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail(magnitude: Option<CorrectionMagnitude>) -> OutcomeDetail {
        OutcomeDetail {
            candidate_sha: Some("abc123".into()),
            strategy: Strategy {
                tier: Tier::Implementation,
                models: vec!["sonnet".into()],
                escalated: false,
            },
            correction_magnitude: magnitude,
            evidence: vec![],
            actor: "a reviewer".into(),
            note: None,
            source: None,
        }
    }

    /// A person's approval (`greenlift decide --answer approve`) can accept
    /// a run that never wrote a receipt, so an outcome about it has no
    /// candidate to name. `Outcome::new` does not require one.
    #[test]
    fn a_candidate_sha_is_optional() {
        let mut without_candidate = detail(None);
        without_candidate.candidate_sha = None;
        assert!(Outcome::new(OutcomeKind::AcceptedUnchanged, without_candidate).is_ok());
    }

    #[test]
    fn corrected_requires_a_magnitude() {
        assert_eq!(
            Outcome::new(OutcomeKind::Corrected, detail(None)),
            Err(OutcomeError::MagnitudeRequired(OutcomeKind::Corrected))
        );
        let magnitude = CorrectionMagnitude::new(0.2).expect("magnitude");
        assert!(Outcome::new(OutcomeKind::Corrected, detail(Some(magnitude))).is_ok());
    }

    #[test]
    fn accepted_unchanged_refuses_a_magnitude() {
        let magnitude = CorrectionMagnitude::new(0.2).expect("magnitude");
        assert_eq!(
            Outcome::new(OutcomeKind::AcceptedUnchanged, detail(Some(magnitude))),
            Err(OutcomeError::MagnitudeRefused(
                OutcomeKind::AcceptedUnchanged
            ))
        );
        assert!(Outcome::new(OutcomeKind::AcceptedUnchanged, detail(None)).is_ok());
    }

    #[test]
    fn reverted_and_confirmed_regression_also_refuse_a_magnitude() {
        let magnitude = CorrectionMagnitude::new(0.2).expect("magnitude");
        assert_eq!(
            Outcome::new(OutcomeKind::Reverted, detail(Some(magnitude))),
            Err(OutcomeError::MagnitudeRefused(OutcomeKind::Reverted))
        );
        assert_eq!(
            Outcome::new(OutcomeKind::ConfirmedRegression, detail(Some(magnitude))),
            Err(OutcomeError::MagnitudeRefused(
                OutcomeKind::ConfirmedRegression
            ))
        );
    }

    #[test]
    fn a_magnitude_must_be_positive_and_finite() {
        assert!(CorrectionMagnitude::new(0.0).is_err());
        assert!(CorrectionMagnitude::new(-1.0).is_err());
        assert!(CorrectionMagnitude::new(f64::NAN).is_err());
        assert!(CorrectionMagnitude::new(f64::INFINITY).is_err());
        assert!(CorrectionMagnitude::new(0.5).is_ok());
    }

    #[test]
    fn kind_round_trips_through_its_stored_string() {
        for kind in OutcomeKind::ALL {
            assert_eq!(OutcomeKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(OutcomeKind::parse("not-a-kind"), None);
    }

    /// A row stored before `note` existed carries no `note` key at all.
    /// `#[serde(default)]` must read that back as `None`, not refuse to
    /// parse the row.
    #[test]
    fn a_detail_without_a_stored_note_field_parses_as_no_note() {
        let json = r#"{
            "candidate_sha": "abc123",
            "strategy": {"tier": "implementation", "models": ["sonnet"], "escalated": false},
            "correction_magnitude": null,
            "evidence": [],
            "actor": "a reviewer"
        }"#;
        let parsed: OutcomeDetail = serde_json::from_str(json).expect("parses");
        assert_eq!(parsed.note, None);
    }

    #[test]
    fn only_reverted_and_never_shipped_withdraw_acceptance() {
        assert!(OutcomeKind::Reverted.withdraws_acceptance());
        assert!(OutcomeKind::NeverShipped.withdraws_acceptance());
        assert!(!OutcomeKind::AcceptedUnchanged.withdraws_acceptance());
        assert!(!OutcomeKind::Corrected.withdraws_acceptance());
        assert!(!OutcomeKind::ConfirmedRegression.withdraws_acceptance());
    }

    /// Shipped-then-backed-out and never-shipped are different facts: a
    /// reverted change stays in the accepted count, a never-shipped one
    /// leaves it.
    #[test]
    fn only_never_shipped_leaves_the_accepted_count() {
        for kind in OutcomeKind::ALL {
            assert_eq!(
                kind.leaves_accepted(),
                kind == OutcomeKind::NeverShipped,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn never_shipped_refuses_a_magnitude() {
        let magnitude = CorrectionMagnitude::new(0.2).expect("magnitude");
        assert_eq!(
            Outcome::new(OutcomeKind::NeverShipped, detail(Some(magnitude))),
            Err(OutcomeError::MagnitudeRefused(OutcomeKind::NeverShipped))
        );
        assert!(Outcome::new(OutcomeKind::NeverShipped, detail(None)).is_ok());
    }

    #[test]
    fn a_row_stored_without_source_reads_back_and_a_detected_one_round_trips() {
        let mut value = serde_json::to_value(detail(None)).unwrap();
        value.as_object_mut().unwrap().remove("source");
        value.as_object_mut().unwrap().remove("note");
        let old: OutcomeDetail = serde_json::from_value(value).unwrap();
        assert_eq!(old.source, None);
        assert!(serde_json::to_value(&old).unwrap().get("source").is_none());

        let mut detected = detail(None);
        detected.source = Some("detected".into());
        let json = serde_json::to_string(&detected).unwrap();
        let back: OutcomeDetail = serde_json::from_str(&json).unwrap();
        assert_eq!(back, detected);
        assert_eq!(back.source.as_deref(), Some("detected"));
    }
}
