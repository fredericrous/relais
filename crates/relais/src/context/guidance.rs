//! Guidance: the advisory half of what greentopo tells a worker (SPEC §7).
//!
//! Binding decisions (contract keys and mappings) live in the manifest's
//! `constraints` and can block a run. Guidance never does: the constraint
//! index, the full constraint statements and greentopo's relevance ranking are
//! fetched through the `DecisionResolver` port, kept here as typed values,
//! and every failure is a `GuidanceGap` the run continues past. Guidance
//! has its own byte budget and never counts toward a sizing problem.
//!
//! Everything in this module is a pure function over values, except
//! `run_greentopo`, the one bounded spawn.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// How much guidance a worker or planner prompt may carry: the index and
/// the relevant block together. Over it, the relevant block is dropped
/// first, then the index.
pub const GUIDANCE_BUDGET_BYTES: usize = 16 * 1024;

/// How much of the objective goes into greentopo's argv.
pub const OBJECTIVE_ARGV_BYTES: usize = 2048;

/// How many ranked entries greentopo is asked for.
pub const RELEVANT_TOP: usize = 20;

/// Which part of the guidance a gap is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuidanceSource {
    /// `greentopo rules`: the constraint index.
    Index,
    /// The full text of the `governs: code` rules.
    CodeRules,
    /// `greentopo relevant`: the relevance ranking.
    Relevant,
    /// The relevance ranking, some entries dropped over the budget.
    RelevantPartial,
    /// The full statements the reviewer prompt carries.
    Reviewer,
    /// `greentopo relevant` for the paths the candidate patch changes: the
    /// decisions the reviewer is given.
    Decisions,
    /// `greenspotter candidates`: the lines the reviewer is asked to rule on.
    Candidates,
    /// Decision keys the task depends on that were not checked because
    /// greentopo is not installed.
    DecisionKeys,
}

/// Guidance that is missing, and why. Its own type: a guidance failure is
/// never a `ContextError`, which blocks a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuidanceGap {
    pub source: GuidanceSource,
    #[serde(default)]
    pub cause: GapCause,
    pub detail: String,
}

/// Why guidance is missing: one cause per gap, never a flag pair.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapCause {
    /// greentopo ran to this non-zero exit status.
    Exited(i32),
    /// greentopo timed out, was cancelled or died on a signal.
    #[default]
    NoAnswer,
    /// The `greentopo` binary could not be launched at all: asking it a second
    /// question would fail the same way.
    NotLaunched,
    /// The guidance was dropped to fit its byte budget.
    OverBudget { measured: usize, budget: usize },
    /// greentopo answered, and the answer was not the expected shape.
    Unparseable,
    /// greentopo answered, and the decisions pack it read predates `governs`.
    StalePack,
    /// greentopo answered, and it is too old for `--full`/`governs`.
    GreentopoTooOld,
    /// The full text of a code rule is not in memory, so it cannot be carried;
    /// this is missing text, never a timeout.
    TextUnavailable,
    /// A bare-string cause this relais does not know, read from a manifest
    /// written by another version, such as the old program's name for
    /// `GreentopoTooOld` before the rename (a cause that carries data still
    /// fails to parse). Nothing here builds it: it only keeps such a manifest
    /// readable.
    #[serde(other)]
    Unknown,
}

impl GuidanceGap {
    pub fn new(source: GuidanceSource, cause: GapCause, detail: impl Into<String>) -> Self {
        Self {
            source,
            cause,
            detail: detail.into(),
        }
    }

    /// Asking greentopo again would fail the same way.
    pub fn is_not_launched(&self) -> bool {
        self.cause == GapCause::NotLaunched
    }

    /// One phrase for the receipt: `relevant missing (greentopo exit 2)`.
    pub fn describe(&self) -> String {
        let what = match self.source {
            GuidanceSource::Index => "index missing",
            GuidanceSource::CodeRules => "code rules missing",
            GuidanceSource::Relevant => "relevant missing",
            GuidanceSource::RelevantPartial => "relevant partial",
            GuidanceSource::Reviewer => "reviewer constraints partial",
            GuidanceSource::Decisions => "reviewer decisions missing",
            GuidanceSource::Candidates => "candidates missing",
            GuidanceSource::DecisionKeys => {
                return format!(
                    "greentopo: not installed, decision keys {} not checked (reported, not passed)",
                    self.detail
                )
            }
        };
        format!("{what} ({})", self.detail)
    }
}

/// Up to five keys, then "and N more".
pub fn key_list(keys: &[String]) -> String {
    let shown = keys.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    match keys.len().saturating_sub(5) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// The receipt line for a set of gaps; nothing when there is none.
pub fn gap_line(gaps: &[GuidanceGap]) -> Option<String> {
    if gaps.is_empty() {
        return None;
    }
    let phrases: Vec<String> = gaps.iter().map(GuidanceGap::describe).collect();
    Some(format!("guidance: {}", phrases.join("; ")))
}

/// One rule as greentopo states it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRef {
    pub id: String,
    #[serde(default)]
    pub level: String,
    pub statement: String,
}

/// What `greentopo rules` left out of the list, as greentopo counts it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Omitted {
    #[serde(default)]
    pub constraints: u64,
    #[serde(default)]
    pub heuristics: u64,
    #[serde(default)]
    pub traits: Vec<String>,
}

/// A constraint rule that declares `governs: code`. The manifest records
/// its id and a hash of its body, never the text; the statement and the
/// body live in memory only, for the prompt builders, and read as empty
/// from a manifest read back from disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRule {
    pub id: String,
    #[serde(skip)]
    pub statement: String,
    #[serde(skip)]
    pub body: String,
    /// SHA-256, hex, of `body`.
    #[serde(default)]
    pub body_sha256: String,
}

impl CodeRule {
    pub fn new(id: String, statement: String, body: String) -> Self {
        let body_sha256 = greenlift_core::ids::sha256_hex(body.as_bytes());
        Self {
            id,
            statement,
            body,
            body_sha256,
        }
    }

    /// How this rule is checked, read from its body's `**Checked by:**`
    /// paragraph (ADR-0066). A body with no such paragraph — or none at all,
    /// as in a manifest read back from disk — is [`Checker::Judge`], so a
    /// rule nobody can classify stays in full.
    pub fn checker(&self) -> Checker {
        checker_of(&self.body)
    }
}

/// Who checks a code rule (ADR-0066): a reviewer's judgement, at least in
/// part, or only a tool — the greenspotter candidate pass or an exact check (a
/// compiler, a formatter, a lint). A tool-only rule can be an index line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checker {
    Judge,
    Tool,
}

/// The [`Checker`] a rule body states. The paragraph after `**Checked by:**`
/// (to a blank line or the next `**` field) lists the checkers separated by
/// commas, each perhaps followed by a parenthesised note that can itself hold
/// commas and wrap lines; notes are dropped before the list is split. Only a
/// list made wholly of `candidate` and `exact` is [`Checker::Tool`]; any
/// other word, or no list, is [`Checker::Judge`].
pub fn checker_of(body: &str) -> Checker {
    let mut lines = body.lines().map(str::trim);
    let Some(first) = lines.find_map(|line| line.strip_prefix("**Checked by:**")) else {
        return Checker::Judge;
    };
    let mut paragraph = first.to_string();
    for line in lines.take_while(|line| !line.is_empty() && !line.starts_with("**")) {
        paragraph.push(' ');
        paragraph.push_str(line);
    }
    let mut depth = 0usize;
    let mut flat = String::new();
    for c in paragraph.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => flat.push(c),
            _ => {}
        }
    }
    let kinds: Vec<&str> = flat
        .split(',')
        .map(|kind| kind.trim().trim_end_matches('.').trim())
        .filter(|kind| !kind.is_empty())
        .collect();
    let tool_only = !kinds.is_empty()
        && kinds
            .iter()
            .all(|kind| matches!(*kind, "candidate" | "exact"));
    if tool_only {
        Checker::Tool
    } else {
        Checker::Judge
    }
}

/// The active constraint rules of the repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    /// Every active constraint, code rules included.
    pub rules: Vec<RuleRef>,
    pub omitted: Omitted,
    /// The ones that declare `governs: code`, with their full text.
    pub code_rules: Vec<CodeRule>,
    /// Gaps of a fetch that still produced rules (an old greentopo, a stale
    /// pack), each naming its fix.
    pub notes: Vec<GuidanceGap>,
}

/// A ranked key's state as greentopo reports it; anything but the two known
/// states is kept as greentopo wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum RankState {
    Active,
    Undecided,
    Other(String),
}

impl From<String> for RankState {
    fn from(state: String) -> Self {
        match state.as_str() {
            "active" => Self::Active,
            "undecided" => Self::Undecided,
            _ => Self::Other(state),
        }
    }
}

impl From<RankState> for String {
    fn from(state: RankState) -> Self {
        match state {
            RankState::Active => "active".to_string(),
            RankState::Undecided => "undecided".to_string(),
            RankState::Other(other) => other,
        }
    }
}

/// One decision key greentopo ranked, with its state as greentopo reported it. A
/// ranking is a suggestion: a key that is not active is recorded and
/// never blocks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedKey {
    pub key: String,
    pub state: RankState,
    #[serde(default)]
    pub adr: Option<String>,
    #[serde(default)]
    pub choice: Option<String>,
    /// The scope that answered (aval 1.11.0); absent from an older aval.
    #[serde(default)]
    pub scope: Option<String>,
}

/// What `greentopo relevant` ranked for a query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relevant {
    pub keys: Vec<RankedKey>,
    pub rules: Vec<RuleRef>,
}

/// What a run asks greentopo to rank against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelevantQuery {
    pub paths: Vec<String>,
    pub text: String,
}

/// The guidance recorded in the manifest: evidence of what the prompts
/// were built from. Old manifests lack it and read as empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guidance {
    #[serde(default)]
    pub greentopo_version: Option<String>,
    /// The ids the worker's constraint index carries; empty when greentopo
    /// gave none or the budget dropped it.
    #[serde(default)]
    pub index: Vec<String>,
    /// The constraints that govern code: id and body hash in the manifest,
    /// full text in memory only (see `CodeRule`).
    #[serde(default)]
    pub code_rules: Vec<CodeRule>,
    /// Every active constraint rule with its statement: what the reviewer
    /// is shown in place of the index, since it cannot run greentopo.
    #[serde(default)]
    pub rules: Vec<RuleRef>,
    #[serde(default)]
    pub omitted: Omitted,
    /// The ranked keys, with their state, that are not already binding.
    #[serde(default)]
    pub relevant_keys: Vec<RankedKey>,
    #[serde(default)]
    pub relevant_rules: Vec<RuleRef>,
    #[serde(default)]
    pub gaps: Vec<GuidanceGap>,
    /// The directory name of the repository root this run is for, which is
    /// the name greentopo's corpus knows the repository by; the worker passes it
    /// as `repo` to the `greentopo_rule` tool. `None` when unknown.
    #[serde(default)]
    pub repo_name: Option<String>,
}

impl Guidance {
    /// The index as the prompt prints it: full ids, grouped by prefix.
    pub fn index_lines(&self) -> Vec<String> {
        group_ids(self.index.iter().map(String::as_str))
    }

    /// The relevant block's entries, one per active decision and rule.
    /// `skip_rules` names rule ids already shown in full elsewhere.
    pub fn relevant_entries(&self, skip_rules: &[&str]) -> Vec<String> {
        let keys = self.relevant_keys.iter().filter_map(key_entry);
        let rules = self
            .relevant_rules
            .iter()
            .filter(|rule| !skip_rules.contains(&rule.id.as_str()))
            .map(rule_entry);
        keys.chain(rules).collect()
    }

    /// Record the gaps of a fetch.
    pub fn record(&mut self, gap: GuidanceGap) {
        self.gaps.push(gap);
    }
}

/// A ranked key as the relevant block prints it; none for a key that is
/// not active or has no choice.
fn key_entry(ranked: &RankedKey) -> Option<String> {
    if ranked.state != RankState::Active {
        return None;
    }
    let choice = ranked.choice.as_deref()?;
    Some(match (&ranked.adr, &ranked.scope) {
        (Some(adr), Some(scope)) => format!("`{}` ({adr}, {scope}): {choice}", ranked.key),
        (Some(adr), None) => format!("`{}` ({adr}): {choice}", ranked.key),
        (None, _) => format!("`{}`: {choice}", ranked.key),
    })
}

fn rule_entry(rule: &RuleRef) -> String {
    format!("rule `{}` ({}): {}", rule.id, rule.level, rule.statement)
}

/// Bytes a list of lines takes in a prompt.
pub fn rendered_bytes(lines: &[String]) -> usize {
    lines.iter().map(|line| line.len() + 1).sum()
}

/// Keep the guidance inside `budget`. The ranking is cut proportionally
/// from the tail of each list (keys and rules each in greentopo's order): while
/// over budget, the tail entry of the list whose kept rendered bytes are the
/// larger fraction of that list's original rendered bytes is dropped, rules
/// first on a tie. Rules that are code rules (`guidance.code_rules`) are
/// measured as skipped, and a ranked key that renders no entry (not active,
/// no choice) is kept. The gap says `kept K of N by rank` and names what
/// went (`relevant partial`, or `relevant missing` when K is 0); the index is
/// dropped only when it alone is over. The reviewer's statements are not
/// counted here.
pub fn fit_budget(guidance: &mut Guidance, budget: usize) {
    let index = rendered_bytes(&guidance.index_lines());
    let skipped: Vec<String> = guidance
        .code_rules
        .iter()
        .map(|rule| rule.id.clone())
        .collect();
    let skipped: Vec<&str> = skipped.iter().map(String::as_str).collect();
    let key_entries: Vec<(usize, String)> = guidance
        .relevant_keys
        .iter()
        .enumerate()
        .filter_map(|(at, ranked)| key_entry(ranked).map(|entry| (at, entry)))
        .collect();
    let rule_entries: Vec<(usize, String)> = guidance
        .relevant_rules
        .iter()
        .enumerate()
        .filter(|(_, rule)| !skipped.contains(&rule.id.as_str()))
        .map(|(at, rule)| (at, rule_entry(rule)))
        .collect();
    let size = |entries: &[(usize, String)]| -> usize {
        entries.iter().map(|(_, line)| line.len() + 1).sum()
    };
    let (keys_original, rules_original) = (size(&key_entries), size(&rule_entries));
    let measured = index + keys_original + rules_original;
    // An index over the budget on its own is dropped below, so the ranking
    // is measured without it rather than cut to nothing for its sake.
    let index_kept = if index > budget { 0 } else { index };
    let over = (index_kept + keys_original + rules_original).saturating_sub(budget);
    if over > 0 {
        let (mut keys_kept, mut rules_kept) = (key_entries.len(), rule_entries.len());
        let (mut keys_bytes, mut rules_bytes) = (keys_original, rules_original);
        while index_kept + keys_bytes + rules_bytes > budget && (keys_kept > 0 || rules_kept > 0) {
            // kept/original as a cross-multiplied comparison, no division.
            let keys_share = keys_bytes as u128 * rules_original.max(1) as u128;
            let rules_share = rules_bytes as u128 * keys_original.max(1) as u128;
            let cut_rule = rules_kept > 0 && (keys_kept == 0 || rules_share >= keys_share);
            if cut_rule {
                rules_kept -= 1;
                rules_bytes -= rule_entries[rules_kept].1.len() + 1;
            } else {
                keys_kept -= 1;
                keys_bytes -= key_entries[keys_kept].1.len() + 1;
            }
        }
        let dropped_keys: Vec<usize> = key_entries[keys_kept..].iter().map(|(at, _)| *at).collect();
        let dropped_rules: Vec<usize> = rule_entries[rules_kept..]
            .iter()
            .map(|(at, _)| *at)
            .collect();
        let mut names: Vec<String> = dropped_keys
            .iter()
            .map(|at| guidance.relevant_keys[*at].key.clone())
            .collect();
        names.extend(
            dropped_rules
                .iter()
                .map(|at| format!("rule {}", guidance.relevant_rules[*at].id)),
        );
        if !names.is_empty() {
            let kept = keys_kept + rules_kept;
            let total = key_entries.len() + rule_entries.len();
            let mut at = 0;
            guidance.relevant_keys.retain(|_| {
                at += 1;
                !dropped_keys.contains(&(at - 1))
            });
            at = 0;
            guidance.relevant_rules.retain(|_| {
                at += 1;
                !dropped_rules.contains(&(at - 1))
            });
            let source = if kept == 0 {
                GuidanceSource::Relevant
            } else {
                GuidanceSource::RelevantPartial
            };
            guidance.record(GuidanceGap::new(
                source,
                GapCause::OverBudget { measured, budget },
                format!(
                    "kept {kept} of {total} by rank, {over} bytes over: {}",
                    names.join(", ")
                ),
            ));
        }
    }
    if index > budget {
        guidance.index.clear();
        guidance.record(GuidanceGap::new(
            GuidanceSource::Index,
            GapCause::OverBudget {
                measured: index,
                budget,
            },
            format!(
                "dropped over budget: index measured {index} bytes against a {budget}-byte budget"
            ),
        ));
    }
}

/// `prefix: id, id` lines, ids in full, prefixes and ids sorted. The
/// prefix is the id up to its first dot.
pub fn group_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut groups: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for id in ids {
        let prefix = id.split('.').next().unwrap_or(id);
        groups.entry(prefix).or_default().insert(id);
    }
    groups
        .into_iter()
        .map(|(prefix, ids)| {
            format!(
                "{prefix}: {}",
                ids.into_iter().collect::<Vec<_>>().join(", ")
            )
        })
        .collect()
}

/// The index lines of a rule list.
pub fn index_lines(rules: &[RuleRef]) -> Vec<String> {
    group_ids(rules.iter().map(|rule| rule.id.as_str()))
}

#[derive(Deserialize)]
struct RawRule {
    id: String,
    #[serde(default)]
    level: Option<String>,
    statement: String,
    #[serde(default = "active_by_default")]
    active: bool,
    #[serde(default)]
    governs: Option<String>,
    #[serde(default)]
    body: Option<String>,
}

fn active_by_default() -> bool {
    true
}

impl RawRule {
    fn into_rule(self) -> RuleRef {
        RuleRef {
            id: self.id,
            level: self.level.unwrap_or_else(|| "constraint".to_string()),
            statement: self.statement,
        }
    }
}

#[derive(Deserialize)]
struct RawRules {
    rules: Vec<RawRule>,
    #[serde(default)]
    omitted: Omitted,
}

/// Parse `greentopo rules --level constraint --full --json` (aval 1.10.0), or
/// the same without `--full` (1.9.0, no `governs`, no `body`): the active
/// rules, the ones that govern code, and what greentopo omitted. Any other
/// shape is a gap.
pub fn parse_rules_output(stdout: &str) -> Result<Rules, GuidanceGap> {
    let raw: RawRules = serde_json::from_str(stdout.trim()).map_err(|e| {
        GuidanceGap::new(
            GuidanceSource::Index,
            GapCause::Unparseable,
            format!("unparseable greentopo rules output: {e}"),
        )
    })?;
    let active: Vec<RawRule> = raw.rules.into_iter().filter(|rule| rule.active).collect();
    let code_rules = active
        .iter()
        .filter(|rule| rule.governs.as_deref() == Some("code"))
        .map(|rule| {
            CodeRule::new(
                rule.id.clone(),
                rule.statement.clone(),
                rule.body.clone().unwrap_or_default(),
            )
        })
        .collect();
    Ok(Rules {
        rules: active.into_iter().map(RawRule::into_rule).collect(),
        omitted: raw.omitted,
        code_rules,
        notes: Vec::new(),
    })
}

/// One spawn of `greentopo` with the given argv.
pub(super) type GreentopoRun<'a> = &'a dyn Fn(&[String]) -> Result<String, GuidanceGap>;

/// [`fetch_rules`] in the repository, and when the repository has no
/// decisions corpus of its own (greentopo exit 3) the same fetch in the fleet
/// decisions directory, when one is known. The fleet's answer replaces the
/// gap only when it carries rules; otherwise the repository's own gap stays.
pub fn fetch_rules_or_fleet(
    repository: GreentopoRun<'_>,
    fleet: Option<GreentopoRun<'_>>,
) -> Result<Rules, GuidanceGap> {
    match fetch_rules(repository) {
        Err(gap) if gap.cause == GapCause::Exited(3) => match fleet.map(fetch_rules) {
            Some(Ok(rules)) if !rules.code_rules.is_empty() => Ok(rules),
            _ => Err(gap),
        },
        answer => answer,
    }
}

/// Fetch the constraints with `run` (one spawn of the given argv). A greentopo
/// that exits 2 on the new argv is too old for it: the previous argv is
/// tried, and the gap naming the fix is kept only when that succeeds. Rules
/// without any `governs: code` mean a stale decisions pack. Other failures
/// are returned as they are.
pub fn fetch_rules(
    run: &dyn Fn(&[String]) -> Result<String, GuidanceGap>,
) -> Result<Rules, GuidanceGap> {
    let (stdout, old_greentopo) = match run(&rules_args()) {
        Ok(stdout) => (stdout, false),
        Err(gap) if gap.cause == GapCause::Exited(2) => (run(&legacy_rules_args())?, true),
        Err(gap) => return Err(gap),
    };
    let mut rules = parse_rules_output(&stdout)?;
    if old_greentopo {
        rules.notes.push(GuidanceGap::new(
            GuidanceSource::CodeRules,
            GapCause::GreentopoTooOld,
            "greentopo is older than 1.10.0 (no --full/governs; exit 2): code rules are not carried; upgrade it, e.g. `brew upgrade greentopo` or greentopo's install/install.sh",
        ));
    } else if !rules.rules.is_empty() && rules.code_rules.is_empty() {
        rules.notes.push(GuidanceGap::new(
            GuidanceSource::CodeRules,
            GapCause::StalePack,
            "no constraint declares `governs: code`; the decisions pack is stale, so code rules are not carried; run `greentopo add` for the decisions pack",
        ));
    }
    Ok(rules)
}

#[derive(Deserialize)]
struct RawKey {
    key: String,
    state: String,
    #[serde(default)]
    adr: Option<String>,
    #[serde(default)]
    choice: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Deserialize)]
struct RawRelevant {
    #[serde(default)]
    keys: Option<Vec<RawKey>>,
    #[serde(default)]
    rules: Option<Vec<RawRule>>,
}

/// Parse `greentopo relevant … --json` (aval 1.9.0): the ranked keys with their
/// state and the ranked rules. An output with neither list is a gap.
pub fn parse_relevant_output(stdout: &str) -> Result<Relevant, GuidanceGap> {
    let gap =
        |detail: String| GuidanceGap::new(GuidanceSource::Relevant, GapCause::Unparseable, detail);
    let raw: RawRelevant = serde_json::from_str(stdout.trim())
        .map_err(|e| gap(format!("unparseable greentopo relevant output: {e}")))?;
    if raw.keys.is_none() && raw.rules.is_none() {
        return Err(gap(
            "greentopo relevant output carries neither keys nor rules".to_string(),
        ));
    }
    Ok(Relevant {
        keys: raw
            .keys
            .unwrap_or_default()
            .into_iter()
            .map(|key| RankedKey {
                key: key.key,
                state: RankState::from(key.state),
                adr: key.adr,
                choice: key.choice,
                scope: key.scope,
            })
            .collect(),
        rules: raw
            .rules
            .unwrap_or_default()
            .into_iter()
            .map(RawRule::into_rule)
            .collect(),
    })
}

/// The longest prefix of `text` within `max` bytes that ends on a char
/// boundary.
pub fn truncate_on_char_boundary(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

/// A write-scope glob or read hint reduced to the literal directory
/// prefix greentopo can match: `a/b/**/*.rs` is `a/b`. A glob character in the
/// first segment leaves nothing to match (`**`, `{a,b}/**`, `*/x`); a path
/// without one is kept as it is.
pub fn glob_to_path(glob: &str) -> Option<String> {
    let literal: Vec<&str> = glob
        .trim()
        .split('/')
        .filter(|segment| !segment.is_empty())
        .take_while(|segment| !segment.contains(['*', '?', '[', ']', '{', '}']))
        .collect();
    if literal.is_empty() {
        None
    } else {
        Some(literal.join("/"))
    }
}

/// The paths a query carries: each scope glob reduced, plus the read
/// hints, in order and without repeats.
pub fn query_paths(scope: &[String], read_hints: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for path in scope
        .iter()
        .chain(read_hints.iter())
        .filter_map(|glob| glob_to_path(glob))
    {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// The argv of `greentopo relevant`: joined `--path=`/`--text=` forms, so a
/// value that starts with `-` is a value and never a flag; the objective
/// is cut to `OBJECTIVE_ARGV_BYTES` on a char boundary.
pub fn relevant_args(query: &RelevantQuery) -> Vec<String> {
    let mut args = vec!["relevant".to_string()];
    args.extend(query.paths.iter().map(|path| format!("--path={path}")));
    args.push(format!(
        "--text={}",
        truncate_on_char_boundary(&query.text, OBJECTIVE_ARGV_BYTES)
    ));
    args.push("--top".to_string());
    args.push(RELEVANT_TOP.to_string());
    args.push("--json".to_string());
    args
}

/// The argv of `greentopo relevant` for the paths a candidate patch changes: the
/// joined `--path=` form, one per file, and no objective text.
pub fn decisions_args(paths: &[String]) -> Vec<String> {
    let mut args = vec![
        "relevant".to_string(),
        "--json".to_string(),
        "--top".to_string(),
        RELEVANT_TOP.to_string(),
    ];
    args.extend(paths.iter().map(|path| format!("--path={path}")));
    args
}

/// The ranked keys greentopo returns for `paths`, through `run` (one bounded
/// spawn of the given argv). A failure is a gap of `Decisions`.
pub fn fetch_decisions(
    run: &dyn Fn(&[String]) -> Result<String, GuidanceGap>,
    paths: &[String],
) -> Result<Vec<RankedKey>, GuidanceGap> {
    let stdout = run(&decisions_args(paths))?;
    parse_relevant_output(&stdout)
        .map(|relevant| relevant.keys)
        .map_err(|gap| GuidanceGap {
            source: GuidanceSource::Decisions,
            ..gap
        })
}

/// The argv of `greentopo rules` for the constraints, full text included.
pub fn rules_args() -> Vec<String> {
    ["rules", "--level", "constraint", "--full", "--json"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The previous argv, for a greentopo that does not know `--full`.
pub fn legacy_rules_args() -> Vec<String> {
    ["rules", "--level", "constraint", "--json"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Spawn `program args…` in `dir`, bounded and cancellable. Success is
/// stdout; every other end is a gap of `source`.
pub fn run_greentopo(
    program: &str,
    args: &[String],
    dir: &Path,
    source: GuidanceSource,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<String, GuidanceGap> {
    run_tool("greentopo", program, args, dir, source, timeout, cancel)
}

/// [`run_greentopo`] for any guidance tool: `tool` is the name its gaps carry.
pub fn run_tool(
    tool: &str,
    program: &str,
    args: &[String],
    dir: &Path,
    source: GuidanceSource,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<String, GuidanceGap> {
    let mut command = std::process::Command::new(program);
    command.args(args).current_dir(dir);
    match greenlift_core::procs::run_with_timeout(command, timeout, None, cancel) {
        Ok(end) => match end.ended {
            greenlift_core::procs::Ended::Exited(0) => Ok(end.stdout),
            greenlift_core::procs::Ended::Exited(code) => Err(GuidanceGap::new(
                source,
                GapCause::Exited(code),
                format!("{tool} exit {code}"),
            )),
            ended @ (greenlift_core::procs::Ended::TimedOut
            | greenlift_core::procs::Ended::Cancelled
            | greenlift_core::procs::Ended::Signalled) => Err(GuidanceGap::new(
                source,
                GapCause::NoAnswer,
                format!("{tool} did not answer: {}", ended.describe()),
            )),
        },
        Err(e) => Err(GuidanceGap::new(
            source,
            GapCause::NotLaunched,
            format!("{tool} could not be launched: {e}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every real `Checked by` paragraph is read as its fixture says: the
    /// tool-only rules, and every rule with a judge part (ADR-0066).
    #[test]
    fn every_real_checked_by_paragraph_is_classified() {
        let fixture = include_str!("../../tests/fixtures/guidance/checked-by.txt");
        let mut seen = 0;
        for line in fixture
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let (want, paragraph) = line.split_once('\t').expect("label, tab, paragraph");
            let body = format!(
                "Some rule text.\n\n**Checked by:** {paragraph}\n\n**Reviewed by:** backend."
            );
            let got = match checker_of(&body) {
                Checker::Judge => "judge",
                Checker::Tool => "tool",
            };
            assert_eq!(got, want, "{paragraph}");
            seen += 1;
        }
        assert_eq!(seen, 55, "every paragraph of the fixture");
    }

    #[test]
    fn a_rule_nobody_can_classify_stays_judged() {
        assert_eq!(checker_of(""), Checker::Judge, "no body");
        assert_eq!(
            checker_of("text\n**Reviewed by:** backend."),
            Checker::Judge
        );
        assert_eq!(
            checker_of("**Checked by:** a person, someday."),
            Checker::Judge
        );
        assert_eq!(
            checker_of("**Checked by:**\n\nlater"),
            Checker::Judge,
            "empty list"
        );
        assert_eq!(
            checker_of("**Checked by:** candidate (one,\ntwo), exact (a (nested) note)."),
            Checker::Tool,
            "notes with commas, wrapped and nested"
        );
        assert_eq!(
            checker_of("**Checked by:** exact (fmt),\njudge (the rest)."),
            Checker::Judge,
            "a wrapped judge part"
        );
        let rule = CodeRule::new(
            "a.b".into(),
            "s".into(),
            "**Checked by:** candidate (x).".into(),
        );
        assert_eq!(rule.checker(), Checker::Tool);
    }

    /// Captured from aval 1.9.0 (`greentopo rules --level constraint --json`),
    /// shortened to three rules; one is inactive.
    const RULES_JSON: &str = r#"{"omitted":{"constraints":11,"heuristics":0,"traits":["cli"]},
      "rules":[
      {"active":true,"adopts":"decisions:ADR-0015","file":".adr/packs/decisions.pack","id":"errors.never-swallowed","level":"constraint","pack":"decisions","source":"x","statement":"An error is handled or passed on, never swallowed."},
      {"active":true,"adopts":"decisions:ADR-0015","id":"errors.typed-values","level":"constraint","statement":"Failures are typed values."},
      {"active":false,"id":"functions.retired","level":"constraint","statement":"Not in force."},
      {"active":true,"id":"functions.no-flag-arguments","level":"constraint","statement":"No flag arguments."}]}"#;

    /// Captured from aval 1.9.0 (`greentopo relevant --path=… --json`).
    const RELEVANT_JSON: &str = r#"{"advisory":true,"kind":"suggestion","ranked":3,
      "keys":[
        {"adr":"ADR-0001","choice":"relais routes the model of the person's own session","key":"routing.session-model","state":"active","score":3.1},
        {"adr":"ADR-0009","key":"storage.engine","state":"undecided","score":2.0}],
      "rules":[
        {"adopts":"decisions:ADR-0015","id":"effects.at-the-boundary","level":"constraint","score":6.4,"statement":"Effects are pushed to the boundary."}]}"#;

    /// Trimmed from the real output of aval 1.10.0 in this repository
    /// (`aval --json rules --level constraint --full`): three rules, two
    /// declaring `governs: code`, one with `governs: null`; the first body
    /// is cut to its first line.
    const FULL_RULES_JSON: &str = r#"{"omitted":{"constraints":11,"heuristics":0,"traits":["cli"]},"rules":[{"active":true,"adopts":"decisions:ADR-0011","body":"**⇢** The use-case crate owns the `Repository` trait; the persistence crate","file":".adr/packs/decisions.pack","governs":"code","id":"architecture.boundary-data-is-owned","level":"constraint","pack":"decisions","source":"Clean Architecture (Robert C. Martin, 2017)","statement":"Data crossing a boundary is a simple structure the inner side defines, and control crossing outward goes through an interface declared in the inner circle and implemented in the outer one."},{"active":true,"adopts":"decisions:ADR-0017","body":"","file":".adr/packs/decisions.pack","governs":null,"id":"ci.from-first-commit","level":"constraint","pack":"decisions","source":"The relais repository's first two merges, gated by one workstation and nothing else (2026-09)","statement":"A repository has a continuous-integration workflow in its first commit."},{"active":true,"adopts":"decisions:ADR-0011","body":"**⇢** No `_ = err`, no `let _ = fallible()`, no empty `catch`, no\n`.catchAll(() => Effect.void)` without a comment on the same line saying why\nthe failure is genuinely irrelevant.","file":".adr/packs/decisions.pack","governs":"code","id":"errors.never-swallowed","level":"constraint","pack":"decisions","source":"Clean Code (Robert C. Martin, 2008)","statement":"An error is never silently suppressed."}]}"#;

    #[test]
    fn full_rules_json_splits_the_code_rules_with_a_body_hash() {
        let rules = parse_rules_output(FULL_RULES_JSON).expect("parses");
        assert_eq!(rules.rules.len(), 3);
        let ids: Vec<&str> = rules.code_rules.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "architecture.boundary-data-is-owned",
                "errors.never-swallowed"
            ]
        );
        let second = &rules.code_rules[1];
        assert!(second.body.contains("No `_ = err`"));
        assert!(second.statement.starts_with("An error is never"));
        assert_eq!(
            second.body_sha256,
            greenlift_core::ids::sha256_hex(second.body.as_bytes())
        );
    }

    #[test]
    fn the_manifest_form_of_a_code_rule_holds_no_text() {
        let rules = parse_rules_output(FULL_RULES_JSON).expect("parses");
        let guidance = Guidance {
            code_rules: rules.code_rules,
            ..Guidance::default()
        };
        let json = serde_json::to_string(&guidance).expect("serializes");
        assert!(!json.contains("No `_ = err`"), "{json}");
        assert!(!json.contains("never silently suppressed"), "{json}");
        assert!(json.contains("body_sha256"), "{json}");
        let back: Guidance = serde_json::from_str(&json).expect("reads back");
        assert_eq!(back.code_rules.len(), 2);
        assert_eq!(
            back.code_rules[0].body_sha256,
            guidance.code_rules[0].body_sha256
        );
        assert!(back.code_rules[0].body.is_empty());
    }

    #[test]
    fn a_manifest_without_code_rules_still_deserializes() {
        let parsed: Guidance =
            serde_json::from_str(r#"{"index":["a.b"],"gaps":[]}"#).expect("parses");
        assert_eq!(parsed.index, ["a.b"]);
        assert!(parsed.code_rules.is_empty());
    }

    /// A fake greentopo: `script` is run by `sh` with the argv after `greentopo`.
    fn fake_greentopo(script: &'static str) -> impl Fn(&[String]) -> Result<String, GuidanceGap> {
        move |args: &[String]| {
            let mut argv = vec![
                "-c".to_string(),
                script.to_string(),
                "greentopo".to_string(),
            ];
            argv.extend(args.iter().cloned());
            run_greentopo(
                "sh",
                &argv,
                Path::new("."),
                GuidanceSource::Index,
                Duration::from_secs(5),
                None,
            )
        }
    }

    #[test]
    fn the_new_argv_is_one_spawn_and_the_old_one_drops_full() {
        assert_eq!(
            rules_args(),
            ["rules", "--level", "constraint", "--full", "--json"]
        );
        assert_eq!(
            legacy_rules_args(),
            ["rules", "--level", "constraint", "--json"]
        );
    }

    #[test]
    fn an_old_greentopo_is_retried_with_the_previous_argv_and_names_the_fix() {
        let script = r#"for a in "$@"; do [ "$a" = --full ] && exit 2; done
printf '%s' '{"rules":[{"id":"errors.typed-values","level":"constraint","statement":"s"}]}'"#;
        let rules = fetch_rules(&fake_greentopo(script)).expect("retry succeeds");
        assert_eq!(rules.rules.len(), 1);
        assert!(rules.code_rules.is_empty());
        assert_eq!(rules.notes.len(), 1);
        let detail = &rules.notes[0].detail;
        assert!(
            detail.contains("1.10.0") && detail.contains("--full") && detail.contains("upgrade it"),
            "{detail}"
        );
    }

    #[test]
    fn a_failed_retry_is_the_retrys_gap_and_no_note() {
        let gap = fetch_rules(&fake_greentopo("exit 2")).expect_err("both fail");
        assert_eq!(gap.cause, GapCause::Exited(2));
        let gap = fetch_rules(&fake_greentopo(
            r#"for a in "$@"; do [ "$a" = --full ] && exit 2; done; exit 3"#,
        ))
        .expect_err("retry fails");
        assert_eq!(gap.cause, GapCause::Exited(3));
    }

    #[test]
    fn rules_without_a_code_rule_name_the_stale_pack_and_stay_in_the_index() {
        let script = r#"printf '%s' '{"rules":[{"id":"errors.typed-values","level":"constraint","statement":"s","governs":null,"body":""}]}'"#;
        let rules = fetch_rules(&fake_greentopo(script)).expect("parses");
        assert_eq!(rules.rules.len(), 1);
        assert_eq!(rules.notes.len(), 1);
        assert_eq!(rules.notes[0].cause, GapCause::StalePack);
        assert!(
            rules.notes[0].detail.contains("greentopo add"),
            "{:?}",
            rules.notes
        );
    }

    #[test]
    fn exit_1_exit_3_and_a_timeout_are_a_gap_without_retry() {
        for (script, cause) in [
            ("exit 1", GapCause::Exited(1)),
            ("exit 3", GapCause::Exited(3)),
        ] {
            let gap = fetch_rules(&fake_greentopo(script)).expect_err(script);
            assert_eq!(gap.cause, cause);
        }
        let slow = |_: &[String]| sh("sleep 5", GuidanceSource::Index, Duration::from_millis(100));
        assert_eq!(
            fetch_rules(&slow).expect_err("timeout").cause,
            GapCause::NoAnswer
        );
    }

    #[test]
    fn a_repository_without_a_corpus_takes_the_fleet_code_rules() {
        let none = fake_greentopo("exit 3");
        let fleet = |_: &[String]| Ok(FULL_RULES_JSON.to_string());
        let rules = fetch_rules_or_fleet(&none, Some(&fleet)).expect("the fleet's rules");
        assert_eq!(rules.code_rules.len(), 2);
        let gap = fetch_rules_or_fleet(&none, None).expect_err("no fleet directory");
        assert_eq!(gap.cause, GapCause::Exited(3));
        let empty = |_: &[String]| Ok(r#"{"rules":[]}"#.to_string());
        let gap = fetch_rules_or_fleet(&none, Some(&empty)).expect_err("the fleet has none");
        assert_eq!(gap.cause, GapCause::Exited(3));
        let other = fake_greentopo("exit 1");
        let gap = fetch_rules_or_fleet(&other, Some(&fleet)).expect_err("only exit 3 falls back");
        assert_eq!(gap.cause, GapCause::Exited(1));
    }

    #[test]
    fn a_full_answer_with_code_rules_has_no_note() {
        let script = r#"cat <<'EOF'
{"rules":[{"id":"a.b","level":"constraint","statement":"s","governs":"code","body":"b"}]}
EOF"#;
        let rules = fetch_rules(&fake_greentopo(script)).expect("parses");
        assert!(rules.notes.is_empty());
        assert_eq!(rules.code_rules.len(), 1);
    }

    #[test]
    fn rules_json_parses_to_the_active_rules_and_the_omitted_counts() {
        let rules = parse_rules_output(RULES_JSON).expect("parses");
        let ids: Vec<&str> = rules.rules.iter().map(|rule| rule.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "errors.never-swallowed",
                "errors.typed-values",
                "functions.no-flag-arguments"
            ]
        );
        assert_eq!(rules.rules[0].level, "constraint");
        assert_eq!(rules.omitted.constraints, 11);
        assert_eq!(rules.omitted.traits, ["cli"]);
    }

    #[test]
    fn relevant_json_keeps_the_active_key_the_undecided_key_and_the_rules() {
        let relevant = parse_relevant_output(RELEVANT_JSON).expect("parses");
        assert_eq!(relevant.keys.len(), 2);
        assert_eq!(relevant.keys[0].state, RankState::Active);
        assert_eq!(relevant.keys[0].adr.as_deref(), Some("ADR-0001"));
        assert_eq!(relevant.keys[1].state, RankState::Undecided);
        assert_eq!(relevant.keys[1].choice, None);
        assert_eq!(relevant.rules[0].id, "effects.at-the-boundary");
        assert_eq!(relevant.rules[0].level, "constraint");
    }

    #[test]
    fn malformed_output_is_a_gap_naming_its_source() {
        for bad in ["", "not json", "[]", r#"{"rules":"nope"}"#] {
            let gap = parse_rules_output(bad).expect_err(bad);
            assert_eq!(gap.source, GuidanceSource::Index, "{bad}");
        }
        for bad in ["", "not json", "[]", "{}", r#"{"keys":[{"key":1}]}"#] {
            let gap = parse_relevant_output(bad).expect_err(bad);
            assert_eq!(gap.source, GuidanceSource::Relevant, "{bad}");
        }
    }

    #[test]
    fn index_lines_carry_full_ids_grouped_by_prefix() {
        let rules = parse_rules_output(RULES_JSON).expect("parses").rules;
        let lines = index_lines(&rules);
        assert_eq!(
            lines,
            [
                "errors: errors.never-swallowed, errors.typed-values",
                "functions: functions.no-flag-arguments"
            ]
        );
        // Every id token is exactly an id greentopo returned.
        let known: Vec<&str> = rules.iter().map(|rule| rule.id.as_str()).collect();
        for line in &lines {
            let (_, ids) = line.split_once(": ").expect("prefix: ids");
            for id in ids.split(", ") {
                assert!(known.contains(&id), "{id}");
            }
        }
    }

    #[test]
    fn a_glob_is_reduced_to_its_literal_directory() {
        assert_eq!(glob_to_path("a/b/**/*.rs").as_deref(), Some("a/b"));
        assert_eq!(
            glob_to_path("crates/relais/src/**").as_deref(),
            Some("crates/relais/src")
        );
        assert_eq!(glob_to_path("**"), None);
        assert_eq!(glob_to_path("{a,b}/**"), None);
        assert_eq!(glob_to_path("*/x"), None);
        assert_eq!(
            glob_to_path("docs/SPEC.md").as_deref(),
            Some("docs/SPEC.md")
        );
        assert_eq!(
            query_paths(
                &["a/b/**".to_string(), "**".to_string()],
                &["a/b".to_string(), "README.md".to_string()]
            ),
            ["a/b", "README.md"]
        );
    }

    #[test]
    fn the_worker_asks_for_the_top_20() {
        let args = relevant_args(&RelevantQuery::default());
        let top = args.iter().position(|arg| arg == "--top").expect("--top");
        assert_eq!(args[top + 1], "20");
    }

    #[test]
    fn the_decisions_argv_has_one_path_per_file_and_no_changed_flag() {
        let args = decisions_args(&["a/b.rs".to_string(), "c.md".to_string()]);
        assert_eq!(
            args,
            [
                "relevant",
                "--json",
                "--top",
                "20",
                "--path=a/b.rs",
                "--path=c.md"
            ]
        );
        assert!(!args.iter().any(|arg| arg.contains("changed")));
    }

    #[test]
    fn decisions_come_from_a_bounded_spawn_and_a_failure_is_a_decisions_gap() {
        let ok = fake_greentopo(
            r#"printf '%s' '{"keys":[{"key":"k.k","state":"active","adr":"ADR-1","choice":"c"}],"rules":[]}'"#,
        );
        let keys = fetch_decisions(&ok, &["a".to_string()]).expect("keys");
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].key, "k.k");
        let failing = fake_greentopo("exit 3");
        let gap = fetch_decisions(&failing, &["a".to_string()]).expect_err("gap");
        assert_eq!(gap.cause, GapCause::Exited(3));
        let garbled = fake_greentopo("printf '%s' nope");
        let gap = fetch_decisions(&garbled, &["a".to_string()]).expect_err("gap");
        assert_eq!(gap.source, GuidanceSource::Decisions);
    }

    #[test]
    fn argv_uses_the_joined_form_for_flag_looking_values() {
        let args = relevant_args(&RelevantQuery {
            paths: vec!["-rf".to_string()],
            text: "--json is the objective".to_string(),
        });
        assert!(args.contains(&"--path=-rf".to_string()), "{args:?}");
        assert!(
            args.contains(&"--text=--json is the objective".to_string()),
            "{args:?}"
        );
        assert!(!args.contains(&"-rf".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("--json"));
    }

    #[test]
    fn an_oversize_objective_is_cut_to_2_kib_on_a_char_boundary() {
        // 'é' is two bytes: 2048 is even, so shift by one ASCII byte to
        // put the limit in the middle of a character.
        let text = format!("a{}", "é".repeat(2000));
        let args = relevant_args(&RelevantQuery {
            paths: vec![],
            text,
        });
        let value = args
            .iter()
            .find_map(|arg| arg.strip_prefix("--text="))
            .expect("text");
        assert!(value.len() <= OBJECTIVE_ARGV_BYTES);
        assert_eq!(value.len(), OBJECTIVE_ARGV_BYTES - 1);
        assert!(value.ends_with('é'));
    }

    fn sh(script: &str, source: GuidanceSource, timeout: Duration) -> Result<String, GuidanceGap> {
        run_greentopo(
            "sh",
            &["-c".to_string(), script.to_string()],
            Path::new("."),
            source,
            timeout,
            None,
        )
    }

    #[test]
    fn every_way_a_spawn_fails_is_a_gap() {
        let five = Duration::from_secs(5);
        assert_eq!(
            sh("echo hi", GuidanceSource::Index, five).as_deref(),
            Ok("hi\n")
        );

        let exit1 = sh("exit 1", GuidanceSource::Index, five).unwrap_err();
        assert_eq!(exit1.cause, GapCause::Exited(1));
        let exit2 = sh("exit 2", GuidanceSource::Relevant, five).unwrap_err();
        assert_eq!(exit2.cause, GapCause::Exited(2));
        assert_eq!(exit2.describe(), "relevant missing (greentopo exit 2)");

        let slow = sh(
            "sleep 5",
            GuidanceSource::Relevant,
            Duration::from_millis(100),
        )
        .unwrap_err();
        assert_eq!(slow.cause, GapCause::NoAnswer);
        assert!(slow.detail.contains("timed out"), "{}", slow.detail);

        let missing = run_greentopo(
            "relais-no-such-binary-4f3a",
            &[],
            Path::new("."),
            GuidanceSource::Index,
            five,
            None,
        )
        .unwrap_err();
        assert_eq!(missing.cause, GapCause::NotLaunched, "{missing:?}");
    }

    #[test]
    fn a_cancelled_spawn_returns_a_gap_well_before_the_timeout() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let cancel = AtomicBool::new(false);
        let timeout = Duration::from_secs(30);
        let started = std::time::Instant::now();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                cancel.store(true, Ordering::SeqCst);
            });
            run_greentopo(
                "sleep",
                &["30".to_string()],
                Path::new("."),
                GuidanceSource::Relevant,
                timeout,
                Some(&cancel),
            )
        });
        let gap = result.expect_err("a cancelled spawn is a gap");
        assert_eq!(gap.cause, GapCause::NoAnswer);
        assert_eq!(gap.source, GuidanceSource::Relevant);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert!(started.elapsed() < timeout);
    }

    #[test]
    fn an_unknown_rank_state_is_kept_as_greentopo_wrote_it() {
        assert_eq!(
            RankState::from("retired".to_string()),
            RankState::Other("retired".into())
        );
        assert_eq!(String::from(RankState::Other("retired".into())), "retired");
    }

    fn guidance_with(index: usize, relevant: usize) -> Guidance {
        Guidance {
            index: (0..index)
                .map(|i| format!("group{i}.rule-{i:04}"))
                .collect(),
            relevant_rules: (0..relevant)
                .map(|i| RuleRef {
                    id: format!("rel.rule-{i}"),
                    level: "constraint".into(),
                    statement: "s".repeat(100),
                })
                .collect(),
            ..Guidance::default()
        }
    }

    fn ranked_key(key: &str, state: RankState, choice: Option<&str>) -> RankedKey {
        RankedKey {
            key: key.to_string(),
            state,
            adr: Some("decisions:ADR-0006".into()),
            choice: choice.map(str::to_string),
            scope: None,
        }
    }

    fn twenty_and_twenty() -> Guidance {
        let mut guidance = guidance_with(2, 20);
        guidance.relevant_keys = (0..20)
            .map(|i| {
                ranked_key(
                    &format!("k.key-{i}"),
                    RankState::Active,
                    Some(&"c".repeat(100)),
                )
            })
            .collect();
        guidance
    }

    #[test]
    fn over_budget_cuts_each_list_from_its_own_tail_in_proportion() {
        let mut guidance = twenty_and_twenty();
        let full = rendered_bytes(&guidance.index_lines())
            + rendered_bytes(&guidance.relevant_entries(&[]));
        fit_budget(&mut guidance, full / 2);
        let (keys, rules) = (guidance.relevant_keys.len(), guidance.relevant_rules.len());
        assert!(keys > 0 && keys < 20, "{keys}");
        assert!(rules > 0 && rules < 20, "{rules}");
        assert_eq!(guidance.relevant_keys[0].key, "k.key-0");
        assert_eq!(
            guidance.relevant_keys[keys - 1].key,
            format!("k.key-{}", keys - 1)
        );
        assert_eq!(
            guidance.relevant_rules[rules - 1].id,
            format!("rel.rule-{}", rules - 1)
        );
        assert!(
            rendered_bytes(&guidance.index_lines())
                + rendered_bytes(&guidance.relevant_entries(&[]))
                <= full / 2
        );
        assert_eq!(guidance.gaps.len(), 1);
        let gap = &guidance.gaps[0];
        assert_eq!(gap.source, GuidanceSource::RelevantPartial);
        assert!(
            gap.detail
                .contains(&format!("kept {} of 40 by rank", keys + rules)),
            "{}",
            gap.detail
        );
        assert!(gap.detail.contains("bytes over:"), "{}", gap.detail);
        assert!(gap.describe().starts_with("relevant partial"));
    }

    #[test]
    fn a_ranking_that_fits_records_no_gap() {
        let mut fits = twenty_and_twenty();
        fit_budget(&mut fits, GUIDANCE_BUDGET_BYTES * 4);
        assert!(fits.gaps.is_empty());
        assert_eq!(fits.relevant_keys.len() + fits.relevant_rules.len(), 40);
    }

    #[test]
    fn a_fully_cut_ranking_is_relevant_missing_and_the_index_survives() {
        let mut both = guidance_with(10, 50);
        let index_bytes = rendered_bytes(&both.index_lines());
        fit_budget(&mut both, index_bytes + 10);
        assert!(both.relevant_rules.is_empty());
        assert_eq!(both.index.len(), 10, "the index survives while it fits");
        assert_eq!(both.gaps.len(), 1);
        assert_eq!(both.gaps[0].source, GuidanceSource::Relevant);
        assert!(
            both.gaps[0].detail.contains("kept 0 of 50 by rank"),
            "{:?}",
            both.gaps
        );

        let mut tiny = guidance_with(10, 50);
        fit_budget(&mut tiny, 8);
        assert!(tiny.index.is_empty() && tiny.relevant_rules.is_empty());
        let sources: Vec<GuidanceSource> = tiny.gaps.iter().map(|gap| gap.source).collect();
        assert_eq!(sources, [GuidanceSource::Relevant, GuidanceSource::Index]);
    }

    #[test]
    fn an_index_over_the_budget_alone_does_not_cut_a_ranking_that_fits() {
        let mut guidance = guidance_with(50, 2);
        let index_bytes = rendered_bytes(&guidance.index_lines());
        let ranking_bytes = rendered_bytes(&guidance.relevant_entries(&[]));
        assert!(ranking_bytes < index_bytes);
        fit_budget(&mut guidance, ranking_bytes);
        assert!(guidance.index.is_empty());
        assert_eq!(guidance.relevant_rules.len(), 2, "{:?}", guidance.gaps);
        let sources: Vec<GuidanceSource> = guidance.gaps.iter().map(|gap| gap.source).collect();
        assert_eq!(sources, [GuidanceSource::Index]);
    }

    #[test]
    fn a_tie_cuts_a_rule_first() {
        let mut guidance = guidance_with(0, 1);
        guidance.relevant_keys = vec![ranked_key("k.one", RankState::Active, Some("c"))];
        let both = rendered_bytes(&guidance.relevant_entries(&[]));
        fit_budget(&mut guidance, both - 1);
        assert!(guidance.relevant_rules.is_empty());
        assert_eq!(guidance.relevant_keys.len(), 1);
        assert_eq!(guidance.gaps[0].source, GuidanceSource::RelevantPartial);
    }

    #[test]
    fn a_key_that_renders_nothing_survives_the_cut() {
        let mut guidance = guidance_with(0, 5);
        guidance.relevant_keys = vec![
            ranked_key("k.undecided", RankState::Undecided, None),
            ranked_key("k.no-choice", RankState::Active, None),
        ];
        fit_budget(&mut guidance, 0);
        assert!(guidance.relevant_rules.is_empty());
        assert_eq!(guidance.relevant_keys.len(), 2);
        assert!(guidance.gaps[0].detail.contains("kept 0 of 5 by rank"));
    }

    #[test]
    fn code_rules_are_measured_as_skipped() {
        let mut guidance = guidance_with(0, 3);
        guidance.code_rules = vec![CodeRule::new("rel.rule-0".into(), "s".into(), "b".into())];
        let without_first = rendered_bytes(&guidance.relevant_entries(&["rel.rule-0"]));
        fit_budget(&mut guidance, without_first);
        assert!(guidance.gaps.is_empty(), "{:?}", guidance.gaps);
        assert_eq!(
            guidance.relevant_rules.len(),
            3,
            "kept for the prompt to decide"
        );
    }

    #[test]
    fn the_receipt_line_exists_only_for_a_gap() {
        assert_eq!(gap_line(&[]), None);
        let gap = GuidanceGap::new(
            GuidanceSource::Relevant,
            GapCause::Exited(2),
            "greentopo exit 2",
        );
        assert_eq!(
            gap_line(&[gap]).as_deref(),
            Some("guidance: relevant missing (greentopo exit 2)")
        );
    }

    #[test]
    fn a_guidance_less_manifest_value_reads_as_empty() {
        let parsed: Guidance = serde_json::from_str("{}").expect("parses");
        assert_eq!(parsed, Guidance::default());
    }
}
