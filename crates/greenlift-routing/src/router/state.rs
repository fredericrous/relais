//! `relais native router-state`'s document (docs/router-protocol.md),
//! assembled from values the caller read: machine settings, the
//! repository policy, the environment, the ledger's
//! token totals and the agent definitions. Pure.

use std::collections::BTreeMap;

use serde::Serialize;

use super::holdout;
use super::mode::{resolve_mode, Mode};
use super::outcome::TaskOutcome;
use super::pins::{DefinitionPin, PinSource};
use super::stats::median;
use super::table::{default_table, CapabilityTable};
use greenlift_core::orchestration::PriceTable;
use greenlift_ledger::RouterActivation;
use greenlift_policy::policy::{MachineSettings, RepoPolicy, RoutingEnvelope, Tier};

/// The fixed prior per difficulty 1–5 (plan §4), in tokens.
pub const TASK_TOKENS_BY_DIFFICULTY: [u64; 5] = [20_000, 60_000, 150_000, 400_000, 800_000];

/// Below this many completed tasks of one (kind, difficulty), the fixed
/// prior stands in for the observed median.
pub const MIN_TASKS_FOR_MEDIAN: usize = 10;

/// What a check proves, recorded with each check so the learner can
/// weight or filter by kind (the plugin adds `gate` for an amont stamp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckKind {
    Test,
    Lint,
    Build,
}

impl CheckKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            CheckKind::Test => "test",
            CheckKind::Lint => "lint",
            CheckKind::Build => "build",
        }
    }
}

/// Argv prefixes that count as verification everywhere (the contract's
/// built-in list), each with its kind. A type check is a `build` (it
/// compiles), a linter or static analyser a `lint`.
pub const BUILT_IN_CHECKS: &[(&[&str], CheckKind)] = &[
    (&["cargo", "test"], CheckKind::Test),
    (&["cargo", "nextest"], CheckKind::Test),
    (&["cargo", "clippy"], CheckKind::Lint),
    (&["cargo", "check"], CheckKind::Build),
    (&["cargo", "build"], CheckKind::Build),
    (&["npm", "test"], CheckKind::Test),
    (&["pnpm", "test"], CheckKind::Test),
    (&["yarn", "test"], CheckKind::Test),
    (&["bun", "test"], CheckKind::Test),
    (&["pnpm", "run", "test"], CheckKind::Test),
    (&["pnpm", "run", "lint"], CheckKind::Lint),
    (&["pnpm", "run", "build"], CheckKind::Build),
    (&["pnpm", "run", "typecheck"], CheckKind::Build),
    (&["npm", "run", "test"], CheckKind::Test),
    (&["npm", "run", "lint"], CheckKind::Lint),
    (&["npm", "run", "build"], CheckKind::Build),
    (&["npm", "run", "typecheck"], CheckKind::Build),
    (&["tsc"], CheckKind::Build),
    (&["pytest"], CheckKind::Test),
    (&["uv", "run", "pytest"], CheckKind::Test),
    (&["go", "test"], CheckKind::Test),
    (&["go", "vet"], CheckKind::Lint),
    (&["go", "build"], CheckKind::Build),
    (&["golangci-lint", "run"], CheckKind::Lint),
    (&["ruff", "check"], CheckKind::Lint),
    (&["mypy"], CheckKind::Lint),
    (&["pyright"], CheckKind::Lint),
    (&["make", "check"], CheckKind::Test),
    (&["make", "test"], CheckKind::Test),
    (&["make", "lint"], CheckKind::Lint),
    (&["make", "build"], CheckKind::Build),
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TierModel {
    pub model: String,
    pub effort: Option<String>,
}

/// Micro-USD per million tokens; `cache_write` is the 1-hour rate (S0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rates {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Priors {
    pub task_tokens_by_difficulty: [u64; 5],
    /// `"<kind>:<difficulty>"` → the median total tokens of completed
    /// tasks of that class, only where there are at least
    /// [`MIN_TASKS_FOR_MEDIAN`].
    pub task_tokens: BTreeMap<String, u64>,
}

/// The whole document `router-state` prints.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RouterState {
    pub schema: u32,
    pub mode: Mode,
    pub mode_reason: String,
    pub envelope: Option<RoutingEnvelope>,
    pub holdout: bool,
    pub seed: String,
    pub epsilon: f64,
    pub tiers: BTreeMap<&'static str, TierModel>,
    pub capability_table: CapabilityTable,
    pub rates: BTreeMap<String, Option<Rates>>,
    pub priors: Priors,
    pub pins: BTreeMap<String, String>,
    /// Where each entry of `pins` came from, same keys.
    pub pin_sources: BTreeMap<String, PinSource>,
    pub excluded_models: Vec<String>,
    pub checks: Vec<Vec<String>>,
    /// The kind (`test`, `lint`, `build`) of each entry of `checks`, same
    /// order and length.
    pub check_kinds: Vec<&'static str>,
    pub adjustments: Vec<serde_json::Value>,
    /// What `router-observe` accepts beyond the v0.35 form
    /// ([`super::wire::WIRE_ACCEPTS`]); a plugin sends the new form only when
    /// it is listed here.
    pub accepts: Vec<&'static str>,
}

/// What [`build`] is assembled from.
pub struct Inputs<'a> {
    pub session: &'a str,
    pub machine: &'a MachineSettings,
    /// The repository's policy, when the cwd is in a repository with a
    /// valid `relais.toml`.
    pub repo: Option<&'a RepoPolicy>,
    /// `RELAIS_SESSION_ROUTING`, as read.
    pub env_mode: Option<&'a str>,
    /// `(kind, difficulty, total tokens)` of completed tasks.
    pub completed_task_tokens: Vec<(String, u8, u64)>,
    /// Pins from the agent definitions, user scope first so the project's
    /// win on a shared name.
    pub definition_pins: Vec<DefinitionPin>,
    /// The exploration stop rule fired (`explore::stop_check`): epsilon is
    /// served as 0.
    pub exploration_stopped: bool,
    /// The active activations (`router_activations`), served as
    /// `adjustments` only when `echoes_activation` is set.
    pub activations: Vec<RouterActivation>,
    /// The plugin said it echoes `activation_id`
    /// ([`ECHOES_ENV`]): ADR-0018 §5.
    pub echoes_activation: bool,
}

/// The environment variable a plugin sets on its `router-state` call to say
/// it applies a learned adjustment and echoes its `activation_id` through
/// `router-observe`. A new argv flag would make an older relais exit 2.
pub const ECHOES_ENV: &str = "RELAIS_ROUTER_ECHOES";

/// The value of [`ECHOES_ENV`] that says it: exactly `activation_id`, or
/// one item of a comma list. Any other or empty value is unset.
pub fn echoes_activation(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.split(',').any(|item| item.trim() == "activation_id"))
}

/// The adjustment shape this relais serves (ADR-0018 §6).
pub const ADJUSTMENT_VERSION: i64 = 1;

const RELATIONS: [&str; 2] = ["new_task", "subagent"];
const BANDS: [&str; 3] = ["d1-2", "d3", "d4-5"];

/// `adjustments` for the active activations, and one line for each row not
/// served (another version, or a stratum this relais cannot read). Entries
/// are served only to a plugin that echoes the id.
pub fn adjustments(
    activations: &[RouterActivation],
    echoes_activation: bool,
) -> (Vec<serde_json::Value>, Vec<String>) {
    let mut served = Vec::new();
    let mut skipped = Vec::new();
    if !echoes_activation {
        return (served, skipped);
    }
    for row in activations {
        if row.adjustment_version != ADJUSTMENT_VERSION {
            skipped.push(format!(
                "router_activations id {} has adjustment_version {}; this relais serves {}; skipped",
                row.id, row.adjustment_version, ADJUSTMENT_VERSION
            ));
            continue;
        }
        if !RELATIONS.contains(&row.relation.as_str())
            || !BANDS.contains(&row.band.as_str())
            || row.kind.is_empty()
            || row.scope.is_empty()
        {
            skipped.push(format!(
                "router_activations id {} names a stratum this relais cannot read; skipped",
                row.id
            ));
            continue;
        }
        served.push(serde_json::json!({
            "relation": row.relation,
            "kind": row.kind,
            "band": row.band,
            "scope": row.scope,
            "step": -1,
            "activation_id": row.id,
        }));
    }
    (served, skipped)
}

/// What a machine-pinned agent with no definition pin is served as: the
/// plugin never overrides a pinned type, and `inherit` is Claude Code's
/// own word for "leave the model where it would be".
pub const MACHINE_PIN: &str = "inherit";

/// The default model per tier, when the repository names none.
fn default_tier_model(tier: Tier) -> &'static str {
    match tier {
        Tier::Research => "haiku",
        Tier::Implementation => "sonnet",
        Tier::Escalation => "opus",
    }
}

fn tiers(inputs: &Inputs<'_>) -> BTreeMap<&'static str, TierModel> {
    let routing = &inputs.machine.session_routing;
    [Tier::Research, Tier::Implementation, Tier::Escalation]
        .into_iter()
        .map(|tier| {
            let profile = inputs.repo.and_then(|repo| repo.models.get(&tier));
            let model = profile.map_or(default_tier_model(tier), |p| p.id.as_str());
            (
                tier.as_str(),
                TierModel {
                    model: routing.full_model_id(model),
                    effort: profile
                        .and_then(|p| p.effort.as_ref())
                        .map(|e| e.as_str().to_string()),
                },
            )
        })
        .collect()
}

fn rates(
    pricing: &PriceTable,
    models: impl IntoIterator<Item = String>,
) -> BTreeMap<String, Option<Rates>> {
    models
        .into_iter()
        .map(|model| {
            let rate = pricing.rate(&model).map(|price| Rates {
                input: price.input,
                output: price.output,
                cache_read: price.cache_read,
                cache_write: price.cache_write_1h,
            });
            (model, rate)
        })
        .collect()
}

/// The per-class medians, only where a class has enough tasks.
pub fn task_token_priors(totals: &[(String, u8, u64)]) -> BTreeMap<String, u64> {
    let mut by_class: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for (kind, difficulty, tokens) in totals {
        by_class
            .entry(format!("{kind}:{difficulty}"))
            .or_default()
            .push(*tokens);
    }
    by_class
        .into_iter()
        .filter(|(_, tokens)| tokens.len() >= MIN_TASKS_FOR_MEDIAN)
        .filter_map(|(class, mut tokens)| median(&mut tokens).map(|m| (class, m)))
        .collect()
}

/// The kind of a check argv: the built-in prefix it starts with, else
/// `test` (a repository's own verification command).
fn kind_of(argv: &[String]) -> CheckKind {
    BUILT_IN_CHECKS
        .iter()
        .find(|(prefix, _)| {
            prefix.len() <= argv.len() && prefix.iter().zip(argv).all(|(p, a)| p == a)
        })
        .map_or(CheckKind::Test, |(_, kind)| *kind)
}

/// The repository's check argv, then the built-in list, each once, with
/// its kind.
pub fn checks(repo: Option<&RepoPolicy>) -> Vec<(Vec<String>, CheckKind)> {
    let mut out: Vec<(Vec<String>, CheckKind)> = Vec::new();
    let repo_commands = repo
        .into_iter()
        .flat_map(|repo| repo.verification.profiles.values())
        .flat_map(|profile| profile.commands.iter())
        .map(|command| command.argv.clone());
    let built_in = BUILT_IN_CHECKS
        .iter()
        .map(|(argv, _)| argv.iter().map(|word| word.to_string()).collect());
    for argv in repo_commands.chain(built_in) {
        if !argv.is_empty() && !out.iter().any(|(seen, _)| *seen == argv) {
            let kind = kind_of(&argv);
            out.push((argv, kind));
        }
    }
    out
}

/// The outcomes whose tasks feed the token priors.
pub const COMPLETED: [&str; 2] = [
    TaskOutcome::CompletedVerified.as_str(),
    TaskOutcome::CompletedAccepted.as_str(),
];

/// The document, from its inputs.
pub fn build(inputs: Inputs<'_>) -> RouterState {
    let routing = &inputs.machine.session_routing;
    let (mode, mode_reason) = resolve_mode(
        routing.envelope.is_some(),
        routing.off.is_some(),
        inputs.env_mode,
    );
    let draw = holdout::draw(inputs.session, routing.holdout_rate);
    let tiers = tiers(&inputs);
    let pricing = inputs
        .machine
        .pricing
        .clone()
        .unwrap_or_else(PriceTable::empty)
        .with_built_in_defaults();
    let mut models: Vec<String> = tiers.values().map(|tier| tier.model.clone()).collect();
    models.extend(routing.resolved_model_ids().into_values());
    let mut pins: BTreeMap<String, String> = BTreeMap::new();
    let mut pin_sources: BTreeMap<String, PinSource> = BTreeMap::new();
    for agent in &routing.pinned_agents {
        pins.insert(agent.clone(), MACHINE_PIN.to_string());
        pin_sources.insert(agent.clone(), PinSource::Machine);
    }
    for pin in &inputs.definition_pins {
        pins.insert(pin.agent.clone(), pin.model.clone());
        pin_sources.insert(pin.agent.clone(), pin.source);
    }
    let (checks, check_kinds): (Vec<Vec<String>>, Vec<&'static str>) = checks(inputs.repo)
        .into_iter()
        .map(|(argv, kind)| (argv, kind.as_str()))
        .unzip();
    RouterState {
        schema: 1,
        mode,
        mode_reason,
        envelope: routing.envelope.clone(),
        holdout: draw.holdout,
        seed: draw.seed,
        epsilon: if inputs.exploration_stopped {
            0.0
        } else {
            routing.effective_epsilon()
        },
        tiers,
        capability_table: default_table(),
        rates: rates(&pricing, models),
        priors: Priors {
            task_tokens_by_difficulty: TASK_TOKENS_BY_DIFFICULTY,
            task_tokens: task_token_priors(&inputs.completed_task_tokens),
        },
        pins,
        pin_sources,
        excluded_models: routing.excluded_models.clone(),
        checks,
        check_kinds,
        adjustments: adjustments(&inputs.activations, inputs.echoes_activation).0,
        accepts: super::wire::WIRE_ACCEPTS.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(extra: &str) -> MachineSettings {
        MachineSettings::from_toml_str(&format!("schema_version = 1\n{extra}")).unwrap()
    }

    fn inputs<'a>(machine: &'a MachineSettings, repo: Option<&'a RepoPolicy>) -> Inputs<'a> {
        Inputs {
            session: "s0",
            machine,
            repo,
            env_mode: None,
            completed_task_tokens: vec![],
            definition_pins: vec![],
            exploration_stopped: false,
            activations: vec![],
            echoes_activation: false,
        }
    }

    fn activation(id: i64, version: i64, band: &str) -> RouterActivation {
        RouterActivation {
            id,
            relation: "subagent".into(),
            kind: "review".into(),
            band: band.into(),
            scope: "*".into(),
            adjustment_json: r#"{"step":-1}"#.into(),
            adjustment_version: version,
            label_policy_version: 2,
            evidence_fingerprint: "f".into(),
            drawn_strong: 30,
            evaluate_json: "{}".into(),
            activated_at: "2026-12-14T10:00:00Z".into(),
            activated_by: "person".into(),
            envelope_json: None,
        }
    }

    #[test]
    fn an_active_row_is_served_only_to_a_plugin_that_echoes_the_id() {
        let machine = machine("");
        let mut served = inputs(&machine, None);
        served.activations = vec![activation(7, 1, "d3")];
        served.echoes_activation = true;
        assert_eq!(
            build(served).adjustments,
            vec![serde_json::json!({
                "relation": "subagent", "kind": "review", "band": "d3",
                "scope": "*", "step": -1, "activation_id": 7
            })]
        );
        let mut silent = inputs(&machine, None);
        silent.activations = vec![activation(7, 1, "d3")];
        assert!(build(silent).adjustments.is_empty());
    }

    #[test]
    fn a_row_of_another_version_or_an_unreadable_stratum_is_skipped_with_a_line() {
        let (served, skipped) = adjustments(
            &[
                activation(1, 2, "d3"),
                activation(2, 1, "d9"),
                activation(3, 1, "d4-5"),
            ],
            true,
        );
        assert_eq!(served.len(), 1);
        assert_eq!(served[0]["activation_id"], 3);
        assert_eq!(skipped.len(), 2);
        assert!(skipped[0].contains("id 1 has adjustment_version 2; this relais serves 1; skipped"));
    }

    #[test]
    fn the_echo_signal_is_exact_or_one_item_of_a_list() {
        assert!(echoes_activation(Some("activation_id")));
        assert!(echoes_activation(Some("x, activation_id")));
        assert!(!echoes_activation(Some("")));
        assert!(!echoes_activation(Some("foo")));
        assert!(!echoes_activation(Some("activation_ids")));
        assert!(!echoes_activation(None));
    }

    #[test]
    fn a_stopped_exploration_serves_epsilon_zero() {
        let machine = machine(
            "[session_routing]\nepsilon = 0.1\n\
             envelope = { granted_at = \"2026-10-07T00:00:00Z\", by = \"me\", epsilon_max = 0.1, source = \"cli\" }\n",
        );
        assert_eq!(build(inputs(&machine, None)).epsilon, 0.1);
        let mut stopped = inputs(&machine, None);
        stopped.exploration_stopped = true;
        assert_eq!(build(stopped).epsilon, 0.0);
    }

    #[test]
    fn with_no_repository_the_tiers_are_the_defaults_as_full_ids() {
        let machine = machine("");
        let state = build(inputs(&machine, None));
        assert_eq!(state.tiers["research"].model, "claude-haiku-5-5");
        assert_eq!(state.tiers["implementation"].model, "claude-sonnet-5-5");
        assert_eq!(state.tiers["escalation"].model, "claude-opus-5-5");
        assert_eq!(state.mode, Mode::Shadow);
        assert_eq!(state.epsilon, 0.0);
        assert!(state.adjustments.is_empty());
        assert_eq!(state.checks[0], vec!["cargo", "test"]);
    }

    #[test]
    fn every_check_is_served_with_its_kind() {
        let machine = machine("");
        let state = build(inputs(&machine, None));
        assert_eq!(state.checks.len(), state.check_kinds.len());
        let kind = |words: &[&str]| {
            let at = state
                .checks
                .iter()
                .position(|argv| argv == words)
                .unwrap_or_else(|| panic!("{words:?} is not a check"));
            state.check_kinds[at]
        };
        assert_eq!(kind(&["cargo", "test"]), "test");
        assert_eq!(kind(&["go", "test"]), "test");
        assert_eq!(kind(&["cargo", "clippy"]), "lint");
        assert_eq!(kind(&["golangci-lint", "run"]), "lint");
        assert_eq!(kind(&["go", "vet"]), "lint");
        assert_eq!(kind(&["pnpm", "run", "typecheck"]), "build");
        assert_eq!(kind(&["make", "build"]), "build");
        assert_eq!(kind(&["tsc"]), "build");
    }

    #[test]
    fn repository_tiers_resolve_aliases_and_keep_their_effort_and_checks() {
        let repo = RepoPolicy::from_toml_str(
            "schema_version = 1\n[models.research]\nid = \"haiku\"\n\
             [models.implementation]\nid = \"claude-sonnet-9\"\neffort = \"medium\"\n\
             [models.escalation]\nid = \"fable\"\n\
             [[verification.profiles.default.commands]]\nargv = [\"make\", \"check\"]\n\
             [[verification.profiles.default.commands]]\nargv = [\"just\", \"lint\"]\n",
        )
        .unwrap();
        let machine = machine("");
        let state = build(inputs(&machine, Some(&repo)));
        assert_eq!(state.tiers["implementation"].model, "claude-sonnet-9");
        assert_eq!(
            state.tiers["implementation"].effort.as_deref(),
            Some("medium")
        );
        assert_eq!(state.tiers["escalation"].model, "claude-fable-5-1");
        assert_eq!(state.checks[0], vec!["make", "check"]);
        assert_eq!(state.checks[1], vec!["just", "lint"]);
        // `make check` is not listed twice.
        assert_eq!(
            state
                .checks
                .iter()
                .filter(|argv| *argv == &vec!["make".to_string(), "check".into()])
                .count(),
            1
        );
    }

    #[test]
    fn rates_are_per_million_with_the_one_hour_write_and_null_when_unpriced() {
        let machine = machine(
            "[session_routing]\nmodel_ids = { opus = \"claude-mystery-9\" }\n\
             [pricing]\nversion = \"v\"\n[[pricing.models]]\nids = [\"claude-haiku-5-5\"]\n\
             input = 1000000\noutput = 5000000\ncache_read = 100000\ncache_write_5m = 1250000\n\
             cache_write_1h = 2000000\n",
        );
        let state = build(inputs(&machine, None));
        assert_eq!(
            state.rates["claude-haiku-5-5"],
            Some(Rates {
                input: 1_000_000,
                output: 5_000_000,
                cache_read: 100_000,
                cache_write: 2_000_000,
            })
        );
        // A model neither machine.toml nor the built-in list prices.
        assert_eq!(state.rates["claude-mystery-9"], None);
        let json = serde_json::to_value(&state).unwrap();
        assert!(json["rates"]["claude-mystery-9"].is_null());
    }

    #[test]
    fn haiku_is_priced_from_the_built_in_list_unless_machine_toml_prices_it() {
        let machine_without = machine("");
        let state = build(inputs(&machine_without, None));
        assert_eq!(
            state.rates["claude-haiku-5-5"],
            Some(Rates {
                input: 500_000,
                output: 2_500_000,
                cache_read: 50_000,
                cache_write: 1_000_000,
            })
        );
        // The other current models come from the built-in list too.
        assert_eq!(
            state.rates["claude-sonnet-5-5"].as_ref().map(|r| r.input),
            Some(2_000_000)
        );
    }

    #[test]
    fn priors_use_a_median_only_from_ten_completed_tasks() {
        let mut totals: Vec<(String, u8, u64)> = (0..10)
            .map(|i| ("edit".to_string(), 2, 1000 * (i + 1)))
            .collect();
        totals.extend((0..9).map(|_| ("debug".to_string(), 3, 5)));
        let priors = task_token_priors(&totals);
        assert_eq!(priors.get("edit:2"), Some(&5000));
        assert_eq!(priors.get("debug:3"), None);
    }

    #[test]
    fn pins_join_definitions_and_machine_pins() {
        let machine = machine("[session_routing]\npinned_agents = [\"keep-me\", \"both\"]\n");
        let mut inputs = inputs(&machine, None);
        inputs.definition_pins = vec![
            DefinitionPin {
                agent: "both".into(),
                model: "opus".into(),
                source: PinSource::Preferred,
            },
            DefinitionPin {
                agent: "mine".into(),
                model: "sonnet".into(),
                source: PinSource::Own,
            },
        ];
        let state = build(inputs);
        assert!(state.pins.keys().eq(state.pin_sources.keys()));
        assert_eq!(state.pins["keep-me"], "inherit");
        assert_eq!(state.pins["both"], "opus");
        assert_eq!(state.pin_sources["keep-me"], PinSource::Machine);
        assert_eq!(state.pin_sources["both"], PinSource::Preferred);
        let json = serde_json::to_value(&state).unwrap();
        assert_eq!(json["pin_sources"]["both"], "preferred");
        assert_eq!(json["pin_sources"]["keep-me"], "machine");
        assert_eq!(json["pin_sources"]["mine"], "own");
    }

    #[test]
    fn the_document_accepts_the_answered_form() {
        let machine = machine("");
        assert_eq!(
            build(inputs(&machine, None)).accepts,
            [
                "answered",
                "parent_task_id",
                "unmatched_checks",
                "outcome_uncorrected",
                "activation_id"
            ]
        );
    }

    #[test]
    fn the_document_has_exactly_the_contracts_keys() {
        let machine = machine("");
        let value = serde_json::to_value(build(inputs(&machine, None))).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "accepts",
                "adjustments",
                "capability_table",
                "check_kinds",
                "checks",
                "envelope",
                "epsilon",
                "excluded_models",
                "holdout",
                "mode",
                "mode_reason",
                "pin_sources",
                "pins",
                "priors",
                "rates",
                "schema",
                "seed",
                "tiers",
            ]
        );
    }
}
