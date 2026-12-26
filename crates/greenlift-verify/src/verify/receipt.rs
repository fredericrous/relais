//! The runner receipt and the review records it carries.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use greenlift_core::contract::Kind;
use greenlift_core::ids::canonical_json_hash;
use greenlift_core::money::{CostCompleteness, MicroUsd};

use super::{CriterionOutcome, HoldoutRun, IndependenceSummary, VerificationReport};

/// A runner receipt (SPEC §12). Written by the runner into the ledger and
/// the run's artifact directory; a worker JSON document cannot impersonate
/// one because only `store_receipt` writes this shape and the ledger never
/// reads it back from worker output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub run_id: String,
    pub candidate_sha: String,
    pub base_sha: String,
    pub contract_hash: String,
    pub policy_hash: String,
    pub outcome: String,
    pub verification: VerificationReport,
    /// What the run was for. A receipt without it is a change, which is
    /// what every receipt written before it was.
    #[serde(default = "change_kind")]
    pub kind: Kind,
    /// The candidate a `kind: verify` run applied, as it was resolved
    /// once at validation (SPEC §8). Absent on every other receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<greenlift_core::contract::ResolvedCandidate>,
    /// The run this one was launched to follow, and the scope it widened
    /// (SPEC §9). Absent on every run an intent did not launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<greenlift_core::contract::Predecessor>,
    pub models_used: Vec<String>,
    pub attempts: u32,
    pub cost_completeness: CostCompleteness,
    pub cost: MicroUsd,
    /// Per-criterion settlement: whether each acceptance criterion was
    /// met, and by which evidence. Defaults to empty so a receipt
    /// written before this existed still parses (SPEC §12).
    #[serde(default)]
    pub criteria: Vec<CriterionOutcome>,
    /// How independent the mandatory criteria's evidence was, taken
    /// together; `None` when there was nothing mandatory to summarize.
    #[serde(default)]
    pub mandatory_evidence_independence: Option<IndependenceSummary>,
    /// What this receipt records about the recipe that covered the run
    /// (SPEC §6, §12, §17). Three states, because two are not enough: a
    /// receipt written before this field existed recorded nothing either
    /// way (`NotRecorded`, the `serde(default)`), a run whose route is
    /// known but which no recipe covered recorded that fact
    /// (`NoneCovered`), and a covered run names its recipe (`Covered`).
    /// An `Option<CoveringRecipe>` collapsed the first two, so a reader
    /// counting runs a recipe produced would have scored the receipts
    /// already on disk as "no recipe covered" rather than as unknown.
    #[serde(default)]
    pub recipe: greenlift_policy::policy::RecipeRecord,
    /// The hash of the verification PROFILE that actually judged this
    /// candidate (SPEC §12) — not `policy_hash`, which moves whenever
    /// anything in the policy moves, including a recipe promotion that
    /// touches no check. Defaults to an empty string so a receipt written
    /// before this field existed still parses.
    #[serde(default)]
    pub verification_profile_hash: String,
    /// Whether the review this candidate passed was independent of the
    /// model that wrote it (SPEC §10). Taken from the ledger when the
    /// receipt is written, so the two cannot disagree. `NotRecorded` is
    /// the `serde(default)` for receipts written before this existed.
    #[serde(default)]
    pub review: ReviewRecord,
    /// The review level the route settled on (`preflight.decision.review`):
    /// what decided whether a reviewer ran (ADR-0013). Absent on a receipt
    /// written before it existed, which still parses and re-seals as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_level: Option<greenlift_core::contract::Review>,
    /// The rungs that actually ran under this receipt (SPEC §6): tier,
    /// model and effort, initial first. `NotRecorded` on a receipt written
    /// before the ladder existed, which still parses.
    #[serde(default, skip_serializing_if = "LadderRecord::is_not_recorded")]
    pub ladder: LadderRecord,
    /// The distinct efforts the run's worker attempts REQUESTED, in first-use
    /// order (SPEC §12), each read by the ledger's one reader of an
    /// attempt's requested effort. Absent on a receipt written before this
    /// existed, which still parses; empty when no worker attempt is on
    /// record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts_used: Vec<String>,
    /// What became of greenspotter's candidate lines at the review (SPEC §7).
    /// `NotRecorded` on a receipt written before this existed, which still
    /// parses, and on a run whose candidates were never asked for.
    #[serde(default, skip_serializing_if = "CandidatesRecord::is_not_recorded")]
    pub candidates: CandidatesRecord,
    /// What each holdout run established (ADR-0045): name, commit, outcome
    /// and test ids, never the store, the script or its log lines. Absent
    /// on a receipt written before holdouts ran, which still parses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holdouts: Vec<HoldoutRun>,
}

/// What a receipt records about the candidate lines the reviewer was asked
/// to rule on, summed across the parts of a review in parts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidatesRecord {
    #[default]
    NotRecorded,
    /// greenspotter's candidates could not be had; the review ran without them.
    Unavailable { detail: String },
    /// `listed` were put to the reviewer; it ruled `violation` on some and
    /// `fine` on others, and `undisposed` got no ruling. `overflow` is what
    /// greenspotter left out beyond its cap, across rules.
    Counted {
        listed: u64,
        violation: u64,
        fine: u64,
        undisposed: u64,
        overflow: u64,
    },
}

impl CandidatesRecord {
    fn is_not_recorded(&self) -> bool {
        matches!(self, Self::NotRecorded)
    }
}

/// What a receipt records about the ladder that ran. A decomposed run's
/// root dispatches no worker rungs of its own, so it records each
/// package's ladder instead — never its own, which nothing ran.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LadderRecord {
    #[default]
    NotRecorded,
    /// The one run's ladder, initial rung first.
    Single(Vec<greenlift_routing::route::Rung>),
    /// A decomposed run: each package's own ladder, keyed by package id.
    PerPackage(BTreeMap<String, Vec<greenlift_routing::route::Rung>>),
}

impl LadderRecord {
    fn is_not_recorded(&self) -> bool {
        matches!(self, Self::NotRecorded)
    }
}

impl ReviewRecord {
    /// Whether a reviewer read the candidate: `None` on a receipt from
    /// before the record existed, which says nothing either way.
    pub fn reviewed(&self) -> Option<bool> {
        match self {
            Self::NotRecorded => None,
            Self::NoReview | Self::NotRun(_) | Self::Unavailable { .. } => Some(false),
            Self::Independent
            | Self::SameModel
            | Self::SuccessorOnly { .. }
            | Self::AgainstBase { .. }
            | Self::Parts { .. } => Some(true),
            Self::Findings { review, .. } => review.reviewed(),
        }
    }
}

/// The one plain line `greenlift run` and `greenlift report` print for a
/// candidate that edited test or verification inputs no reviewer read
/// (ADR-0013): `tests edited; not reviewed (review: optional)`, the level
/// being the routed one. `None` when nothing was edited, a reviewer read
/// it, or the receipt does not say.
pub fn unreviewed_test_edits_line(
    verification_inputs_changed: &[String],
    reviewed: Option<bool>,
    level: Option<greenlift_core::contract::Review>,
) -> Option<String> {
    if verification_inputs_changed.is_empty() || reviewed != Some(false) {
        return None;
    }
    Some(match level {
        Some(level) => format!("tests edited; not reviewed (review: {level})"),
        None => "tests edited; not reviewed".to_string(),
    })
}

/// What a receipt records about the review of its candidate. A receipt from
/// before this field recorded nothing either way, a run with review off had
/// none, a review either came from another model or from the same model
/// that wrote the candidate, and a person's approval can stand where the
/// review did not run or was unavailable.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRecord {
    #[default]
    NotRecorded,
    NoReview,
    Independent,
    SameModel,
    /// No reviewer ran, and a person accepted the candidate on its checks
    /// alone (`greenlift decide <run> approve`).
    NotRun(ReviewNotRun),
    /// A review was owed and could not be had; a person accepted the
    /// candidate anyway. `detail` is the failure the run recorded.
    Unavailable {
        detail: String,
    },
    /// The review read only this candidate's own changes, because the
    /// predecessor run's dispatch `cleared_by` found nothing in the
    /// inherited tree. The kept patch is the full one; this review did not
    /// read all of it.
    SuccessorOnly {
        same_model: bool,
        cleared_by: String,
    },
    /// The candidate continues a predecessor run, and this review read the
    /// full patch against the base, inherited changes included.
    AgainstBase {
        same_model: bool,
    },
    /// The patch was reviewed in parts (`review-parts`, SPEC §10): every
    /// part, in order, with its hashes and verdict. Parts are always cut from
    /// the full patch against the base, never from a successor-only patch
    /// (`patch_for_review`), so a `Parts` record covers the whole kept patch. `same_model` is true when
    /// the reviewer's model is the one that wrote the candidate.
    Parts {
        same_model: bool,
        parts: Vec<ReviewPartRecord>,
    },
    /// The review found something, the run stopped `review_findings`, and a
    /// person accepted the candidate anyway (`greenlift decide <run> approve`).
    /// `detail` is the findings as the run recorded them; `review` is the
    /// review that found them, with its independence, coverage or parts.
    Findings {
        detail: String,
        review: Box<ReviewRecord>,
    },
}

/// One part of a review in parts as a receipt lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPartRecord {
    /// The part, counted from one, and how many there are.
    pub index: u32,
    pub of: u32,
    /// SHA-256 of the part's patch artifact (`review-parts/<index>.patch`).
    pub patch_sha256: String,
    /// SHA-256 of the reviewer's answer (`review-parts/<index>.<dispatch id>.txt`, the
    /// attempt the manifest names); absent
    /// when the part has none.
    pub result_sha256: Option<String>,
    /// `passed`, `findings`, `unavailable`, `dispatched` or `not_run`.
    pub verdict: String,
}

/// Why no reviewer ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewNotRun {
    /// The candidate patch was larger than one reviewer is given to read.
    OverBudget { patch_bytes: u64, budget_bytes: u64 },
}

impl Receipt {
    /// Whether the receipt's own record accepts the run. An inspection is
    /// accepted when every mandatory criterion is met by its recorded
    /// settlement; a change, and a receipt that records no kind, also
    /// needs every check green, as it always did.
    pub fn accepted_by_settlement(&self) -> bool {
        match self.kind {
            Kind::Inspect => self
                .criteria
                .iter()
                .all(|criterion| !criterion.mandatory || criterion.met),
            Kind::Change => self.verification.accepted(),
        }
    }

    /// A canonical-JSON hash over every field above, computed once at
    /// store time and written beside the row in `receipts.hash` — nothing
    /// ever recomputes it and compares, so it is not the authority hash,
    /// where a moved value kills a trust grant. A receipt written after
    /// `recipe` and `verification_profile_hash` were added SHOULD hash
    /// differently from one written before: it now records more, and
    /// that is exactly what this hash is for. Do not add
    /// `skip_serializing_if` to either field to "stabilize" this hash —
    /// there is nothing on the other end comparing it to a prior value.
    pub fn hash(&self) -> String {
        canonical_json_hash(&serde_json::to_value(self).expect("receipt serializes"))
    }
}

/// The kind of a receipt that records none.
fn change_kind() -> Kind {
    Kind::Change
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::{independence_summary, CheckOutcome, CheckTiming};

    /// `run-65bea577a556f-f2bc`, verbatim.
    const PRE_FIELD_RECEIPT_1: &str = r#"{"run_id":"run-65bea577a556f-f2bc","candidate_sha":"345dd682748b54808465283a682415e95631b90a","base_sha":"7323b4423a7fc56b1eeffc3bab0d75257b36809f","contract_hash":"ede951fb37e8da587f264038e938afbbe66b59eb22449e999ef7c2f9c549d54d","policy_hash":"69e18988be2d101ac459ddb33bec0137e9c33788467239fb7398506411a3efc5","outcome":"accepted","verification":{"candidate_sha":"345dd682748b54808465283a682415e95631b90a","base_sha":"7323b4423a7fc56b1eeffc3bab0d75257b36809f","contract_hash":"ede951fb37e8da587f264038e938afbbe66b59eb22449e999ef7c2f9c549d54d","policy_hash":"69e18988be2d101ac459ddb33bec0137e9c33788467239fb7398506411a3efc5","checks":[{"label":"make@c1c4713f","argv":["make","check"],"exit":0,"timed_out":false,"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65bea577a556f-f2bc/logs/attempt1-cmd0.log","log_sha256":"6fa3d38941fce387c373c4b90cab582437b7d5547c852b141d9db1d025b5e275"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false},"models_used":["haiku"],"attempts":1,"cost_completeness":"actual","cost":138390}"#;

    /// `run-65beaee85956b-21f7`, verbatim.
    const PRE_FIELD_RECEIPT_2: &str = r#"{"run_id":"run-65beaee85956b-21f7","candidate_sha":"e75c1b7e797f8ce5f09106314019e38c12d4b06e","base_sha":"af485569242c901edbf8b0aa8d079da339899571","contract_hash":"07597e4e79d6b5db303848faef5a83092b91f93585630e59bc39b81100126a06","policy_hash":"f2934f557150d4cbe84a57ee2cec03a662027d4f47908aceab40877f5cc470f4","outcome":"accepted","verification":{"candidate_sha":"e75c1b7e797f8ce5f09106314019e38c12d4b06e","base_sha":"af485569242c901edbf8b0aa8d079da339899571","contract_hash":"07597e4e79d6b5db303848faef5a83092b91f93585630e59bc39b81100126a06","policy_hash":"f2934f557150d4cbe84a57ee2cec03a662027d4f47908aceab40877f5cc470f4","checks":[{"label":"make@c1c4713f","argv":["make","check"],"exit":0,"timed_out":false,"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65beaee85956b-21f7/logs/attempt1-cmd0.log","log_sha256":"90533b7d5a7d3ec544b155a283a083b4d27c8ac5f55057de495d88b0d3face9c"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false},"models_used":["claude-sonnet-5"],"attempts":1,"cost_completeness":"actual","cost":348456}"#;

    /// `run-65c083902dd9a-32f2`, verbatim.
    const PRE_FIELD_RECEIPT_3: &str = r#"{"run_id":"run-65c083902dd9a-32f2","candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","outcome":"accepted","verification":{"candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-haiku-4-5"],"attempts":1,"cost_completeness":"actual","cost":76325}"#;

    /// `run-65c08aba5fed0-429e`, verbatim.
    const PRE_FIELD_RECEIPT_4: &str = r#"{"run_id":"run-65c08aba5fed0-429e","candidate_sha":"e0c65a0f6993b5b9489db23c2a6dc8143f945f9d","base_sha":"e92a4be3684bef060dd5a075da4e009c8dc8089e","contract_hash":"f7dd1092bd32328c159d8d8ba8a01471538f12e2439c5c9f23d65e226720eb30","policy_hash":"2b7c659066ba2a659aa34d02280146c592e330138b8882b4392e308aee2bb5d5","outcome":"accepted","verification":{"candidate_sha":"e0c65a0f6993b5b9489db23c2a6dc8143f945f9d","base_sha":"e92a4be3684bef060dd5a075da4e009c8dc8089e","contract_hash":"f7dd1092bd32328c159d8d8ba8a01471538f12e2439c5c9f23d65e226720eb30","policy_hash":"2b7c659066ba2a659aa34d02280146c592e330138b8882b4392e308aee2bb5d5","checks":[{"label":"npm@e7f1a614","argv":["npm","run","typecheck"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c08aba5fed0-429e/logs/attempt1-cmd0.log","log_sha256":"31bf9ff6ae9452c00bbe693aafea5619651b2efe5321e7b5766c299750179b66"},{"label":"npm@edad09f9","argv":["npm","run","lint"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c08aba5fed0-429e/logs/attempt1-cmd1.log","log_sha256":"31906c88b30cdcd0543e47c386c5582d9b9c21c5b9503e2793fdefaed291bc7f"},{"label":"npm@86ddd8f4","argv":["npm","run","test:unit"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c08aba5fed0-429e/logs/attempt1-cmd2.log","log_sha256":"e63c1bb67c5730abb9e6c097435e17b83e02237bc6c55d5ebebb5472e1cc975e"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-sonnet-5"],"attempts":1,"cost_completeness":"actual","cost":274002}"#;

    /// `run-65c37c19bbf9a-6c72`, verbatim.
    const PRE_FIELD_RECEIPT_5: &str = r#"{"run_id":"run-65c37c19bbf9a-6c72","candidate_sha":"de92ac635059652489d624b90f4dc8d84a26605e","base_sha":"d931ba8f4349d51d96fc9b3984a380a9212e109b","contract_hash":"33758fefa04dd12414def1df5217602247293dc68b831f3e72d1b180211760d9","policy_hash":"5e5e9d7d08e3d279c63891709b2b657211950e5ee4c0647da6ae8c8bc12be398","outcome":"accepted","verification":{"candidate_sha":"de92ac635059652489d624b90f4dc8d84a26605e","base_sha":"d931ba8f4349d51d96fc9b3984a380a9212e109b","contract_hash":"33758fefa04dd12414def1df5217602247293dc68b831f3e72d1b180211760d9","policy_hash":"5e5e9d7d08e3d279c63891709b2b657211950e5ee4c0647da6ae8c8bc12be398","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c37c19bbf9a-6c72/logs/attempt1-cmd0.log","log_sha256":"b74a0eb6cf67db1a7499901e1aa8a0afd7aa7163dec30e96b21443bf0a1ba9fb"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":["crates/greenlift/tests/release_scenarios.rs"],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-sonnet-5"],"attempts":1,"cost_completeness":"actual","cost":9924800,"criteria":[{"id":"c-e2744e354c19","statement":"`make check` passes (fmt, clippy -D warnings, tests, msrv, audit, scripts/check-module-cycles.py).","mandatory":true,"met":true},{"id":"amont-gate-is-evidence","statement":"A declared acceptance criterion can name an amont gate as its evidence, alongside the named check, test, review and sign-off it can name today, and `independent()` counts it as independent ground truth because the gate ran outside this run and its attestation is signed.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"asks-amont-not-its-notes","statement":"Whether a gate is covered is asked of amont through its documented interface \u2014 `amont attest covered`, run against the candidate's own tree \u2014 and never by reading `refs/notes/amont-attest`, parsing an attestation format, or invoking a signature verifier here. The gate and its attestation stay amont's to own (SPEC \u00a710, \u00a718), and a test asserts greenlift runs that command rather than reaching for git notes or ssh-keygen.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"uncovered-gate-is-a-gap","statement":"A mandatory criterion naming a gate that amont does not report as covered becomes a gap in the existing verification report, refused by the mechanism that already refuses gaps \u2014 never a second acceptance path. This is the safe direction even though `amont attest covered` is fail-open by design (it prints nothing and exits 0 on any failure), because a gate whose name does not appear is treated as uncovered whatever the reason.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"gap-says-what-it-cannot-know","statement":"Because that interface cannot distinguish an absent attestation from one whose signature failed to verify, the gap's message says so rather than asserting a cause it does not know, and names `amont attest covered` as the command a person can run to see the same answer.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"coverage-is-recorded-as-evidence","statement":"A gate amont reports as covered records an external attestation evidence row against the run and the criterion it answers, naming amont as the tool and the candidate sha as the subject, so the receipt and `greenlift explain` show what settled the criterion and where it came from.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"unavailable-amont-is-a-gap","statement":"An amont that is absent, too old to have the subcommand, or fails for any other reason is a gap naming the cause, never a silent pass and never a crash \u2014 greenlift reports what it could not establish.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"coherent","statement":"The change reads as one idea, and nothing in it lets greenlift conclude a gate passed on evidence amont did not give it.","mandatory":false,"met":true,"evidence":{"kind":"llm_review"}},{"id":"c-cca6cd9cef5b","statement":"No new `_ =>` arm over an enum this crate owns, no new bool parameter, no new `#[allow]`, and every new silencing of a fallible operation carries a one-line reason at the site.","mandatory":true,"met":true},{"id":"c-f86c85776acf","statement":"The CHANGELOG gains an entry under the unreleased heading, and docs/SPEC.md says the same where it already describes acceptance evidence and amont ownership.","mandatory":true,"met":true}],"mandatory_evidence_independence":"partly_independent"}"#;

    /// A receipt in the shape written once timings were recorded (t09):
    /// `timing` on the check and on each attempt, one of them `cached`.
    const TIMED_RECEIPT_6: &str = r#"{"run_id":"run-65c083902dd9a-32f2","candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","outcome":"accepted","verification":{"candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000},"attempts":[{"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","applied_limit_ms":0,"clipped":false,"timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000}},{"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","applied_limit_ms":0,"clipped":false,"timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000,"cached":true}}]}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-haiku-4-5"],"attempts":1,"cost_completeness":"actual","cost":76325}"#;

    /// A receipt of a verification that carried a pass from attempt 1.
    const CARRIED_RECEIPT_7: &str = r#"{"run_id":"run-65c083902dd9a-32f2","candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","outcome":"accepted","verification":{"candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/greenlift/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000,"cached":true},"carried_from":"attempt1"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-haiku-4-5"],"attempts":1,"cost_completeness":"actual","cost":76325}"#;

    /// The receipts actually on this machine's disk, verbatim, all parse.
    ///
    /// The first two predate `CheckOutcome::ended` (#24), which had no
    /// default, so they were unreadable (#108); they now read the end
    /// as unrecorded, never as any `Ended`, and an unrecorded end does
    /// not pass. All five read the fields added later (`recipe`,
    /// `verification_profile_hash`) as unrecorded.
    #[test]
    fn receipts_already_on_disk_still_parse() {
        const PARSES: &[&str] = &[
            PRE_FIELD_RECEIPT_1,
            PRE_FIELD_RECEIPT_2,
            PRE_FIELD_RECEIPT_3,
            PRE_FIELD_RECEIPT_4,
            PRE_FIELD_RECEIPT_5,
            TIMED_RECEIPT_6,
        ];
        const UNRECORDED_END: &[&str] = &[PRE_FIELD_RECEIPT_1, PRE_FIELD_RECEIPT_2];

        for (n, json) in PARSES.iter().enumerate() {
            let receipt: Receipt = serde_json::from_str(json)
                .unwrap_or_else(|e| panic!("stored receipt {n} must still parse: {e}"));
            assert_eq!(
                receipt.recipe,
                greenlift_policy::policy::RecipeRecord::NotRecorded,
                "receipt {n} recorded nothing about a recipe, and must read as such"
            );
            assert!(
                receipt.verification_profile_hash.is_empty(),
                "receipt {n} named no verification profile hash"
            );
            assert!(!receipt.run_id.is_empty(), "receipt {n} keeps its run id");
            assert!(
                receipt.efforts_used.is_empty(),
                "receipt {n} predates `efforts_used`, and must read as none recorded"
            );
            assert!(
                serde_json::to_value(&receipt)
                    .expect("receipt serializes")
                    .get("efforts_used")
                    .is_none(),
                "an empty `efforts_used` is not written back"
            );
            // Older than ADR-0013: no `review_level`, no `report_exists`,
            // and nothing said of the review, so no unreviewed-tests line.
            assert_eq!(receipt.review_level, None, "receipt {n}");
            assert!(
                serde_json::to_value(&receipt)
                    .expect("receipt serializes")
                    .get("review_level")
                    .is_none(),
                "an absent `review_level` is not written back"
            );
            assert_eq!(receipt.review.reviewed(), None, "receipt {n}");
            assert_eq!(
                unreviewed_test_edits_line(
                    &receipt.verification.verification_inputs_changed,
                    receipt.review.reviewed(),
                    receipt.review_level,
                ),
                None
            );
            assert_eq!(
                independence_summary(&receipt.criteria),
                receipt.mandatory_evidence_independence,
                "receipt {n} re-seals as it was"
            );
        }

        for (n, json) in UNRECORDED_END.iter().enumerate() {
            let receipt: Receipt = serde_json::from_str(json)
                .unwrap_or_else(|e| panic!("stored receipt {n} without `ended` must parse: {e}"));
            assert!(!receipt.verification.checks.is_empty());
            for check in &receipt.verification.checks {
                assert_eq!(check.ended.recorded(), None, "no termination is invented");
                assert!(check.failed(), "an unrecorded end never passes");
            }
            let again: Receipt = serde_json::from_str(&serde_json::to_string(&receipt).unwrap())
                .expect("the receipt round-trips");
            assert_eq!(again, receipt);
        }
        for (n, json) in PARSES[..5].iter().enumerate() {
            let receipt: Receipt = serde_json::from_str(json).expect("parses");
            for check in &receipt.verification.checks {
                assert_eq!(check.timing, None, "receipt {n} predates timings");
            }
        }
        let timed: Receipt = serde_json::from_str(TIMED_RECEIPT_6).expect("parses");
        let check = &timed.verification.checks[0];
        assert_eq!(check.timing.as_ref().map(|t| t.run_ms), Some(298_000));
        assert_eq!(check.attempts.len(), 2);
        assert!(check.attempts[1].timing.as_ref().is_some_and(|t| t.cached));
        let again: Receipt =
            serde_json::from_str(&serde_json::to_string(&timed).expect("serializes"))
                .expect("round-trips");
        assert_eq!(again, timed);
    }

    /// A receipt written before carrying existed reads `carried_from` as
    /// absent and writes it back absent (no `carried_from` key), so the
    /// pinned receipts stay what they were; the pinned carried receipt names
    /// its attempt, round-trips and serializes to the same bytes.
    #[test]
    fn carried_from_is_absent_in_old_receipts_and_round_trips_when_present() {
        for json in [
            PRE_FIELD_RECEIPT_1,
            PRE_FIELD_RECEIPT_2,
            PRE_FIELD_RECEIPT_3,
            PRE_FIELD_RECEIPT_4,
            PRE_FIELD_RECEIPT_5,
            TIMED_RECEIPT_6,
        ] {
            let receipt: Receipt = serde_json::from_str(json).expect("parses");
            assert!(receipt
                .verification
                .checks
                .iter()
                .all(|check| check.carried_from.is_none()));
            let written = serde_json::to_string(&receipt).expect("serializes");
            assert!(!written.contains("carried_from"), "{written}");
            let again: Receipt = serde_json::from_str(&written).expect("round-trips");
            assert_eq!(again, receipt);
        }
        let carried: Receipt = serde_json::from_str(CARRIED_RECEIPT_7).expect("parses");
        let check = &carried.verification.checks[0];
        assert_eq!(check.carried_from.as_deref(), Some("attempt1"));
        assert!(check.timing.as_ref().is_some_and(|timing| timing.cached));
        let written = serde_json::to_string(&carried).expect("serializes");
        assert!(
            written.contains(r#""carried_from":"attempt1""#),
            "{written}"
        );
        let again: Receipt = serde_json::from_str(&written).expect("round-trips");
        assert_eq!(again, carried);
        assert_eq!(
            serde_json::to_string(&again).expect("serializes"),
            written,
            "the carried receipt serializes to the same bytes"
        );
        let mut built: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("parses");
        let ran = built.verification.checks.remove(0);
        built.verification.checks.push(ran.carried("attempt1"));
        assert_eq!(
            built.verification.checks[0].carried_from.as_deref(),
            Some("attempt1")
        );
    }

    /// A receipt written with timings: a check's and each attempt's timing
    /// round-trip, and the receipt still parses with every older field
    /// absent. `reused` marks the check and its attempts `cached`.
    #[test]
    fn a_receipt_with_check_timings_round_trips() {
        let mut receipt: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("parses");
        let timing = |queued: &str| CheckTiming {
            queued_at: queued.to_string(),
            admitted_at: Some("2026-11-01T10:00:02.000Z".into()),
            started_at: Some("2026-11-01T10:00:02.000Z".into()),
            ended_at: "2026-11-01T10:05:00.000Z".into(),
            slot_wait_ms: 2000,
            run_ms: 298_000,
            cached: false,
        };
        let check = &mut receipt.verification.checks[0];
        check.timing = Some(timing("2026-11-01T10:00:00.000Z"));
        check.attempts = vec![check.attempt(), check.attempt()];
        let json = serde_json::to_string(&receipt).expect("serializes");
        assert!(json.contains("\"slot_wait_ms\":2000"), "{json}");
        assert!(
            !json.contains("\"cached\""),
            "a fresh run writes no cached flag"
        );
        let again: Receipt = serde_json::from_str(&json).expect("round-trips");
        assert_eq!(again, receipt);

        let reused = again.verification.checks[0].clone().reused();
        assert!(reused.timing.as_ref().is_some_and(|t| t.cached));
        assert!(reused
            .attempts
            .iter()
            .all(|a| a.timing.as_ref().is_some_and(|t| t.cached)));
        let untimed = CheckOutcome {
            timing: None,
            attempts: Vec::new(),
            ..reused
        }
        .reused();
        assert_eq!(
            untimed.timing, None,
            "nothing is invented for an untimed outcome"
        );
    }

    /// `baseline_proven` (S2) is newer than every stored receipt: an old one
    /// reads `false`, a new one reads what it says, and `true` survives a
    /// round trip.
    #[test]
    fn a_receipt_without_baseline_proven_reads_false() {
        let old: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("old receipt parses");
        assert!(!old.verification.baseline_proven);
        let proven = PRE_FIELD_RECEIPT_3.replace(
            "\"baseline_cache_refused\":null",
            "\"baseline_cache_refused\":null,\"baseline_proven\":true",
        );
        assert_ne!(proven, PRE_FIELD_RECEIPT_3, "the fixture holds the anchor");
        let new: Receipt = serde_json::from_str(&proven).expect("new receipt parses");
        assert!(new.verification.baseline_proven);
        let again: Receipt = serde_json::from_str(&serde_json::to_string(&new).unwrap())
            .expect("the receipt round-trips");
        assert!(again.verification.baseline_proven);
        assert_eq!(again, new);
    }

    /// `baseline_deferred` (ADR-0013) is newer than every stored receipt:
    /// an old one reads `false`, and `true` survives a round trip.
    #[test]
    fn a_receipt_without_baseline_deferred_reads_false() {
        let old: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("old receipt parses");
        assert!(!old.verification.baseline_deferred);
        let deferred = PRE_FIELD_RECEIPT_3.replace(
            "\"baseline_cache_refused\":null",
            "\"baseline_cache_refused\":null,\"baseline_deferred\":true",
        );
        assert_ne!(
            deferred, PRE_FIELD_RECEIPT_3,
            "the fixture holds the anchor"
        );
        let new: Receipt = serde_json::from_str(&deferred).expect("new receipt parses");
        assert!(new.verification.baseline_deferred);
        let again: Receipt = serde_json::from_str(&serde_json::to_string(&new).unwrap())
            .expect("the receipt round-trips");
        assert_eq!(again, new);
    }

    /// A review-findings record keeps the review that found them, whatever
    /// its shape, and answers `reviewed()` as that review does. Records
    /// written before the variant still parse, and the new one round-trips.
    #[test]
    fn a_findings_record_wraps_the_review_that_found_them() {
        let parts = ReviewRecord::Parts {
            same_model: false,
            parts: vec![ReviewPartRecord {
                index: 1,
                of: 1,
                patch_sha256: "p".into(),
                result_sha256: Some("r".into()),
                verdict: "findings".into(),
            }],
        };
        for inner in [
            ReviewRecord::SameModel,
            ReviewRecord::SuccessorOnly {
                same_model: true,
                cleared_by: "dispatch-1".into(),
            },
            parts,
            ReviewRecord::NotRecorded,
        ] {
            let record = ReviewRecord::Findings {
                detail: "FINDINGS:\n1. [high] a.rs:1 wrong. Fix.".into(),
                review: Box::new(inner.clone()),
            };
            assert_eq!(record.reviewed(), inner.reviewed(), "{inner:?}");
            let json = serde_json::to_value(&record).expect("serializes");
            let back: ReviewRecord = serde_json::from_value(json.clone()).expect("parses");
            assert_eq!(back, record, "{json}");
        }
        // The shapes older receipts stored still parse as they were.
        for (stored, expected) in [
            (serde_json::json!("same_model"), ReviewRecord::SameModel),
            (serde_json::json!("not_recorded"), ReviewRecord::NotRecorded),
            (
                serde_json::json!({"unavailable": {"detail": "gone"}}),
                ReviewRecord::Unavailable {
                    detail: "gone".into(),
                },
            ),
            (
                serde_json::json!({"successor_only": {"same_model": false, "cleared_by": "d"}}),
                ReviewRecord::SuccessorOnly {
                    same_model: false,
                    cleared_by: "d".into(),
                },
            ),
        ] {
            let parsed: ReviewRecord = serde_json::from_value(stored).expect("an older record");
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn a_receipt_without_a_kind_is_a_change() {
        let json = r#"{
            "run_id": "run-1", "candidate_sha": "abc", "base_sha": "def",
            "contract_hash": "ch", "policy_hash": "ph", "outcome": "accepted",
            "verification": {
                "candidate_sha": "abc", "base_sha": "def", "contract_hash": "ch",
                "policy_hash": "ph", "checks": [], "gaps": [],
                "baseline_failures": [], "amont_bypasses": [], "amont_downgrades": []
            },
            "models_used": ["sonnet"], "attempts": 1,
            "cost_completeness": "actual", "cost": 12345
        }"#;
        let receipt: Receipt = serde_json::from_str(json).expect("parses");
        assert_eq!(receipt.kind, Kind::Change);
    }

    /// A receipt written before per-criterion settlement existed has
    /// neither field; both default, so it still parses (SPEC §12).
    #[test]
    fn a_pre_existing_receipt_without_criteria_still_parses() {
        let json = r#"{
            "run_id": "run-1",
            "candidate_sha": "abc",
            "base_sha": "def",
            "contract_hash": "ch",
            "policy_hash": "ph",
            "outcome": "accepted",
            "verification": {
                "candidate_sha": "abc",
                "base_sha": "def",
                "contract_hash": "ch",
                "policy_hash": "ph",
                "checks": [],
                "gaps": [],
                "baseline_failures": [],
                "amont_bypasses": [],
                "amont_downgrades": []
            },
            "models_used": ["sonnet"],
            "attempts": 1,
            "cost_completeness": "actual",
            "cost": 12345
        }"#;
        let receipt: Receipt = serde_json::from_str(json).expect("a pre-existing receipt parses");
        assert!(receipt.criteria.is_empty());
        assert_eq!(receipt.mandatory_evidence_independence, None);
        // A receipt parsed from JSON that never carried the field:
        // NotRecorded, which is what `serde(default)` must yield — never
        // `NoneCovered`, which would claim the run had no covering recipe
        // when nobody wrote that down.
        assert_eq!(
            receipt.recipe,
            greenlift_policy::policy::RecipeRecord::NotRecorded
        );
        assert_eq!(receipt.verification_profile_hash, "");
        assert!(receipt.efforts_used.is_empty());
        // Recorded efforts survive a round trip; `models_used` is untouched.
        let with_efforts = Receipt {
            efforts_used: vec!["a".into(), "b".into()],
            ..receipt
        };
        let again: Receipt = serde_json::from_str(&serde_json::to_string(&with_efforts).unwrap())
            .expect("the receipt round-trips");
        assert_eq!(again.efforts_used, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(again.models_used, vec!["sonnet".to_string()]);
    }

    #[test]
    fn receipt_hash_binds_the_candidate_and_policy() {
        let receipt = Receipt {
            run_id: "run-1".into(),
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            outcome: "accepted".into(),
            verification: VerificationReport {
                candidate_sha: "abc".into(),
                base_sha: "def".into(),
                contract_hash: "ch".into(),
                policy_hash: "ph".into(),
                checks: vec![],
                gaps: vec![],
                baseline_failures: vec![],
                gaps_not_judged: Vec::new(),
                notes: Vec::new(),
                amont_bypasses: vec![],
                amont_downgrades: vec![],
                verification_inputs_changed: Vec::new(),
                integration_gaps: Vec::new(),
                baseline_cached: false,
                baseline_cache_refused: None,
                baseline_proven: false,
                baseline_deferred: false,
            },
            kind: Kind::Change,
            candidate: None,
            predecessor: None,
            models_used: vec!["sonnet".into()],
            attempts: 1,
            cost_completeness: CostCompleteness::Actual,
            cost: MicroUsd::from_micros(12_345),
            criteria: Vec::new(),
            mandatory_evidence_independence: None,
            recipe: greenlift_policy::policy::RecipeRecord::NotRecorded,
            verification_profile_hash: "vph".into(),
            review_level: None,
            review: ReviewRecord::NotRecorded,
            ladder: LadderRecord::NotRecorded,
            efforts_used: Vec::new(),
            candidates: CandidatesRecord::NotRecorded,
            holdouts: Vec::new(),
        };
        // greenlift-ledger's `task_policy_hash` reads this top-level field by
        // name from the stored receipt; renaming or nesting it breaks `--by policy`.
        assert_eq!(
            serde_json::to_value(&receipt).expect("receipt serialises")["policy_hash"],
            "ph"
        );
        let hash = receipt.hash();
        let mut other = receipt.clone();
        other.candidate_sha = "different".into();
        assert_ne!(
            hash,
            other.hash(),
            "a changed candidate has a different identity"
        );
    }
}
