//! The model profiles a repository routes among: the routing [`Tier`],
//! the validated [`EffortId`] and the [`ModelProfile`] a `[models.*]`
//! table reads into.

use serde::{Deserialize, Serialize};

/// Routing tiers, ordered: research < implementation < escalation. Also
/// the `[models.*]` table keys, so a profile's tier is its identity in
/// policy and reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Research,
    Implementation,
    Escalation,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Research => "research",
            Tier::Implementation => "implementation",
            Tier::Escalation => "escalation",
        }
    }

    /// The inverse of [`Tier::as_str`], for a tier read back from the
    /// ledger or a dataset. `None` is a name this greenlift does not know.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "research" => Tier::Research,
            "implementation" => Tier::Implementation,
            "escalation" => Tier::Escalation,
            _ => return None,
        })
    }
}

/// An effort identifier: data, not a closed list. What levels exist is a
/// fact about a harness and a model (see [`crate::catalog`]), so this type
/// only guarantees the spelling, `^[a-z][a-z0-9_-]{0,31}$`, checked when
/// it is deserialized. It serializes as the plain string, so a policy
/// that already names `effort = "medium"` hashes exactly as before.
///
/// There is deliberately no ordering here: which level is above which is
/// the catalog's configured order, never a property of the name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct EffortId(String);

/// The text is not an effort identifier; names the value that was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortIdError {
    pub value: String,
}

impl std::fmt::Display for EffortIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "`{}` is not an effort identifier (lowercase letter, then up to 31 of a-z, 0-9, `_` or `-`)",
            self.value
        )
    }
}

impl std::error::Error for EffortIdError {}

impl EffortId {
    pub fn parse(text: &str) -> Result<Self, EffortIdError> {
        let mut chars = text.chars();
        let well_formed = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && text.len() <= 32
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if well_formed {
            Ok(Self(text.to_string()))
        } else {
            Err(EffortIdError {
                value: text.to_string(),
            })
        }
    }

    /// `high`, the default `[routing] max_effort` ceiling: well formed by
    /// construction, so it needs no parse.
    pub(super) fn high() -> Self {
        Self("high".into())
    }

    /// The stored spelling.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EffortId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for EffortId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelProfile {
    /// Explicit model ID. Recorded in the effective model fields of every
    /// dispatch and report.
    pub id: String,
    /// Omitted for models without effort control.
    #[serde(default)]
    pub effort: Option<EffortId>,
    /// The highest effort this tier may ever be dispatched at: the
    /// AUTHORITY policy's ceiling for the tier (SPEC §6). Read from the
    /// repository policy only — a recipe's own copy is never consulted, so
    /// a recipe lowering or raising its start effort cannot move it. Absent,
    /// the ceiling is the top of the model's admissible set. Omitted from
    /// the serialized form when absent, so no existing authority hash moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_effort: Option<EffortId>,
}
