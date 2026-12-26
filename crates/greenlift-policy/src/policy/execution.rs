//! How a run of the repository's tasks is executed: the `[execution]`
//! limits and loop guard, how a repair's effort follows its attempt, and
//! the `[context]` budget. Repository policy and recipes both carry these,
//! so they sit below both; the serde defaults that keep the authority hash
//! stable stay private here.

use serde::{Deserialize, Serialize};

use super::DEFAULT_CONTEXT_BUDGET_BYTES;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ExecutionPolicy {
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
    #[serde(default = "default_max_repairs")]
    pub max_repairs_before_escalation: u32,
    #[serde(default = "default_max_wall_seconds")]
    pub max_wall_seconds: u64,
    /// NOT a worker permission. It declares the agent-tree limits the
    /// coordinator enforces for hook-admitted sessions (SPEC §23), and
    /// nothing else: a print-mode worker never spawns a subagent whatever
    /// this says, because the deny floor refuses `Agent` and `Task`
    /// (`default_disallowed_tools`). Do not read `true` as "workers may
    /// nest".
    #[serde(default = "default_allow_nested_agents")]
    pub allow_nested_agents: bool,
    #[serde(default = "default_max_agent_depth")]
    pub max_agent_depth: u32,
    #[serde(default = "default_max_agents_total")]
    pub max_agents_total: u32,
    /// Whether a repair climbs effort within its tier (`raise`, the
    /// default) or keeps the previous attempt's (`same`). Left out of the
    /// serialized declaration while it is the default, so a policy that
    /// never names it keeps its authority hash.
    #[serde(default, skip_serializing_if = "RepairEffort::is_default")]
    pub repair_effort: RepairEffort,
    /// Whether a scope overflow made only of test-tree paths is answered
    /// by greenlift itself, as `revise` with the scope widened to those paths
    /// (SPEC §8). `false` keeps the stop for a person. Left out of the
    /// serialized declaration while it is the default, so a policy that
    /// never names it keeps its authority hash.
    #[serde(
        default = "default_widen_scope_for_tests",
        skip_serializing_if = "is_true"
    )]
    pub widen_scope_for_tests: bool,
    /// How many non-test files a scope overflow may add to its test paths
    /// and still be widened by greenlift itself; `0` turns the small rule
    /// off. Left out of the serialized declaration while it is the
    /// default, so a policy that never names it keeps its authority hash.
    #[serde(
        default = "default_widen_scope_small_max_files",
        skip_serializing_if = "is_default_widen_scope_small_max_files"
    )]
    pub widen_scope_small_max_files: u32,
    /// The most lines (added plus removed) those non-test files may change
    /// together. Left out of the serialized declaration while it is the
    /// default.
    #[serde(
        default = "default_widen_scope_small_max_lines",
        skip_serializing_if = "is_default_widen_scope_small_max_lines"
    )]
    pub widen_scope_small_max_lines: u32,
    /// Whether a change run whose worker hit its wall time, was confirmed
    /// stopped and left an edit is answered by greenlift itself with a
    /// `kind: verify` successor of that candidate. `false` keeps the
    /// interrupted stop for a person. Left out of the serialized
    /// declaration while it is the default.
    #[serde(default = "default_verify_timed_out", skip_serializing_if = "is_true")]
    pub verify_timed_out: bool,
    /// The wall time a repair attempt starts with at least, in seconds: a
    /// work budget with less left is extended by the shortfall when the
    /// run's total covers it, else the repair is not launched. Capped at
    /// the effective `max_wall_seconds`; `0` turns the floor off. Left out
    /// of the serialized declaration while it is the default.
    #[serde(
        default = "default_min_repair_seconds",
        skip_serializing_if = "is_default_min_repair_seconds"
    )]
    pub min_repair_seconds: u64,
    /// The same floor for an escalation attempt.
    #[serde(
        default = "default_min_escalation_seconds",
        skip_serializing_if = "is_default_min_escalation_seconds"
    )]
    pub min_escalation_seconds: u64,
    /// How many identical failing commands, with no edit between, stop a
    /// native worker (SPEC §5). Unset leaves the guard off; below
    /// [`MIN_LOOP_THRESHOLD`] is refused at parse time. Left out of the
    /// serialized declaration while unset, so a policy that never names
    /// it keeps its authority hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_threshold: Option<u32>,
}

/// What a policy with no `[execution]` table gets. Every field keeps the
/// value the derived `Default` gave it, because those values are part of
/// the authority hash of such a policy; only the two wall-time floors,
/// which are left out of the serialized declaration at their defaults,
/// take their documented defaults instead of 0 (which would turn them off).
impl Default for ExecutionPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 0,
            max_repairs_before_escalation: 0,
            max_wall_seconds: 0,
            allow_nested_agents: false,
            max_agent_depth: 0,
            max_agents_total: 0,
            repair_effort: RepairEffort::default(),
            widen_scope_for_tests: false,
            widen_scope_small_max_files: 0,
            widen_scope_small_max_lines: 0,
            verify_timed_out: false,
            min_repair_seconds: DEFAULT_MIN_REPAIR_SECONDS,
            min_escalation_seconds: DEFAULT_MIN_ESCALATION_SECONDS,
            loop_threshold: None,
        }
    }
}

/// What the loop guard does for one native worker: the three states that a
/// bare `Option<u32>` threshold would fold into two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopGuardMode {
    /// The repository never set the key: the guard only records what it
    /// would have stopped.
    Shadow,
    /// A contract turned the guard off with `limits.loop_threshold = 0`.
    Off,
    /// Stop a worker after this many identical failing results.
    Stop(u32),
}

/// The smallest `[execution] loop_threshold`: one failure is not a loop.
pub const MIN_LOOP_THRESHOLD: u32 = 2;

fn default_widen_scope_for_tests() -> bool {
    true
}

fn default_verify_timed_out() -> bool {
    true
}

const DEFAULT_WIDEN_SCOPE_SMALL_MAX_FILES: u32 = 2;
const DEFAULT_WIDEN_SCOPE_SMALL_MAX_LINES: u32 = 20;

fn default_widen_scope_small_max_files() -> u32 {
    DEFAULT_WIDEN_SCOPE_SMALL_MAX_FILES
}

fn default_widen_scope_small_max_lines() -> u32 {
    DEFAULT_WIDEN_SCOPE_SMALL_MAX_LINES
}

fn is_default_widen_scope_small_max_files(max_files: &u32) -> bool {
    *max_files == DEFAULT_WIDEN_SCOPE_SMALL_MAX_FILES
}

fn is_default_widen_scope_small_max_lines(max_lines: &u32) -> bool {
    *max_lines == DEFAULT_WIDEN_SCOPE_SMALL_MAX_LINES
}

const DEFAULT_MIN_REPAIR_SECONDS: u64 = 600;
const DEFAULT_MIN_ESCALATION_SECONDS: u64 = 900;

fn default_min_repair_seconds() -> u64 {
    DEFAULT_MIN_REPAIR_SECONDS
}

fn default_min_escalation_seconds() -> u64 {
    DEFAULT_MIN_ESCALATION_SECONDS
}

fn is_default_min_repair_seconds(seconds: &u64) -> bool {
    *seconds == DEFAULT_MIN_REPAIR_SECONDS
}

fn is_default_min_escalation_seconds(seconds: &u64) -> bool {
    *seconds == DEFAULT_MIN_ESCALATION_SECONDS
}

fn is_true(value: &bool) -> bool {
    *value
}

/// How a repair's effort follows the attempt it repairs (SPEC §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RepairEffort {
    /// The next admissible effort in the model's order, never above the
    /// tier's ceiling.
    #[default]
    Raise,
    /// The previous attempt's effort, unchanged.
    Same,
}

impl RepairEffort {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raise => "raise",
            Self::Same => "same",
        }
    }
}

fn default_max_attempts() -> u32 {
    3
}
fn default_max_repairs() -> u32 {
    1
}
fn default_max_wall_seconds() -> u64 {
    1200
}
fn default_allow_nested_agents() -> bool {
    true
}
fn default_max_agent_depth() -> u32 {
    3
}
fn default_max_agents_total() -> u32 {
    24
}

/// How much context a worker prompt may carry (SPEC §7). Repository
/// policy, not a machine setting: what a task needs to be told is a
/// property of the repository's decisions and entry points, and it is
/// hashed into the authority so raising the budget needs the same review
/// as changing a verification command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ContextPolicy {
    pub budget_bytes: usize,
}

impl Default for ContextPolicy {
    fn default() -> Self {
        Self {
            budget_bytes: DEFAULT_CONTEXT_BUDGET_BYTES,
        }
    }
}
