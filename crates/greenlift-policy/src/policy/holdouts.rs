//! `[holdouts]` in machine.toml (ADR-0045): the declared holdouts and the
//! raw TOML shapes they are read from and written back to.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::repo::{CommandSpec, ReuseSpec};

/// `[holdouts]` in machine.toml (ADR-0045): the store every holdout is
/// read from, and per repository directory name the holdouts it declares
/// (`[holdouts.<repo>.<name>]`). Read by preflight only; a worker never
/// sees any of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldoutSettings {
    /// A git URL.
    pub store: Option<String>,
    pub git_ref: String,
    pub repos: BTreeMap<String, BTreeMap<String, HoldoutDecl>>,
    /// Names a `[holdouts.<repo>.<name>] enabled = false` table turns off:
    /// a holdout the store declares is then not used. Such a table declares
    /// nothing itself, so [`Self::declaration`] never sees these names.
    pub disabled: BTreeMap<String, BTreeSet<String>>,
    /// Names the store declared that [`Self::with_discovered`] added, by
    /// repository: a name here has the store as its source, any other
    /// declaration is machine.toml's. Never read from or written to
    /// machine.toml.
    pub from_store: BTreeMap<String, BTreeSet<String>>,
    /// How long store discovery as a whole, `ls-remote` included, may take
    /// before the store counts as unreachable. Not a machine.toml key: a
    /// test injects a shorter one.
    pub discovery_bound: std::time::Duration,
}

/// The bound of store discovery: the store is asked for its commit within it
/// and its files are fetched within what is left.
pub const DEFAULT_HOLDOUT_DISCOVERY_BOUND: std::time::Duration = std::time::Duration::from_secs(30);

/// Where a holdout's effective declaration comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclSource {
    Machine,
    Store,
}

impl DeclSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Machine => "machine",
            Self::Store => "store",
        }
    }
}

/// The default `ref` of the holdout store.
const DEFAULT_HOLDOUT_REF: &str = "main";

impl Default for HoldoutSettings {
    fn default() -> Self {
        Self {
            store: None,
            git_ref: DEFAULT_HOLDOUT_REF.to_string(),
            repos: BTreeMap::new(),
            disabled: BTreeMap::new(),
            from_store: BTreeMap::new(),
            discovery_bound: DEFAULT_HOLDOUT_DISCOVERY_BOUND,
        }
    }
}

/// The `timeout_seconds` of a holdout that sets none, in machine.toml or in
/// the store: a holdout builds the candidate, so the generic 300 s is too
/// short.
pub const DEFAULT_HOLDOUT_TIMEOUT_SECONDS: u64 = 1200;

impl HoldoutSettings {
    /// These settings with the store's declarations for `repo` added: a
    /// machine.toml table of the same name replaces the store's, and a
    /// `{ enabled = false }` table drops it. The result is the one set of
    /// declarations preflight and `greenlift plan` look holdouts up in.
    pub fn with_discovered(&self, repo: &str, discovered: BTreeMap<String, HoldoutDecl>) -> Self {
        let mut effective = self.clone();
        let off = self.disabled.get(repo);
        let named = effective.repos.entry(repo.to_string()).or_default();
        for (name, decl) in discovered {
            if off.is_some_and(|names| names.contains(&name)) {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = named.entry(name.clone()) {
                slot.insert(decl);
                effective
                    .from_store
                    .entry(repo.to_string())
                    .or_default()
                    .insert(name);
            }
        }
        if named.is_empty() {
            effective.repos.remove(repo);
        }
        effective.disabled.clear();
        effective
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The declaration of holdout `name` for the repository directory `repo`.
    pub fn declaration(&self, repo: &str, name: &str) -> Option<&HoldoutDecl> {
        self.repos.get(repo).and_then(|named| named.get(name))
    }

    /// Where the declaration of holdout `name` for `repo` comes from.
    pub fn source_of(&self, repo: &str, name: &str) -> DeclSource {
        if self
            .from_store
            .get(repo)
            .is_some_and(|names| names.contains(name))
        {
            DeclSource::Store
        } else {
            DeclSource::Machine
        }
    }

    /// Every holdout name declared for `repo`.
    pub fn declared_names(&self, repo: &str) -> Vec<String> {
        self.repos
            .get(repo)
            .map(|named| named.keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// One `[holdouts.<repo>.<name>]` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldoutDecl {
    /// The holdout's file inside the store.
    pub path: String,
    /// Where it is copied in the verification tree: repo-relative, clean.
    pub overlay: String,
    /// What runs it; `junit` is required for a holdout.
    pub command: CommandSpec,
    /// A runner config inside the store (for example a nextest.toml).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    /// Repo-relative globs of the files in the candidate's tree the
    /// holdout command depends on (a crate's `Cargo.toml`, a
    /// `.config/nextest.toml`). They are protected verification inputs for
    /// a run whose contract names this holdout.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// Where the holdout attaches to a task that does not name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach: Option<HoldoutAttach>,
}

/// `[holdouts.<repo>.<name>].attach`: both lists are non-empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldoutAttach {
    /// Contract task types; never `unclassified`.
    pub task_types: Vec<greenlift_core::contract::TaskType>,
    /// Repo-relative globs.
    pub paths: Vec<String>,
}

impl HoldoutAttach {
    /// An `attach` table as written: `key` names it in the message of a
    /// bad one.
    pub fn parse(key: &str, task_types: Vec<String>, paths: Vec<String>) -> Result<Self, String> {
        if task_types.is_empty() {
            return Err(format!(
                "{key}.task_types must not be empty; allowed: {}",
                greenlift_core::contract::TaskType::declarable_list()
            ));
        }
        if paths.is_empty() {
            return Err(format!("{key}.paths must not be empty"));
        }
        let task_types = task_types
            .iter()
            .map(|text| {
                greenlift_core::contract::TaskType::parse_declared(text).ok_or_else(|| {
                    format!(
                        "{key}.task_types: `{text}` is not a task type; allowed: {}",
                        greenlift_core::contract::TaskType::declarable_list()
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { task_types, paths })
    }

    /// Both lists are non-empty and no task type is `unclassified`: what
    /// a declaration read from machine.toml guarantees, re-checked for one
    /// read back from the ledger.
    pub fn check(&self) -> Result<(), String> {
        if self.task_types.is_empty() {
            return Err("attach.task_types is empty".to_string());
        }
        if self.paths.is_empty() {
            return Err("attach.paths is empty".to_string());
        }
        if self
            .task_types
            .contains(&greenlift_core::contract::TaskType::Unclassified)
        {
            return Err("attach.task_types lists `unclassified`".to_string());
        }
        Ok(())
    }
}

/// `command` of a machine.toml table: a [`CommandSpec`] whose
/// `timeout_seconds` defaults to [`DEFAULT_HOLDOUT_TIMEOUT_SECONDS`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHoldoutCommand {
    #[serde(default)]
    name: Option<String>,
    argv: Vec<String>,
    #[serde(default = "default_holdout_timeout")]
    timeout_seconds: u64,
    #[serde(default)]
    junit: Option<String>,
    #[serde(default)]
    reuse: Option<ReuseSpec>,
    #[serde(default)]
    weight: Option<u32>,
    #[serde(default)]
    retry: Option<u32>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

fn default_holdout_timeout() -> u64 {
    DEFAULT_HOLDOUT_TIMEOUT_SECONDS
}

impl From<RawHoldoutCommand> for CommandSpec {
    fn from(raw: RawHoldoutCommand) -> Self {
        Self {
            name: raw.name,
            argv: raw.argv,
            timeout_seconds: raw.timeout_seconds,
            junit: raw.junit,
            reuse: raw.reuse,
            weight: raw.weight,
            retry: raw.retry,
            env: raw.env,
        }
    }
}

/// A declaration as written, before `attach` is checked against the key
/// path it sits under. With `enabled = false` and nothing else it is an
/// override that turns a store holdout off.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHoldoutDecl {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    overlay: Option<String>,
    #[serde(default)]
    command: Option<RawHoldoutCommand>,
    #[serde(default)]
    config: Option<String>,
    #[serde(default)]
    inputs: Vec<String>,
    #[serde(default)]
    attach: Option<RawHoldoutAttach>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHoldoutAttach {
    task_types: Vec<String>,
    paths: Vec<String>,
}

/// What one `[holdouts.<repo>.<name>]` table is.
enum HoldoutTable {
    Declared(Box<HoldoutDecl>),
    Off,
}

impl RawHoldoutDecl {
    fn validate(self, repo: &str, name: &str) -> Result<HoldoutTable, String> {
        let table = format!("[holdouts.{repo}.{name}]");
        let declares = self.path.is_some()
            || self.overlay.is_some()
            || self.command.is_some()
            || self.config.is_some()
            || !self.inputs.is_empty()
            || self.attach.is_some();
        match (self.enabled, declares) {
            (Some(false), false) => return Ok(HoldoutTable::Off),
            (Some(_), _) => {
                return Err(format!(
                    "{table}: `enabled` is only accepted as `enabled = false` alone"
                ))
            }
            (None, _) => {}
        }
        let missing = |field: &str| format!("{table}: missing field `{field}`");
        let path = self.path.ok_or_else(|| missing("path"))?;
        let overlay = self.overlay.ok_or_else(|| missing("overlay"))?;
        let command = self.command.ok_or_else(|| missing("command"))?;
        let key = format!("{table}.attach");
        let attach = self
            .attach
            .map(|raw| HoldoutAttach::parse(&key, raw.task_types, raw.paths))
            .transpose()?;
        Ok(HoldoutTable::Declared(Box::new(HoldoutDecl {
            path,
            overlay,
            command: command.into(),
            config: self.config,
            inputs: self.inputs,
            attach,
        })))
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum HoldoutEntry {
    Text(String),
    Repo(BTreeMap<String, RawHoldoutDecl>),
}

impl<'de> Deserialize<'de> for HoldoutSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let entries = BTreeMap::<String, HoldoutEntry>::deserialize(deserializer)?;
        let mut settings = Self::default();
        for (key, entry) in entries {
            match (key.as_str(), entry) {
                ("store", HoldoutEntry::Text(url)) => settings.store = Some(url),
                ("ref", HoldoutEntry::Text(git_ref)) => settings.git_ref = git_ref,
                ("store" | "ref", HoldoutEntry::Repo(_)) => {
                    return Err(serde::de::Error::custom(format!(
                        "[holdouts] `{key}` must be a string"
                    )))
                }
                (_, HoldoutEntry::Repo(named)) => {
                    let mut declared = BTreeMap::new();
                    let mut off = BTreeSet::new();
                    for (name, raw) in named {
                        match raw
                            .validate(&key, &name)
                            .map_err(serde::de::Error::custom)?
                        {
                            HoldoutTable::Declared(decl) => {
                                declared.insert(name, *decl);
                            }
                            HoldoutTable::Off => {
                                off.insert(name);
                            }
                        }
                    }
                    if !off.is_empty() {
                        settings.disabled.insert(key.clone(), off);
                    }
                    if !declared.is_empty() {
                        settings.repos.insert(key, declared);
                    }
                }
                (_, HoldoutEntry::Text(_)) => {
                    return Err(serde::de::Error::custom(format!(
                        "unknown key `{key}` in [holdouts]: expected `store`, `ref` or a \
                         repository table"
                    )))
                }
            }
        }
        Ok(settings)
    }
}

/// A table as written back to machine.toml.
#[derive(Serialize)]
#[serde(untagged)]
enum HoldoutTableRef<'a> {
    Declared(&'a HoldoutDecl),
    Off { enabled: bool },
}

impl Serialize for HoldoutSettings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if let Some(store) = &self.store {
            map.serialize_entry("store", store)?;
        }
        map.serialize_entry("ref", &self.git_ref)?;
        let repo_names: BTreeSet<&String> = self.repos.keys().chain(self.disabled.keys()).collect();
        for repo in repo_names {
            let mut tables: BTreeMap<&String, HoldoutTableRef<'_>> = BTreeMap::new();
            for (name, decl) in self.repos.get(repo).into_iter().flatten() {
                tables.insert(name, HoldoutTableRef::Declared(decl));
            }
            for name in self.disabled.get(repo).into_iter().flatten() {
                tables.insert(name, HoldoutTableRef::Off { enabled: false });
            }
            map.serialize_entry(repo, &tables)?;
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::policy::{MachineSettings, PolicyError};

    #[test]
    fn holdouts_parse_from_the_design_example_and_default_when_absent() {
        let bare = "schema_version = 1\n";
        assert!(MachineSettings::from_toml_str(bare)
            .expect("parses")
            .holdouts
            .is_default());
        let with_table = r#"schema_version = 1

[holdouts]
store = "git+ssh://git@git.example.org/holdouts.git"
ref = "main"

[holdouts.amont.json-escaping]
path = "amont/json-escaping.rs"
overlay = "crates/amont/tests/holdout_json_escaping.rs"
config = "amont/nextest.toml"
command = { argv = ["cargo", "nextest", "run", "-p", "amont"], junit = "target/nextest/default/junit.xml" }
"#;
        let machine = MachineSettings::from_toml_str(with_table).expect("parses");
        let declared = machine
            .holdouts
            .declaration("amont", "json-escaping")
            .expect("declared");
        assert_eq!(
            declared.overlay,
            "crates/amont/tests/holdout_json_escaping.rs"
        );
        assert_eq!(declared.config.as_deref(), Some("amont/nextest.toml"));
        assert_eq!(machine.holdouts.git_ref, "main");
        let written = toml::to_string(&machine).expect("writes back");
        assert_eq!(
            MachineSettings::from_toml_str(&written).expect("reads back"),
            machine
        );
    }

    const MACHINE_AND_OFF: &str = r#"schema_version = 1

[holdouts]
store = "s"

[holdouts.r.mine]
path = "r/mine.sh"
overlay = "o.sh"
command = { argv = ["sh", "o.sh"], junit = "j.xml" }

[holdouts.r.theirs]
enabled = false
"#;

    fn store_decl(overlay: &str) -> HoldoutDecl {
        HoldoutDecl {
            path: "r/x/check.sh".into(),
            overlay: overlay.into(),
            command: CommandSpec {
                name: None,
                argv: vec!["sh".into(), overlay.into()],
                timeout_seconds: DEFAULT_HOLDOUT_TIMEOUT_SECONDS,
                junit: Some("j.xml".into()),
                reuse: None,
                weight: None,
                retry: None,
                env: BTreeMap::new(),
            },
            config: None,
            inputs: Vec::new(),
            attach: None,
        }
    }

    #[test]
    fn a_machine_holdout_without_a_timeout_gets_twelve_hundred_seconds() {
        let machine = MachineSettings::from_toml_str(MACHINE_AND_OFF).expect("parses");
        let mine = machine.holdouts.declaration("r", "mine").expect("declared");
        assert_eq!(mine.command.timeout_seconds, 1200);
        let explicit = MACHINE_AND_OFF.replace(
            "junit = \"j.xml\"",
            "junit = \"j.xml\", timeout_seconds = 9",
        );
        let machine = MachineSettings::from_toml_str(&explicit).expect("parses");
        assert_eq!(
            machine
                .holdouts
                .declaration("r", "mine")
                .expect("declared")
                .command
                .timeout_seconds,
            9
        );
    }

    #[test]
    fn an_enabled_false_table_is_an_override_not_a_declaration() {
        let machine = MachineSettings::from_toml_str(MACHINE_AND_OFF).expect("parses");
        assert!(machine.holdouts.declaration("r", "theirs").is_none());
        assert!(machine.holdouts.disabled["r"].contains("theirs"));
        let written = toml::to_string(&machine).expect("writes back");
        assert_eq!(
            MachineSettings::from_toml_str(&written).expect("reads back"),
            machine
        );
        for bad in [
            "[holdouts.r.x]\nenabled = true\n",
            "[holdouts.r.x]\nenabled = false\npath = \"p\"\n",
        ] {
            MachineSettings::from_toml_str(&format!(
                "schema_version = 1\n[holdouts]\nstore = \"s\"\n{bad}"
            ))
            .unwrap_err();
        }
    }

    #[test]
    fn a_machine_table_replaces_the_store_declaration_and_enabled_false_removes_it() {
        let machine = MachineSettings::from_toml_str(MACHINE_AND_OFF).expect("parses");
        let discovered = BTreeMap::from([
            ("mine".to_string(), store_decl("from-store.sh")),
            ("theirs".to_string(), store_decl("theirs.sh")),
            ("only".to_string(), store_decl("only.sh")),
        ]);
        let effective = machine.holdouts.with_discovered("r", discovered);
        assert_eq!(
            effective.declaration("r", "mine").expect("kept").overlay,
            "o.sh",
            "the machine table wins"
        );
        assert!(effective.declaration("r", "theirs").is_none(), "turned off");
        assert_eq!(
            effective.declaration("r", "only").expect("added").overlay,
            "only.sh"
        );
    }

    #[test]
    fn a_holdout_declaration_refuses_an_unknown_key() {
        let text = r#"schema_version = 1

[holdouts]
store = "s"

[holdouts.amont.x]
path = "p"
overlay = "o"
secret = "no"
command = { argv = ["true"], junit = "j.xml" }
"#;
        MachineSettings::from_toml_str(text).unwrap_err();
    }

    fn holdout_with_attach(attach: &str) -> Result<MachineSettings, PolicyError> {
        MachineSettings::from_toml_str(&format!(
            "schema_version = 1\n[holdouts]\nstore = \"s\"\n[holdouts.r.x]\npath = \"p\"\n\
             overlay = \"o\"\ncommand = {{ argv = [\"true\"], junit = \"j.xml\" }}\n\
             [holdouts.r.x.attach]\n{attach}"
        ))
    }

    #[test]
    fn a_holdout_attach_is_read_and_a_bad_one_names_its_key_path_and_the_types() {
        let attach = holdout_with_attach("task_types = [\"feature\"]\npaths = [\"src/**\"]\n")
            .expect("parses")
            .holdouts
            .declaration("r", "x")
            .expect("declared")
            .attach
            .clone()
            .expect("attach");
        assert_eq!(attach.paths, ["src/**"]);
        for bad in [
            "task_types = [\"bogus\"]\npaths = [\"a\"]\n",
            "task_types = [\"unclassified\"]\npaths = [\"a\"]\n",
        ] {
            let message = holdout_with_attach(bad).unwrap_err().to_string();
            assert!(
                message.contains("[holdouts.r.x].attach.task_types"),
                "{message}"
            );
            assert!(message.contains("review-fix"), "{message}");
            assert!(message.contains("mechanical"), "{message}");
        }
        for empty in [
            "task_types = []\npaths = [\"a\"]\n",
            "task_types = [\"ui\"]\npaths = []\n",
        ] {
            let message = holdout_with_attach(empty).unwrap_err().to_string();
            assert!(message.contains("must not be empty"), "{message}");
        }
    }

    #[test]
    fn a_holdout_declaration_reads_inputs_and_defaults_them_to_none() {
        let text = |inputs: &str| {
            format!(
                "schema_version = 1\n[holdouts]\nstore = \"s\"\n[holdouts.r.x]\npath = \"p\"\n\
                 overlay = \"o\"\n{inputs}command = {{ argv = [\"true\"], junit = \"j.xml\" }}\n"
            )
        };
        let declared = |inputs: &str| {
            MachineSettings::from_toml_str(&text(inputs))
                .expect("parses")
                .holdouts
                .declaration("r", "x")
                .expect("declared")
                .inputs
                .clone()
        };
        assert!(declared("").is_empty());
        assert_eq!(declared("inputs = [\"Cargo.toml\"]\n"), ["Cargo.toml"]);
    }
}
