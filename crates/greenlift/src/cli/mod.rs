// holds-until: 2027-01-06 — clap's single Command tree and its dispatch grow with each subcommand; splitting them is its own refactor, not this flag's
//! The binary's module tree. Not part of the library.

pub(crate) mod coordinator;
pub(crate) mod counter;
pub(crate) mod ctx;
pub(crate) mod decide;
pub(crate) mod decision_proof;
pub(crate) mod decision_record;
use self::decision_record::error_object_under_json;
pub(crate) mod doctor;
pub(crate) mod event_runs;
pub(crate) mod evidence;
pub(crate) mod feedback;
pub(crate) mod find_session;
pub(crate) mod host_slots;
pub(crate) mod install;
pub(crate) mod learn;
pub(crate) mod native;
#[deny(clippy::print_stderr)]
pub(crate) mod orchestrator;
pub(crate) mod outcome;
pub(crate) mod plan;
pub(crate) mod programme;
pub(crate) mod protocol;
pub(crate) mod recipe;
pub(crate) mod replay;
pub(crate) mod report;
pub(crate) mod resume;
pub(crate) mod run;
pub(crate) mod salvage;
pub(crate) mod slots;
pub(crate) mod status;
pub(crate) mod stdout;
pub(crate) mod trust;
pub(crate) mod wait;

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use self::coordinator::{coordinator_command, quiet_command};
use self::decide::{decide_command, DecideRequest};
use self::doctor::{
    doctor_command, doctor_effort_template_command, hook_command, hook_respond_command,
    init_command, init_detect_command,
};
use self::evidence::evidence_attach_command;
use self::feedback::{feedback_command, FeedbackRequest};
use self::install::{install_targets, uninstall_targets, InstallArgs, Targets};
use self::learn::{
    dataset_build_command, evaluate_command, export_classifier_command, export_tasks_command,
    import_task_types_command, judge_trial_command, learn_cycle_command, learn_last_command,
    promote_command, rollback_command, seed_command, train_command, SeedOutput,
};
use self::native::native_command;
use self::outcome::{exit_code, CliError, CliOutcome};
use self::plan::{plan_command, PlanFormat};
use self::programme::{
    bump_command as programme_bump_command, bumps_command as programme_bumps_command,
    capacity_command as programme_capacity_command, check_command as programme_check_command,
    claim_command as programme_claim_command, close_pane_command as programme_close_pane_command,
    drive_command as programme_drive_command, file_inbox_command as programme_file_inbox_command,
    follow_command as programme_follow_command,
    follow_resumed_command as programme_follow_resumed_command,
    frontier_command as programme_frontier_command, graph_command as programme_graph_command,
    holders_command as programme_holders_command, ids_command as programme_ids_command,
    launch_command as programme_launch_command, launches_command as programme_launches_command,
    list_command as programme_list_command, merge_map_command as programme_merge_map_command,
    new_ticket_command as programme_new_ticket_command, next_command as programme_next_command,
    next_id_command as programme_next_id_command, notify_command as programme_notify_command,
    reap_command as programme_reap_command, rearm_command as programme_rearm_command,
    reclaim_command as programme_reclaim_command, relaunch_command as programme_relaunch_command,
    release_command as programme_release_command,
    rename_ticket_command as programme_rename_ticket_command,
    replay_command as programme_replay_command,
    repos_clone_command as programme_repos_clone_command, repos_command as programme_repos_command,
    session_command as programme_session_command, show_command as programme_show_command,
    stranded_command as programme_stranded_command, tick_command as programme_tick_command,
    unbump_command as programme_unbump_command, wait_command as programme_wait_command,
    waits_refresh_command as programme_waits_refresh_command,
    watch_command as programme_watch_command, AskedFor, BumpArgs as ProgrammeBumpArgs,
    Caller as ProgrammeNotifyCaller, Claimants as ProgrammeClaimants, ClusterPool,
    DriveArgs as ProgrammeDriveArgs, Fetch, FileInboxArgs as ProgrammeFileInboxArgs, Format,
    GraphArgs as ProgrammeGraphArgs, IdsArgs as ProgrammeIdsArgs,
    LaunchArgs as ProgrammeLaunchArgs, LaunchesArgs as ProgrammeLaunchesArgs, Listing,
    MergeMapArgs, NewTicketArgs as ProgrammeNewTicketArgs, NotifyArgs as ProgrammeNotifyArgs,
    ReapArgs as ProgrammeReapArgs, RearmArgs as ProgrammeRearmArgs,
    ReclaimArgs as ProgrammeReclaimArgs, RefreshTarget, RelaunchArgs as ProgrammeRelaunchArgs,
    RenameTicketArgs as ProgrammeRenameTicketArgs, ReplayArgs as ProgrammeReplayArgs,
    RunMode as ProgrammeRunMode, Runs as ProgrammeRuns, StrandedArgs as ProgrammeStrandedArgs,
    TickArgs as ProgrammeTickArgs, WatchArgs as ProgrammeWatchArgs,
};
use self::protocol::{announce_unstarted, open_protocol};
use self::recipe::{
    recipe_diff_command, recipe_evaluate_command, recipe_list_command, recipe_promote_command,
    recipe_rollback_command, recipe_show_command, AmendMode,
};
use self::replay::replay_command;
use self::report::{report_command, report_runs_command, usage_import_command};
use self::resume::{
    prune_runs_command, resume_command, resume_logged, retire_all_command, AutoPruneChoice, Prune,
    Retire, WorkerStopped,
};
use self::run::{run_command, RunSource};
use self::status::{explain_command, status_command};
use self::trust::trust_command;

use greenlift::runner::{Reason, State};

#[derive(Parser)]
#[command(
    name = "greenlift",
    version,
    about = "Coding-agent execution companion: routing, context, verification, accounting"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Diagnose environment, integrations, coordinator, ledger and registry health
    Doctor {
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Print the machine.toml block that states the effort facts
        /// `doctor` reports unknown: the CLI-accepted list pre-filled from
        /// `--help`, the model-support and order lines left for you to
        /// confirm.
        #[arg(
            long = "effort-template",
            conflicts_with_all = ["json"]
        )]
        effort_template: bool,
    },
    /// Create a greenlift.toml policy for this repository
    Init {
        /// Propose a policy from the repository's own files (Makefile
        /// targets, manifests, lockfiles) instead of writing the
        /// template. Only reads text; runs nothing.
        #[arg(long = "detect")]
        detect: bool,
        /// Print the proposal as JSON: `{"proposal": {...}}`, or
        /// `{"proposal": null}` when nothing was detected.
        #[arg(long = "json", requires = "detect")]
        json: bool,
        /// Write the proposal to greenlift.toml. Never overwrites.
        #[arg(long = "write", requires = "detect")]
        write: bool,
        /// Use this command instead of the detected ones: split on
        /// whitespace and quotes, and refused if it holds a shell
        /// operator.
        #[arg(long = "command", value_name = "TEXT", requires = "detect")]
        command: Option<String>,
    },
    /// Watch the runs that amont and amont-agent keep quiet (entry:
    /// amont docs/quiet-runs.md)
    Quiet {
        #[command(subcommand)]
        cmd: QuietCommand,
    },
    /// Show what a trust grant for this repository's policy would let
    /// greenlift run, or record one in machine.toml (SPEC §5)
    Trust {
        #[command(subcommand)]
        cmd: TrustCommand,
    },
    /// Preflight a task contract: validate, resolve base, explain the
    /// route without launching a model (SPEC §3)
    Plan {
        /// Path to the task contract
        #[arg(long = "task")]
        task: PathBuf,
        /// Revise an existing task: this run's cost joins its total
        /// rather than starting a new one. Refused if the contract
        /// declares a different task, or if this id names no task on
        /// record.
        #[arg(long = "revise")]
        revise: Option<String>,
        /// Print the decision as one JSON object, the route with its rung
        #[arg(long)]
        json: bool,
    },
    /// Validate the contract and start an execution (SPEC §3)
    Run {
        /// Path to the task contract
        #[arg(long = "task", required_unless_present = "intent")]
        task: Option<PathBuf>,
        /// Run a successor intent a `decide revise` recorded: claims it
        /// atomically (`pending -> claimed`) and runs its contract as a
        /// revision of the decided run's task. A second claim of an intent
        /// that is already running is refused `intent_already_claimed`,
        /// naming the run that holds it
        #[arg(long = "intent", conflicts_with_all = ["task", "revise"])]
        intent: Option<String>,
        /// Revise an existing task: this run's cost joins its total
        /// rather than starting a new one. Refused if the contract
        /// declares a different task, or if this id names no task on
        /// record.
        #[arg(long = "revise")]
        revise: Option<String>,
        /// Keep stdout for protocol lines (one JSON object per line, each
        /// with a `greenlift` key) and send everything else to stderr
        /// (SPEC §29). Not supported on Windows yet. A run starts only from
        /// Claude Code with the greenlift plugin, which passes this
        #[arg(long)]
        protocol: bool,
        /// Where the run works: `auto` (default: edit a linked worktree in
        /// place, otherwise fork it with copy-on-write dependencies),
        /// `fork`, `in-place` (refused outside a linked worktree) or
        /// `isolated` (a fresh worktree and every setup step, as before).
        /// `GREENLIFT_WORKSPACE` sets the same; `CI` forces `isolated`
        #[arg(long)]
        workspace: Option<String>,
    },
    /// What the greenlift plugin calls: short processes that tell the
    /// coordinator what its agents did (SPEC §23)
    Native {
        #[command(subcommand)]
        cmd: NativeCommand,
    },
    /// Find sessions by name, ended ones included
    ///
    /// The state files keep each session's name after Claude Code's registry
    /// file is gone (fleet-orchestrator t54). One tab-separated line per
    /// match: name, session id, state, and an RFC 3339 UTC time for an ended
    /// one; a live session before an ended one, then the newest. `--json`
    /// prints one object per line. Exit 10 when no state file carries the
    /// name (a session that ended before names were recorded is not found),
    /// with stdout empty. A name longer than 500 bytes is matched on its
    /// first 500
    FindSession {
        /// The session's name, for example `follow-ups/held`; after `--` when
        /// it starts with a dash
        name: String,
        /// One JSON object per match: `name`, `id`, `state`, `ended_at`
        #[arg(long)]
        json: bool,
    },
    /// Show recent runs, or one run's current state
    Status { run_id: Option<String> },
    /// Explain one run: route reasons, transitions, costs, decisions
    Explain { run_id: String },
    /// Wait for something greenlift owns, under the shared wait contract
    /// (ADR-0114): ends by itself at its cap and prints the command to run
    /// again
    Wait {
        #[command(subcommand)]
        cmd: WaitCommand,
    },
    /// Reconcile interrupted state; never blindly repeats the last
    /// command (SPEC §3). With --retire, also retire the worktree of a
    /// terminal run (SPEC §8): everything tracked that no candidate holds
    /// is named and exported, then the directory goes
    Resume {
        /// The run to reconcile; omitted with --retire, every terminal
        /// run that still holds a worktree is retired
        #[arg(required_unless_present_any = ["retire", "prune_runs"])]
        run_id: Option<String>,
        /// List the `runs/<run>/` directories untouched for at least this
        /// many days (30 when no value is given) whose run has ended,
        /// waits on nobody and has its receipt in the ledger, with the
        /// evidence rows deleting each would leave dangling. A preview:
        /// nothing is deleted without --write, which also removes the
        /// empty verify directories of ended runs
        #[arg(
            long,
            value_name = "DAYS",
            num_args = 0..=1,
            default_missing_value = "30",
            conflicts_with_all = ["run_id", "retire", "log"]
        )]
        prune_runs: Option<u64>,
        /// With --prune-runs: delete what the preview lists as prunable
        #[arg(long, requires = "prune_runs")]
        write: bool,
        /// Retire the worktree(s) of terminal run(s) whose dispatches
        /// are provably dead. With --all (or no run), also prunes ended
        /// runs untouched for 30 days, at most once a day
        /// (`GREENLIFT_AUTO_PRUNE_DAYS` sets the age, 0 turns it off)
        #[arg(long)]
        retire: bool,
        /// With --retire and no run: do not prune old runs this time
        #[arg(
            long,
            requires = "retire",
            conflicts_with_all = ["run_id", "prune_runs"]
        )]
        no_prune: bool,
        /// With --retire and a run: vouch that the worker an in-place run
        /// lost (`inplace_worker_may_run`) has stopped, after closing its
        /// Claude Code session. The only way to free a tree whose lost
        /// worker has no agent id, and the way out when no stop was seen
        #[arg(long, requires_all = ["retire", "run_id"])]
        worker_stopped: bool,
        /// Every run rather than one: the default when no run is named
        #[arg(long, requires = "retire", conflicts_with = "run_id")]
        all: bool,
        /// Append this command's output to a file instead of the terminal;
        /// for a detached sweep that has no terminal
        #[arg(long)]
        log: Option<PathBuf>,
    },
    /// Cost and outcome reporting since a date (SPEC §11)
    #[command(args_conflicts_with_subcommands = true)]
    Report {
        /// Inclusive lower bound, e.g. 2026-09-01
        #[arg(long)]
        since: Option<String>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Group the window's tasks into cohorts over one dimension, so
        /// cost, acceptance, escalation and correction figures compare
        /// like task classes rather than blending every task together.
        /// `task-type` groups by the task's type (what kind of work it
        /// is); it is not `task-class`, which is the verification profile
        #[arg(long, value_enum)]
        by: Option<greenlift_report::report::Dimension>,
        /// Skip importing orchestration usage before rendering: the
        /// figure printed is whatever a previous `greenlift usage import`
        /// already put in the ledger, not a fresh pass over transcripts
        #[arg(long = "no-import")]
        no_import: bool,
        #[command(subcommand)]
        cmd: Option<ReportCommand>,
    },
    /// The shared day counter beside this node's ledger, the spend the
    /// coordinator dropped and the settles still waiting, per UTC day: the
    /// 5% check of `docs/shared-state.md` as one run. Reads only; exit 0
    /// whenever it read, a `short` day included
    Counter {
        /// How many UTC days to show, today included (1 to 31)
        #[arg(long, default_value_t = 7)]
        days: u32,
        /// Machine-readable output: one object; a failure is
        /// `{"error","exit"}`
        #[arg(long)]
        json: bool,
    },
    /// The orchestrating Claude Code session's own usage (SPEC §11)
    Usage {
        #[command(subcommand)]
        cmd: UsageCommand,
    },
    /// Owned-dataset and learned-routing operations (SPEC §17)
    Dataset {
        #[command(subcommand)]
        cmd: DatasetCommand,
    },
    /// Inspect, evaluate, promote and roll back recipe revisions (SPEC
    /// §25-27). Only `promote --write` and `rollback --write` change a
    /// file, by appending to greenlift.toml; nothing here grants trust
    Recipe {
        #[command(subcommand)]
        cmd: RecipeCommand,
    },
    /// Fit feature transforms and predictors on an owned dataset
    Train,
    /// Compare a candidate artifact with deterministic baselines on
    /// held-out data
    Evaluate {
        /// Artifact ID to evaluate
        #[arg(long = "artifact")]
        artifact: String,
    },
    /// Atomically activate an evaluated artifact; the previous artifact
    /// stays available for rollback (SPEC §17)
    Promote { artifact_id: String },
    /// The learning loop: a cycle that builds, trains, evaluates and (inside
    /// the `[learning]` envelope) promotes; and its last result (SPEC §17)
    Learn {
        #[command(subcommand)]
        cmd: LearnCommand,
    },
    /// The session router's data for training a local classifier
    /// (SPEC §30, greenlift ADR-0002)
    Router {
        #[command(subcommand)]
        cmd: RouterCommand,
    },
    /// Return to the previous task artifact; the person's own rollback,
    /// recorded as a learning cycle row with source `person` (SPEC §17)
    Rollback {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Record a final outcome for an accepted candidate (SPEC §20)
    Feedback {
        /// The run whose accepted candidate this is about; omit with
        /// `--task` to name the task's accepted run instead
        #[arg(required_unless_present = "task", conflicts_with = "task")]
        run_id: Option<String>,
        /// The task whose accepted run this is about, instead of naming
        /// the run directly
        #[arg(long = "task")]
        task: Option<String>,
        /// What actually happened to the accepted change
        #[arg(long = "outcome")]
        outcome: FeedbackOutcome,
        /// The candidate this feedback is about; verified against the
        /// run's receipt, and refused on a mismatch
        #[arg(long = "candidate")]
        candidate: Option<String>,
        /// How large the correction was; required for `corrected`,
        /// refused for every other outcome
        #[arg(long = "magnitude")]
        magnitude: Option<f64>,
        /// Evidence references (paths, URLs, run ids) supporting this
        /// feedback
        #[arg(long = "evidence")]
        evidence: Vec<String>,
        /// Who is recording this feedback: `orchestrator`, `person` or
        /// `person-via-orchestrator` (the same three as `decide`)
        #[arg(long = "actor")]
        actor: String,
        /// Free-form context for this outcome
        #[arg(long = "note")]
        note: Option<String>,
        /// Print one JSON object: `{run, task, outcome, actor, source}`, or
        /// `{error, exit}` on a refusal
        #[arg(long)]
        json: bool,
        /// Read `{"session", "nonce"}` from stdin: the plugin's proof that
        /// its feedback tool made this call (ADR-0004). A live nonce stores
        /// the outcome's `source` as `orchestrator`; any other, as `cli`
        #[arg(long = "proof-stdin")]
        proof_stdin: bool,
    },
    /// Install the Claude Code integration; preview-first, --write applies
    /// (SPEC §3). User-level installation is explicit, not the default.
    Install {
        /// Install the greenlift Claude Code plugin (the run tools, the pane, the `/greenlift` skill and the agents it dispatches) and the advisory agents and skills
        #[arg(long = "claude")]
        claude: bool,
        /// Install the programme-map merge driver in this clone's git config
        /// and its line in the work tree's .gitattributes; preview-first
        #[arg(long)]
        git: bool,
        /// Install the launchd job (macOS) that runs `greenlift programme
        /// watch --all --end-dead --resume` every 60 s: it frees dead ticket
        /// sessions' claims and resumes a dead driver
        #[arg(long)]
        watcher: bool,
        /// Also wire the live hook into settings.json (SPEC §23);
        /// requires --claude. settings.json is a file a person
        /// maintains by hand, so this is a separate, explicit ask.
        #[arg(long = "hooks", requires = "claude")]
        hooks: bool,
        /// Apply the reviewed changes instead of previewing
        #[arg(long)]
        write: bool,
        /// Install at the user level (~/.claude) instead of this project
        #[arg(long)]
        user: bool,
    },
    /// Remove only owned, unchanged artifacts (SPEC §3).
    Uninstall {
        /// Remove the greenlift Claude Code plugin and the advisory agents and skills
        #[arg(long = "claude")]
        claude: bool,
        /// Unload and remove the watcher's launchd job
        #[arg(long)]
        watcher: bool,
        /// Also remove greenlift's own commands from settings.json;
        /// requires --claude
        #[arg(long = "hooks", requires = "claude")]
        hooks: bool,
        /// Apply the removal instead of previewing
        #[arg(long)]
        write: bool,
        /// Remove from the user level (~/.claude) instead of this project
        #[arg(long)]
        user: bool,
    },
    /// Coordinator operations (SPEC §23): status, cancellation, stop.
    /// The daemon starts lazily on the first managed dispatch.
    Coordinator {
        #[command(subcommand)]
        cmd: CoordinatorCommand,
    },
    /// Answer a run waiting on a person: who decided what and when, so
    /// `needs_review`/`needs_decision`/`interrupted` stop being a dead end
    Decide {
        run_id: String,
        /// What the person decided
        #[arg(long = "answer")]
        answer: DecideAnswer,
        /// Who is deciding: `orchestrator` (the Claude Code session on its
        /// own authority), `person` (the person, typing in their own
        /// terminal) or `person-via-orchestrator` (the person said it, the
        /// orchestrator typed it; needs `--person-quote`)
        #[arg(long = "actor")]
        actor: String,
        /// The person's own words; required by, and only meaningful with,
        /// `--actor person-via-orchestrator`
        #[arg(long = "person-quote")]
        person_quote: Option<String>,
        /// Print one JSON object: `{run, resolution, actor, from_state,
        /// to_state, advice}`, or `{error, exit}` on a refusal
        #[arg(long)]
        json: bool,
        /// Read `{"session", "nonce"}` from stdin: the plugin's proof that
        /// its decide tool made this call (ADR-0004). A live nonce records
        /// the answer `recorded_via = plugin`; any other, `cli`
        #[arg(long = "proof-stdin")]
        proof_stdin: bool,
        /// Free-form context for the decision
        #[arg(long = "note")]
        note: Option<String>,
        /// The run that carries a revision this decision led to, if any
        #[arg(long = "successor")]
        successor: Option<String>,
        /// The acceptance criterion this answer signs off, when the
        /// contract names one whose evidence is a human sign-off
        #[arg(long = "criterion")]
        criterion: Option<String>,
        /// The candidate a person finished and merged; required by, and
        /// only meaningful with, `--answer salvaged`
        #[arg(long = "candidate")]
        candidate: Option<String>,
        /// With `--answer revise` on a `scope_exceeded` decision: record a
        /// successor intent for a `kind: verify` of this run's candidate
        /// whose write scope adds exactly the out-of-scope paths. The
        /// plugin launches it; `--json` returns `{successor_intent}`
        #[arg(
            long = "widen-scope",
            conflicts_with = "successor_contract",
            conflicts_with = "successor"
        )]
        widen_scope: bool,
        /// With `--answer revise`: record a successor intent for the task
        /// contract in this file. The plugin launches it
        #[arg(long = "successor-contract", conflicts_with = "successor")]
        successor_contract: Option<PathBuf>,
        /// With `--answer revise` on a `resource_exhausted` decision: record
        /// a successor intent for a `kind: verify` rerun of this same
        /// candidate, once the machine has room. The plugin launches it;
        /// `--json` returns `{successor_intent}`
        #[arg(
            long = "rerun-verify",
            conflicts_with = "successor_contract",
            conflicts_with = "widen_scope",
            conflicts_with = "successor"
        )]
        rerun_verify: bool,
    },
    /// Evidence operations (SPEC §12, §18)
    Evidence {
        #[command(subcommand)]
        cmd: EvidenceCommand,
    },
    /// Read-only queries over programme maps (SPEC §31): which decision
    /// tickets are ready, what a programme holds, whether its files agree
    Programme {
        #[command(subcommand)]
        cmd: ProgrammeCommand,
    },
    /// The host slot holders and the queue behind them, one block per pool
    ///
    /// On a terminal it runs a full-screen viewer that refreshes every
    /// second: ? lists the keys, q quits and Ctrl-C exits 130. With `--once`,
    /// or when stdin or stdout is not a terminal, it prints one plain frame
    /// and exits. It never waits for the admission lock (it takes it briefly
    /// when free), takes no slot and writes no slot state.
    /// `--width` and `--height` apply to that frame only (on a terminal they
    /// need `--once`), else `COLUMNS` and `LINES`, else the terminal's size,
    /// else 80x24. Below 40x8 the frame says the terminal is too small.
    /// `--ascii` (or `GREENLIFT_GRAPH_ASCII=1`) draws ASCII glyphs; so does a
    /// locale that is not UTF-8 or `TERM=dumb`. `NO_COLOR` is the only
    /// colour switch, as for `programme graph`; here it also turns off bold
    /// and dim.
    Slots {
        /// Print one frame and exit (also what a non-terminal gets)
        #[arg(long)]
        once: bool,
        /// Draw with ASCII glyphs
        #[arg(long)]
        ascii: bool,
        /// Frame width in columns
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        width: Option<u16>,
        /// Frame height in lines
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        height: Option<u16>,
    },
    /// Move this machine from relais's names to greenlift's, once: the
    /// config and state directories (a symlink left at each old path), every
    /// checkout's `refs/relais/*`, a stale socket, relais's launchd job,
    /// greenbelay's ticket-owner records and the `denyAgents` globs in the
    /// global git config.
    /// Refuses, moving nothing, while relais may still be at work; each step
    /// is journalled, so a stopped run is finished by the next one.
    /// Exit 0 done or nothing to move, 1 a step failed, 2 an unknown step,
    /// 3 refused or locked
    Migrate {
        /// Print the steps (stdout) and refusals (stderr); move nothing
        #[arg(long)]
        dry_run: bool,
        /// Undo every recorded step, newest first, or only the named ones
        /// (`config-dir`, `state-dir`, `socket`, `refs:<path>`, `launchd`,
        /// `owner-records:<dir>`, `deny-agents:<file>`)
        #[arg(long, num_args = 0.., value_name = "STEP")]
        revert: Option<Vec<String>>,
        /// A checkout whose `refs/relais/*` move too, beside those the
        /// ledger's runs name (repeatable)
        #[arg(long = "repo", value_name = "PATH", conflicts_with = "revert")]
        repos: Vec<std::path::PathBuf>,
    },
    /// The orchestrator's kill switch (ticket t23): `stop` halts every
    /// tick-driven session start and resume, `start` lifts it. Running
    /// sessions and their claims are left alone. The daily spend ceiling
    /// trips the same switch.
    Orchestrator {
        #[command(subcommand)]
        cmd: orchestrator::OrchestratorCommand,
    },
    /// Read one Claude Code hook payload on stdin and answer it (SPEC
    /// §23): silence, or a refusal a person can act on. With `--probe
    /// --record <dir>`, record the payload verbatim instead and decide
    /// nothing — the mode that captures payloads as fixtures, not something
    /// a person runs directly.
    Hook {
        /// Record-only mode: requires `--record`.
        #[arg(long)]
        probe: bool,
        /// Where `--probe` writes the payload
        #[arg(long = "record")]
        record: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum ReposAction {
    /// Clone a repository back to where it was. Exit 0 when it is there
    /// after, 1 when it could not be cloned, 2 when it is not on the list
    Clone {
        /// Its name on the list
        name: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum WaitsCommand {
    /// Ask GitHub, through `gh`, about every condition of the open tickets
    /// that is not met, and cache each answer
    ///
    /// Stdout is one `<condition>`, a tab, `met`, `unmet` or `unknown`, a tab
    /// and the latest release, per condition (`--json`: an array of
    /// `{condition, state, latest, reason, checked_unix}`). Exit 0: every
    /// condition got an answer, or none waits; 1: one is unknown, an entry is
    /// malformed, or a map or the cache could not be read or written; 130,
    /// 143 or 129 when SIGINT, SIGTERM or SIGHUP stopped it (the answers
    /// already received are kept).
    Refresh {
        /// The programme directory, docs/programmes/<slug>
        #[arg(required_unless_present = "all")]
        dir: Option<PathBuf>,
        /// Every map under the programme root
        #[arg(long, conflicts_with = "dir")]
        all: bool,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
        /// Print the answers as a JSON array
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum ProgrammeCommand {
    /// Every programme map under a root, with its destination and counts
    List {
        /// Directory holding the repositories (default: the parent of the
        /// current repository's main checkout, through the git common dir, else
        /// the current directory)
        #[arg(long)]
        root: Option<PathBuf>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
    },
    /// Git merge driver for programme maps
    ///
    /// `greenlift programme merge-map <O> <A> <B> <P> [<L> <S> <X> <Y>]`, as git
    /// passes `%O %A %B %P %L %S %X %Y`. Runs git's text merge first and
    /// keeps a clean result that passes the map checks; otherwise merges
    /// `## Decisions so far` and `## Handoff` entry by entry, or refuses
    /// with conflict markers written to `<A>`. Exit codes: 0 merged (`<A>`
    /// holds the result); 1 refused (`<A>` holds the markers, one reason per
    /// stderr line); 70 an internal error, with `<A>` untouched. Any other exit
    /// means the driver failed: the configured git command then runs git's
    /// text merge.
    MergeMap {
        /// Common ancestor (`%O`)
        #[arg(value_name = "O")]
        base: PathBuf,
        /// Current version, rewritten with the result (`%A`)
        #[arg(value_name = "A")]
        ours: PathBuf,
        /// Other branch's version (`%B`)
        #[arg(value_name = "B")]
        theirs: PathBuf,
        /// Path of the merged file in the repository (`%P`)
        #[arg(value_name = "P")]
        path: String,
        /// Conflict marker size (`%L`)
        #[arg(value_name = "L")]
        marker_size: Option<usize>,
        /// Label of the ancestor (`%S`)
        #[arg(value_name = "S", allow_hyphen_values = true)]
        base_label: Option<String>,
        /// Label of the current version (`%X`)
        #[arg(value_name = "X", allow_hyphen_values = true)]
        ours_label: Option<String>,
        /// Label of the other version (`%Y`)
        #[arg(value_name = "Y", allow_hyphen_values = true)]
        theirs_label: Option<String>,
    },
    /// The next free ticket id of a map directory
    ///
    /// Fetches origin, then prints `<id>` on stdout: one more than the
    /// highest ticket id among the files on `origin/<default>` and the ticket
    /// files open pull requests add under `--dir`, keeping the prefix and the
    /// zero-padding width. Exit codes: 0 the id is printed; 2 `--dir` is
    /// missing or unreadable, or holds no ticket id to infer a prefix from;
    /// 3 `gh` or the fetch cannot answer (nothing on stdout; stderr says
    /// `next-id: gh cannot list PRs (<reason>); run gh auth status, then
    /// retry`).
    NextId {
        /// The map directory, e.g. docs/programmes/follow-ups
        #[arg(long)]
        dir: PathBuf,
    },
    /// Queue a ticket to start first at the next free slot (f205)
    ///
    /// `<repo>:<slug>/<id>` names the ticket. The queue is local to this
    /// node; the tick's drive starts a bumped ticket ahead of every other
    /// ready ticket, approved maps included, but never over the host cap,
    /// the worktree budget or the disk floor. It stays queued until a launch
    /// made after it has worked (see `bumps`). The bump is journalled in
    /// `events.jsonl` with who and why. A repeat bump keeps its place.
    /// Data on stdout, warnings and refusals on stderr. Exit 0 queued or
    /// already queued, 1 an unknown, closed or out-of-scope ticket or an
    /// unreadable map, 2 a malformed key or a missing, blank or over-1-KiB
    /// `--why`.
    Bump {
        /// The ticket, as `<repo>:<slug>/<id>`
        ticket: String,
        /// Why it goes first (required)
        #[arg(long)]
        why: Option<String>,
        /// Who bumps (default: `agent:<session id>` inside a session, else
        /// `person`)
        #[arg(long)]
        by: Option<String>,
        /// The directory holding the repositories (default: the parent of
        /// the current repository's main checkout)
        #[arg(long)]
        root: Option<PathBuf>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Take a ticket off the bump queue (f205)
    ///
    /// Exit 0 removed, 1 when the ticket is not queued, 2 on a malformed key.
    Unbump {
        /// The ticket, as `<repo>:<slug>/<id>`
        ticket: String,
        /// Why (default: `unbumped`)
        #[arg(long)]
        why: Option<String>,
        /// Who (as for `bump`)
        #[arg(long)]
        by: Option<String>,
    },
    /// The bump queue, oldest first: position, ticket, who, age, state, why
    ///
    /// State is one of ready, blocked, waiting, in-flight, held, closed, gone,
    /// unknown or map-not-eligible. in-flight: a session or a branch works it;
    /// held: its handoff holds it, or it waits for a review. A launch leaves
    /// the entry queued. It leaves the queue once a launch made after the
    /// bump has worked: a DONE or HELD report, a session alive 5 minutes with
    /// an exit status, or a cluster launch that started an actor. A launch
    /// that did none of these is restarted at most twice before being judged
    /// as usual. `unbump` takes it off too, as does a closed or out-of-scope
    /// ticket with no session. `no bumps queued` when empty. Under a ready row, a
    /// `  waits:` line says why the drive has not started it, cut to 80
    /// columns. In JSON each row has `waits`: null, or `reason`, `detail`,
    /// `since_ms` and `judged_ms`. `reason` is what the last pass found:
    /// worktree_budget, host_full, load_high, start_failed, map_failed,
    /// main_red, event_runs, drift, scope, starts_busy, capacity_unread,
    /// disk_low, interrupted or other. Read now instead, with both times null:
    /// stopped, paused and due_later, which win over what a pass found, and
    /// unjudged, when no pass gave a reason in the last 10 minutes. Scripts
    /// read `--json`.
    Bumps {
        /// The directory holding the repositories (default: the parent of
        /// the current repository's main checkout)
        #[arg(long)]
        root: Option<PathBuf>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Open tickets whose blockers are closed and that no `prog/<slug>/<id>`
    /// branch works, one per line: id, type/mode, repos, name
    ///
    /// Tickets with a `due` date come first, soonest first, their name
    /// prefixed `[due YYYY-MM-DD]` or `[overdue YYYY-MM-DD]`.
    Frontier {
        /// The programme directory, docs/programmes/<slug>
        dir: PathBuf,
        /// Also list the tickets a branch works, labelled `in-flight <branch>`
        #[arg(long)]
        all: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
    },
    /// The programme's tickets as a dependency graph, columns by depth,
    /// the tickets with a live session in view
    ///
    /// On a terminal it runs a full-screen viewer: the arrow keys (or h and
    /// l) scroll, c folds or unfolds closed work far from open tickets,
    /// f follows the worked tickets, ? lists the keys, q quits and Ctrl-C
    /// exits 130. With `--once`, or off a terminal, it prints one
    /// plain-text frame and exits. `--width` and `--height` apply to that
    /// output only (the viewer refuses them), else `COLUMNS` and `LINES`,
    /// else the terminal's size, else 80x24. Below 40x6 the frame is one line
    /// saying so. `--ascii` (or `GREENLIFT_GRAPH_ASCII=1`) draws ASCII glyphs;
    /// so does a locale that is not UTF-8 or `TERM=dumb`. `--no-fetch`
    /// governs only the first load: refreshes read origin as the tick last
    /// fetched it.
    Graph {
        /// The programme directory, docs/programmes/<slug>
        dir: PathBuf,
        /// Print one frame and exit (also what a non-terminal gets)
        #[arg(long)]
        once: bool,
        /// Draw with ASCII glyphs
        #[arg(long)]
        ascii: bool,
        /// Pane width in columns
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        width: Option<u16>,
        /// Pane height in lines
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        height: Option<u16>,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
    },
    /// The destination, the counts, each blocked ticket and its blockers,
    /// each in-flight ticket and its branch
    Show {
        /// The programme directory, docs/programmes/<slug>
        dir: PathBuf,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
    },
    /// The outside releases that tickets wait on (`waits_on`)
    Waits {
        #[command(subcommand)]
        action: WaitsCommand,
    },
    /// Report every problem in the map and its tickets, as
    /// `<path>:<line>: <problem>` on stderr; exit 2 when there is one
    Check {
        /// The programme directory, docs/programmes/<slug>
        dir: PathBuf,
        /// Also print `{problems: [...]}` on stdout
        #[arg(long)]
        json: bool,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
        /// Also count the tickets this ref added since its merge-base with
        /// HEAD, so an id the ref took is a duplicate here
        #[arg(long, value_name = "REF")]
        with_ref: Option<String>,
    },
    /// File a ticket under an id the forge holds for it
    ///
    /// Draws two words (`amber-otter`), reserves the ref
    /// `refs/programmes/ids/<slug>/<pair>` on the remote with a create-only
    /// push, and writes `docs/programmes/<slug>/<pair>-<name>.md`. Stdout is
    /// `<pair>`, a tab and the path. Exit 1: the forge refused; 8: the map is
    /// proposed, abandoned or done; 23: the forge cannot be reached (nothing
    /// written; stderr gives a command that queues the ticket in the inbox).
    NewTicket(NewTicketCli),
    /// File the lines of the repository's inbox as tickets
    ///
    /// Claims `<git-common-dir>/greenharness/inbox.md`, commits one ticket per
    /// line in a `file-inbox` worktree, pushes one branch and opens one pull
    /// request. A line is removed only after its commit exists. Stdout is one
    /// `<pair>`, a tab and the path per filed ticket. Exit 0: every line is
    /// filed; 3: another run holds the inbox; 23: the forge cannot be reached
    /// and nothing was filed; 25: the inbox is partly filed; 1: a push, pull
    /// request or local failure (rerun to publish); 2: an invalid invocation;
    /// 130 or 143: SIGINT or SIGTERM stopped it (rerun to resume).
    FileInbox(FileInboxCli),
    /// Give a ticket a fresh reserved id and move its file
    ///
    /// `<ticket>` is a full stem or a bare word pair. Reserves a new pair as
    /// `new-ticket` does, `git mv`s the file, and rewrites the `blocked_by`
    /// entries, the `map.md` mentions and the exact `ticket: <repo>:<slug>/<stem>`
    /// plan keys under docs/plans of this checkout that name the old stem.
    /// Stdout is `<old stem>`, a tab and `<new stem>`. When a
    /// `prog/<slug>/<old stem>` branch exists, stderr gives the commands that
    /// move its work to a new branch and a replacement pull request; remote
    /// branches and pull requests are never changed. Exit 0; 1 the forge
    /// refused; 24 no such ticket; 23 the forge cannot be reached.
    RenameTicket(RenameTicketCli),
    /// The ids the forge holds for a programme, read-only
    ///
    /// One tab-separated line per reserved id: pair, stem, date, session and
    /// a state: `on main`, `on branch <b>`, `reserved`, or `expired` (7 days
    /// old, on no branch; the id is still never handed out again). A header
    /// line only on a terminal. Exit 23 when the remote cannot be read.
    Ids(IdsCli),
    /// Take a ticket for this session as `work`; exit 3 when another live
    /// session holds it as `work`
    ///
    /// The session's own claim is refreshed. The session is `--session`, else `GREENLIFT_SESSION_ID`, else
    /// `CLAUDE_CODE_SESSION_ID`; with none of them the command exits 2.
    /// While the map's `pause` holds, only the refresh of your own live `work`
    /// claim passes; any other claim exits 8.
    ///
    /// On a map the tick drives (approved or standing, not paused), a session
    /// that is not a drive pass is refused with exit 8, nothing claimed,
    /// unless it refreshes its own live `work` claim. The drive pass sets
    /// `GREENLIFT_DRIVE_PASS=1`, and an event run for a ticket carries
    /// `GREENLIFT_DRIVE_GRANT=<slug>/<id>` for that ticket alone; set `pause` in
    /// map.md to drive by hand.
    Claim {
        /// The programme's slug (or a path ending docs/programmes/<slug>)
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// The ticket's id
        id: String,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The session id (default: from the environment)
        #[arg(long)]
        session: Option<String>,
        /// Take the ticket over from a live session's `work` claim
        #[arg(long)]
        steal: bool,
    },
    /// Relaunch a held ticket: claim it for this session, then launch it
    /// detached with this session as driver
    ///
    /// The two steps of a hand `claim` then `launch --detach`, as one command.
    /// It never steals: when the ticket is not open, or another live session
    /// works it (a claim that does not parse counts), nothing starts and the
    /// facts print as one JSON line on stdout (`stopped`: `not_open` or
    /// `claimed`, with the holder), exit 3; `claim`'s own refusals (a branch's
    /// board holder) print on stderr as `claim` does. The session is `--session`, else
    /// `GREENLIFT_SESSION_ID`, else `CLAUDE_CODE_SESSION_ID`. The pause, the
    /// tick-driven refusal (exit 8; `GREENLIFT_DRIVE_PASS=1` in a drive pass, or `GREENLIFT_DRIVE_GRANT=<slug>/<id>` on an event run) and
    /// the kill switch are those of `claim` and `launch`, and so is the
    /// refusal of a ticket an unmet `waits_on` holds (exit 8, nothing
    /// started, the claim given back). Prints `started <id>`.
    /// When the claim succeeded and the launch did not, the claim is given
    /// back and the JSON line says `launch_failed`; the exit code and the
    /// reason on stderr are the launch's own.
    ///
    /// It takes one of the host's places for the session it starts, waiting
    /// up to 60 s while another drive is starting tickets, and its launch
    /// waits up to 60 s for a repository a removal or another start holds: at
    /// most 120 s of waiting, the time spent cloning not counted. With no
    /// place it claims and starts nothing, exits 3, says the reason and a
    /// `next:` retry on stderr, and prints one JSON line whose `stopped` is
    /// `host_full` (the cap is taken), `load_high` (the load is over its
    /// limit) or `starts_busy` (the wait ran out).
    ///
    /// A ticket held three times is bounced: exit 8, one JSON line whose
    /// `stopped` is `bounced`, and the `rearm` command that lifts it on
    /// stderr. An unreadable `events.json` exits 1 and starts nothing.
    Relaunch {
        /// The programme's slug (or a path ending docs/programmes/<slug>)
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// The ticket's id
        id: String,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The session id (default: from the environment)
        #[arg(long)]
        session: Option<String>,
    },
    /// Start a ticket the driver claimed as an independent headless session,
    /// wait for it to end, and print its `DONE <PR>` or `HELD <reason>` line
    ///
    /// The ticket's live claim must be the driver's `work` claim (else exit
    /// 3, nothing launched). It is handed to a fresh session id, then
    /// `claude -p <brief> --session-id <id> --output-format json` runs in
    /// the map's repository, in its own session, with stdout in
    /// `<state dir>/launches/<id>.json` and a record beside it; on Unix it is
    /// detached from the launcher's process tree, so a launcher killed with
    /// its whole tree (Claude Code's `TaskStop`) leaves the ticket running.
    /// `GREENLIFT_LAUNCHER` names another program to run instead of `claude` (a
    /// test seam). stdout carries only the report
    /// line, or the `--json` object; progress goes to stderr: every 5 min,
    /// `greenlift: still running: <id> <session> (<n> min); last: <tool>, <m>
    /// min ago`, the session's last tool call read from its transcript, also
    /// written to the launch record. Ctrl-C stops
    /// the waiting only: the session keeps running and holding its claim.
    /// Exit 0 with a report, 1 when the launch failed and nothing ran, 2 on
    /// a usage error, 3 when the claim is not the driver's, 4 when the
    /// session ended without a report, 8 when the map is tick-driven and this
    /// is not a drive pass (see below), or when an unmet `waits_on`, read from
    /// the cache, holds the ticket (nothing started, the claim given back).
    ///
    /// Outside a drive pass it waits up to 60 s for a repository a removal or
    /// another start holds (exit 1 with a `next:` retry when still held), and
    /// takes one of the host's places, waiting up to 60 s while another drive
    /// is starting tickets: at most 120 s of waiting, the time spent cloning
    /// not counted. `SIGINT` or `SIGTERM` ends either wait with nothing
    /// started, exit 130 or 143. A pause, an approval, a closed ticket or the
    /// kill switch set during a wait starts nothing. `--cluster` waits for the
    /// repository only, and takes a cluster seat instead of a place. With no
    /// place nothing is launched, the driver keeps its claim, and it exits 3
    /// naming why on stderr with a `next:` retry: `host_full` (the cap is
    /// taken), `load_high` (the load is over its limit) or `starts_busy` (the
    /// wait ran out).
    ///
    /// On a map the tick drives (approved or standing, not paused), `launch`
    /// outside a drive pass is refused with exit 8, nothing started. The
    /// drive pass sets `GREENLIFT_DRIVE_PASS=1`, or an event run's `GREENLIFT_DRIVE_GRANT=<slug>/<id>`
    /// for its ticket; set `pause` in map.md to drive by hand.
    ///
    /// A drive pass or an event run never launches a bounced ticket (held 3
    /// times): exit 8, the claim given back, and a `next:` line naming the
    /// `rearm --held` that lets it start again. That refusal prints one JSON
    /// line on stdout (`"stopped":"bounced"`) with or without `--json`; an
    /// unreadable `events.json` exits 1.
    Launch {
        /// The programme's slug (or a path ending docs/programmes/<slug>)
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// The ticket's id
        id: String,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The driver's session id (default: from the environment)
        #[arg(long)]
        driver: Option<String>,
        /// The model of the ticket session (default: Claude Code's)
        #[arg(long)]
        model: Option<String>,
        /// Cap the ticket session's own greenlift runs at this tier: they start
        /// at most there and escalate once (the tick passes it under a
        /// budget downshift)
        #[arg(long, value_parser = ["implementation"])]
        budget_cap: Option<String>,
        /// The ticket session's permission mode; a headless session cannot
        /// answer a permission prompt
        #[arg(long, default_value = "bypassPermissions")]
        permission_mode: String,
        /// The session runs in a cluster actor, not on this host: recorded,
        /// so `watch` judges it `unknown` and never `dead` when no process
        /// is found here, and `--end-dead` never frees its claim
        #[arg(long)]
        actor: bool,
        /// Run the session in a cluster actor, with the launcher of
        /// machine.toml's `[drive.cluster.<repo>]`: recorded as `--actor`
        /// is, and no host place is taken. Exit 2 with no entry, 3 outside
        /// a drive pass when no cluster seat is free or `[resources]
        /// cluster_seats` is unset (`cluster_full`), 75 when the launcher
        /// cannot be spawned
        #[arg(long, conflicts_with = "actor")]
        cluster: bool,
        /// Start the session and return at once, printing `started <id>`:
        /// nothing waits, and the claim stays with the session until
        /// `drive` (or `wait`) reads its end
        #[arg(long)]
        detach: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// List the sessions `launch` started for a programme, newest per
    /// ticket, and what each is now
    ///
    /// Read from `<state dir>/launches/`, the records `launch` writes, so a
    /// driver after a `/clear` finds the sessions the one before it started.
    /// One line per ticket, `<id>\t<session>\t<state>\t<detail>`, the state
    /// `running`, `done`, `held`, `ended` (no report, with why) or
    /// `unrecorded` (a live work claim no record explains; the driver's own
    /// claims are left out). A `running` row's detail ends `· last <tool>,
    /// <m> min ago`, its session's last tool call read from its transcript
    /// (else its record's); `--json` gives it as `heartbeat`, `{"tool",
    /// "at"}` or null. `--prune` deletes, after the listing, the
    /// launches that are not running and whose ticket is closed, and the
    /// `ended` ones older than 7 days; a report of an open ticket stays.
    /// Exit 0; 1 when git, the map or the state directory cannot be read,
    /// or a `--prune` deletion fails; 2 on a usage error.
    Launches {
        /// The programme's slug (or a path ending docs/programmes/<slug>)
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The calling driver's session id, whose own claims are not listed
        /// (default: from the environment)
        #[arg(long)]
        driver: Option<String>,
        /// Delete the launches of closed tickets and the old ended ones
        #[arg(long)]
        prune: bool,
        /// Read origin as the last fetch left it
        #[arg(long)]
        no_fetch: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Print a launched session's transcript as readable lines until it ends
    ///
    /// What a herdr viewer pane runs for each ticket session the tick
    /// starts: assistant text, each tool call's name and short argument,
    /// and errors, read from the session's transcript. When the session
    /// ends it prints the `DONE <PR>` or `HELD <reason>` line and the
    /// `cd <dir> && claude --resume <session>` command, and exits. It only
    /// reads files: it never signals or attaches to the session. Exit 0
    /// after the end, 2 when the session has no launch record. With
    /// `--exit-file` (a session the watcher resumed) it needs no launch
    /// record and exits 0 whatever the session's own status.
    Follow {
        /// The session id `launch` printed
        session: String,
        /// The directory the session started in, for the resume command
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Follow a session the watcher resumed (no launch record): it ends
        /// when this file holds the resume's exit status
        #[arg(long, requires_all = ["pid", "label"])]
        exit_file: Option<PathBuf>,
        /// The resumed process, whose absence with no exit file ends the follow
        #[arg(long, requires_all = ["exit_file", "label"], value_parser = clap::value_parser!(u32).range(1..))]
        pid: Option<u32>,
        /// The pane's name, renamed `<label> [ended]` at the end
        #[arg(long, requires_all = ["exit_file", "pid"])]
        label: Option<String>,
    },
    /// Close a herdr pane, then its tab and space when that empties them
    ///
    /// What a follower starts, detached, when its session ended: closing
    /// its own pane would hang it up first. Not for people.
    #[command(hide = true)]
    ClosePane {
        /// The herdr pane id (`w1:p12`)
        pane: String,
    },
    /// Wait for the session `launch` started on a ticket to end, then print
    /// its `DONE <PR>` or `HELD <reason>` line as `launch` does
    ///
    /// For a driver that did not launch it: the session is found by its
    /// launch record and watched by its process and result file. It claims
    /// and starts nothing. A claim the session still holds when it ends is
    /// released. It waits `--wait` seconds (default 540, at most 570: the
    /// Bash tool kills a foreground call at 600 s) and then ends 75 with
    /// `rerun: <command>` as the last stderr line. It polls every 200 ms,
    /// not on the contract's growing interval: it reads a local file.
    /// Ctrl-C and SIGTERM stop the waiting only (130, 143, with the rerun
    /// line): the session keeps running and its claim.
    /// Exit 0 for DONE, 10 for HELD, 11 when the session ended without a
    /// report or its launch became unreadable after a first read, 75 still
    /// running at the cap, 3 when the ticket has no launch record, 1 when
    /// the launch cannot be read at all, 2 on a usage error. `--json`
    /// prints the wait contract's object (verb, target, state, exit,
    /// elapsed_s, cap_s, polls, detail, rerun).
    Wait {
        /// The programme's slug (or a path ending docs/programmes/<slug>)
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// The ticket's id
        id: String,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Seconds to wait at most (0 reads once; above 570 is refused)
        #[arg(long, value_name = "SECONDS", default_value_t = 540,
              value_parser = clap::value_parser!(u64).range(0..=570))]
        wait: u64,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Say which sessions of a programme are alive, silent, dead or ended
    ///
    /// One row per session holding a `work` claim of the programme (`ticket`
    /// when its claim came from another session, else `driver`), and the
    /// newest session that handed a claim and holds none (`driver`). Each is
    /// judged from Claude Code's session registry
    /// (`$CLAUDE_CONFIG_DIR/sessions`), `pgrep -f <session>` and its
    /// transcript's age: `alive`, `silent` (transcript over 30 min old),
    /// `dead`, `ended` or `unknown`. Text: `<session> <role> <state>
    /// <silent_min> <tickets> <mark>`, tab-separated, `-` for empty, no header;
    /// scripts read `--json`. `--end-dead` then frees the claims of each row
    /// still `dead` when read again, as SessionEnd would (in every programme
    /// the session holds), one line each on stderr. `--all` reads every
    /// programme the claim store holds, and any other with a running launched
    /// session, instead of one, each row led by its
    /// programme's slug (`programme` in JSON). A launched session whose
    /// process runs and that no live `work` claim names is listed too, `alive`
    /// or `silent`: it takes a host place. The last text field is `ticket
    /// closed` or `no claim` on such a row and `-` on any other; JSON has
    /// `mark` (`ticket_closed` or `no_claim`) on such a row only. It is only
    /// listed, never freed or resumed. A listing names on stderr each one, and
    /// each launch record it could not read. `--resume` resumes a `dead`
    /// driver with `claude -p --resume <session>`, at most once per 10 min
    /// and 3 times in 24 h, unless `<state>/watch/no-resume/<session>`
    /// exists. Each action of `--end-dead` or `--resume` is also a line of
    /// `<state>/watch/actions.log`. Exit 0 with a listing, 1 when the
    /// programme cannot be read or a free or resume failed, 2 on a usage
    /// error. A launch record that cannot be read leaves a listing at exit
    /// 0, and stops `--end-dead` and `--resume` with exit 1.
    Watch {
        /// The programme's slug (or `--all`)
        #[arg(required_unless_present = "all", value_parser = programme_slug)]
        slug: Option<String>,
        /// Every programme with claims or a running launched session, instead
        /// of one
        #[arg(long, conflicts_with_all = ["slug", "dir"])]
        all: bool,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Free the claims of every `dead` session
        #[arg(long)]
        end_dead: bool,
        /// Resume every `dead` driver with `claude -p --resume`; with
        /// `--all`, also resume dead background sessions that have no
        /// ticket, restart a stalled clear-relay prompt, and ask a model
        /// about a waiting one; sessions attached to a terminal are only
        /// listed in `watch/roots.json`
        #[arg(long)]
        resume: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// How many ready tickets the driver may start now, on stdout
    ///
    /// One count covers the host: at most the slot cap (greengate's sizing,
    /// read from the slot directory greenlift's heavy commands queue on) plus a
    /// headroom of ticket sessions, counted as the live `work` claims of
    /// every programme, those of ended sessions left out, plus each launched
    /// session whose process still runs and that no counted claim names. The
    /// headroom is 2,
    /// unless machine.toml `[drive] session_headroom` or the environment's
    /// GREENLIFT_DRIVE_SESSION_HEADROOM, which wins, sets it. A standing map also leaves room for the
    /// ticket maps' demand; `--bumped` does not. No place is free while the
    /// load is over its limit: the slots' own while one is held, a full
    /// pool's while none is. Slots other
    /// sessions hold are reported and not subtracted. With no host slots
    /// (off, or the directory unusable) the cap is 1 with no headroom, and
    /// `fallback` says why. No claim, no fetch, no write to a programme
    /// (the slots crate may create its empty slot directory). The
    /// explanation goes to stderr, before stdout; with `--json`, stderr
    /// carries only the fallback and what a caller must not miss (an
    /// unreadable machine.toml or pool, a bad headroom). Exit 0 with a
    /// number, 1 when the claims cannot be read, 2 when the directory is not
    /// a programme's.
    Capacity {
        /// The programme directory, docs/programmes/<slug> (default: the
        /// current directory)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Record this ticket map's unclaimed ready ticket count as demand,
        /// so a standing map leaves places for it; 0 clears it. The command's
        /// only write. A standing or unapproved map records nothing and
        /// warns; the answer still prints, exit 0
        #[arg(long, value_name = "N")]
        ready: Option<u32>,
        /// Answer for a bumped ticket (f205): as a ticket map, so a standing
        /// map yields no place to demand for it, and record no demand
        #[arg(long)]
        bumped: bool,
        /// Skip listing the cluster's actors: the answer has no `cluster`
        /// pool
        #[arg(long)]
        no_cluster: bool,
        /// Machine-readable output: {free, held_by_driver, fallback, pools,
        /// priority, demand, cushion, yielded_to, host: {cap, sessions,
        /// headroom, free}, load_gate: open, shut or unknown, load_shut:
        /// null or {load, limit}}
        #[arg(long)]
        json: bool,
    },
    /// One pass of the drive loop over a programme (or `--all`), as the tick
    /// runs it: claim and start the ready tickets detached, and start one
    /// fresh model run per event
    ///
    /// Holds the programme's drive lock for the pass (a busy lock skips it).
    /// Starts nothing while `greenlift orchestrator stop` is in force, the map
    /// is not approved or standing, or its `pause` holds. Exit 0 for a pass
    /// or a refusal, 1 when a pass failed, 2 on a usage error, 3 when relais
    /// state is not migrated (nothing is written).
    ///
    /// The host runs at most its slot cap plus a headroom of ticket sessions,
    /// counted over every map. The headroom is `GREENLIFT_DRIVE_SESSION_HEADROOM`,
    /// else machine.toml `[drive] session_headroom`, else 2; with no slot
    /// manager the cap is 1 session in all. Event model runs have the same
    /// number of places, counted apart. Nothing starts while the load is over
    /// its limit; what is held back is tried again by the next pass. `--all`
    /// prepares every
    /// eligible map under the root, then gives the free places to their ready
    /// tickets in one order: resumed from a branch, bumped, factory lane
    /// (`lane = "factory"`), approved map, standing map. While another drive
    /// is starting tickets this one starts none and exits 0. A map left with
    /// ready tickets says why they wait; `--json` has `starts` ({id, tier,
    /// order}) and `waiting` per map.
    ///
    /// A repository a ticket names and that `reclaim` removed is cloned back
    /// before the ticket starts. When the disk is too full for the clone, the
    /// pass first frees space as `reclaim --yes` does: an idle checkout with
    /// all of its work on origin may go.
    ///
    /// While main's CI is red the pass launches no ticket except one with
    /// `repairs_main = true`. `GREENLIFT_MAIN_RED_GUARD=off` is the kill switch
    /// for this main-red guard (machine.toml `[drive] main_red_guard = false`
    /// does the same).
    ///
    /// A map's pass shares one wall among its own git reads, 300 s of busy
    /// git time by default (`GREENLIFT_DRIVE_READS_WALL_SECS`, 1 to 86400). Past
    /// it the pass fails with `timed out after <n> s`, and the next map runs.
    ///
    /// With `--all`, the reads that order the maps have the same wall, in
    /// elapsed time, and each repository at most a third of it. What is cut is
    /// said on a `timed out after <n> s` line, the maps read before it run,
    /// and the drive exits 1.
    Drive {
        /// The programme's slug (or `--all`)
        #[arg(required_unless_present = "all", value_parser = programme_slug)]
        slug: Option<String>,
        /// Every eligible programme under the root, instead of one
        #[arg(long, conflicts_with_all = ["slug", "dir"])]
        all: bool,
        /// With `--all`: the directory whose repositories hold the maps
        /// (default: `GREENLIFT_PROGRAMME_ROOT`, else the current repository's
        /// parent)
        #[arg(long, requires = "all")]
        root: Option<PathBuf>,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Read origin as the last fetch left it
        #[arg(long)]
        no_fetch: bool,
        /// Print what a pass would do; start nothing and write nothing
        #[arg(long)]
        dry_run: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Put the events a drive gave up back to pending, with their attempts
    /// reset, so the next pass handles them like new events
    ///
    /// For a programme (or `--all`): every event whose runs all failed and
    /// was reported given up. Holds each programme's drive lock, as a pass
    /// does (a busy one is skipped and exits 1). Prints what it re-armed.
    /// `--from` and `--to` (RFC 3339) narrow by when the event's last run
    /// started; `--ticket` by ticket.
    ///
    /// `--held --ticket <id>` releases a held ticket instead, on a map the
    /// tick drives: the launches that ended before the release no longer
    /// keep it from the frontier, so the next drive pass starts it once it
    /// is due (on its branch when one exists). It re-arms no given-up event. Exit 2 when no
    /// event names the ticket and it has no recorded hold, listing the ones
    /// that do. It also forgives the ticket's recorded holds, as `--rerun`
    /// does, which lets a bounced ticket (held 3 times) start again; with
    /// holds to forgive, `--rerun` exits 0 even with no event to judge.
    ///
    /// `--rerun --ticket <id>` has a held event judged again instead: the next drive pass with
    /// a free run starts one more model run, which relaunches, closes or holds the ticket.
    /// Refused, with nothing written: exit 8 on a paused map, 3 when a live session holds the
    /// ticket, 2 when the id is not an open ticket, or (with no hold to forgive) is released or
    /// has no held event, 24 when a word pair names no ticket or more than one, 1 while a drive
    /// pass holds the lock (try again).
    Rearm {
        /// The programme's slug (or `--all`)
        #[arg(required_unless_present = "all", value_parser = programme_slug)]
        slug: Option<String>,
        /// Every programme with a drive state, instead of one
        #[arg(long, conflicts_with = "slug")]
        all: bool,
        /// Only events whose last run started at or after this time
        #[arg(long)]
        from: Option<String>,
        /// Only events whose last run started before this time
        #[arg(long)]
        to: Option<String>,
        /// Only the events of this ticket
        #[arg(long)]
        ticket: Option<String>,
        /// Release a held ticket (needs `--ticket`); does not re-arm given-up events
        #[arg(
            long,
            requires = "ticket",
            requires = "slug",
            conflicts_with_all = ["all", "from", "to"]
        )]
        held: bool,
        /// Judge a held ticket's event again (needs `--ticket`)
        #[arg(
            long,
            requires = "ticket",
            requires = "slug",
            conflicts_with_all = ["all", "from", "to", "held"]
        )]
        rerun: bool,
        /// With `--rerun`: the programme's directory (default docs/programmes/<slug>)
        #[arg(long, requires = "rerun")]
        dir: Option<PathBuf>,
        /// Print what would be re-armed; write nothing
        #[arg(long)]
        dry_run: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Print the `Done` fold brief a drive would build from a recorded ticket
    /// session answer (its result file), exactly as the drive builds it.
    /// Read-only: it runs no model and writes nothing.
    Replay {
        /// The programme the answer belongs to
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// The result file (`~/.local/state/greenlift/launches/<session>.json`)
        result: PathBuf,
        /// The ticket (default: the `<session>.launch.json` beside the result)
        #[arg(long)]
        ticket: Option<String>,
        /// The programme's directory (default docs/programmes/<slug>)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Remove the worktrees of closed tickets (`prog/<slug>/<id>`) whose
    /// work is on `origin/<base>`: a clean tree, no process inside, never
    /// `--force`; a probe that cannot answer keeps the worktree. Prints
    /// each worktree kept or removed and the space freed. Exit 0 when the
    /// pass ran, 1 when a removal failed or a gate read UNKNOWN, 2 on usage,
    /// 130 or 143 when SIGINT or SIGTERM stopped it.
    Reap {
        /// The programme to reap
        #[arg(required_unless_present = "all", value_parser = programme_slug)]
        slug: Option<String>,
        /// Every programme under the root, done ones included
        #[arg(long, conflicts_with = "slug")]
        all: bool,
        /// The programme's directory (default docs/programmes/<slug>)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The directory whose repositories hold the maps (with --all)
        #[arg(long)]
        root: Option<PathBuf>,
        /// Print what would be removed; write nothing
        #[arg(long)]
        dry_run: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Free regenerable disk space until free space reaches the floor plus
    /// its margin: `target/` of worktrees whose owner is gone, then each
    /// tool's own cache cleaner, then aged entries of the temp directories,
    /// then the build output of checkouts idle for a day, then those
    /// checkouts whole. It never prunes the pnpm store: offline installs
    /// need files a prune deletes. A checkout goes only when nothing works in it and
    /// origin has all of its work; `greenlift programme repos clone <name>`
    /// brings it back, and a drive does when a ticket needs it. By hand it
    /// goes only with `--yes`; the tick, and a drive that needs the room for
    /// a clone, need none. A path
    /// a process holds, or a probe that cannot answer, is kept. Every
    /// removal is written to `reclaimed.jsonl`. It never prompts: run
    /// `--dry-run` first to see what it would remove. Exit 0 when the target
    /// is reached with no failed step or unanswered probe (or nothing was
    /// needed), 1 when it is not reached, a step failed or a probe could not
    /// answer, or another run holds the lock, 2 on usage (a bad
    /// `GREENLIFT_DISK_FLOOR_GIB`). `--json` is the stable output; a dry run
    /// reports sizes as `estimate_bytes` and frees nothing.
    Reclaim {
        /// The directory whose repositories hold the maps
        #[arg(long)]
        root: Option<PathBuf>,
        /// List what would be freed; remove nothing
        #[arg(long)]
        dry_run: bool,
        /// Remove whole idle checkouts too, once origin has all of their work
        #[arg(long)]
        yes: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Finish what gone sessions left, one step per branch
    ///
    /// Push it, open its pull request, rerun cancelled checks, rebase, merge a
    /// reviewed green one, or hold it with a reason. Reads every repository with an approved
    /// or standing, unpaused map, and only branches the board saw in the last
    /// 14 days. A branch with a live or unknown owner is not touched. The tick
    /// runs it; by hand it goes only with `--yes`, and never prompts: run
    /// `--dry-run` first. The first Ctrl-C lets the step under way finish and
    /// starts no other. Exit 0 when the pass ran, 1 when a probe or a step
    /// failed, the merge line could not be read or another pass runs, 2 on usage, 130 or 143 when interrupted.
    Stranded {
        /// Only this repository, by directory name (repeatable)
        #[arg(long = "repo", value_name = "NAME")]
        repos: Vec<String>,
        /// The directory whose repositories hold the maps
        #[arg(long)]
        root: Option<PathBuf>,
        /// List each branch's class; change no branch and take no lock (it
        /// fetches, and keeps the Forgejo pull request cache)
        #[arg(long, conflicts_with = "yes")]
        dry_run: bool,
        /// Push, open pull requests and merge: a hand run needs it
        #[arg(long)]
        yes: bool,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// No progress lines on stderr
        #[arg(long)]
        quiet: bool,
        /// Started by the tick: the stop file ends the pass
        #[arg(long, hide = true)]
        from_tick: bool,
    },
    /// List the repositories greenlift may need, those it removed to make room
    /// included, or clone one back
    Repos {
        /// The directory whose repositories hold the maps
        #[arg(long, global = true)]
        root: Option<PathBuf>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        #[command(subcommand)]
        action: Option<ReposAction>,
    },
    /// What the launchd job runs: `watch --all --end-dead --resume`, then
    /// `drive --all` even if the watch failed, then `notify`
    ///
    /// Exit 3 when relais state is not migrated: nothing is written, except
    /// that an oversized `watch/launchd.err` is emptied.
    Tick {
        /// The directory whose repositories hold the maps
        #[arg(long)]
        root: Option<PathBuf>,
        /// Print what the drive would do; the watch and notify are skipped
        #[arg(long)]
        dry_run: bool,
        /// Notify prints only errors
        #[arg(long)]
        quiet: bool,
    },
    /// Page what nothing else can settle (a ticket held after its model
    /// run, a waiting session's run held, a session given up, the kill
    /// switch tripped) and post one
    /// digest a day, to the Discord `sessions` webhook whose URL is in
    /// `~/.config/greenlift/discord-sessions-webhook` (owner-only). Exit 0
    /// (also with no webhook file or a busy lock), 1 when a post failed,
    /// 2 on usage, 3 when the webhook file is refused.
    Notify {
        /// Print the bodies it would post on stdout; post and write nothing
        #[arg(long)]
        dry_run: bool,
        /// Post this UTC day's digest now (YYYY-MM-DD, before today)
        #[arg(long, value_name = "DAY")]
        digest: Option<String>,
        /// Print only errors
        #[arg(long)]
        quiet: bool,
    },
    /// Read-only: what is held, merged from the selected shared state's own
    /// list and this node's claim files. A partial view exits 0 and says so
    /// on stderr. `--json` prints `{"holds", "complete", "partial",
    /// "skipped"}`; a failure prints `{"error", "exit"}` and exits with the
    /// same status.
    Holders {
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Delete this session's claim on a ticket
    Release {
        /// The programme's slug (or a path ending docs/programmes/<slug>)
        #[arg(value_parser = programme_slug)]
        slug: String,
        /// The ticket's id
        id: String,
        /// A directory inside the map's repository (default: the current one)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The session id (default: from the environment)
        #[arg(long)]
        session: Option<String>,
    },
    /// Which programme ticket a session holds by claim, with that programme's
    /// tickets and standings; read-only
    ///
    /// The session's most recently refreshed live claim. With no claim the answer is
    /// `{"programme": null, "reason": "none"|"expired"}`. The session is
    /// `--session`, else `GREENLIFT_SESSION_ID`, else `CLAUDE_CODE_SESSION_ID`;
    /// with none of them the command exits 2. A map that cannot be read is
    /// `{"programme": {…, "error"}}` and exit 0 with `--json`; without it,
    /// the answer line on stdout, the error on stderr, and exit 1. An
    /// unreadable claim store exits 1.
    Session {
        /// The session id (default: from the environment)
        #[arg(long)]
        session: Option<String>,
        /// Accepted and ignored, for plugins older than this release that
        /// pass it after a /clear
        // holds-until: 2027-03-01 — installed plugins no longer pass --previous
        #[arg(long, hide = true)]
        previous: Option<String>,
        /// A directory inside the map's repository (default: the current
        /// one), used only to find the map
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Read origin as of the last fetch instead of fetching it first
        #[arg(long)]
        no_fetch: bool,
    },
    /// The drive to hand off to: `<repo> <slug> drive` and the ids of the
    /// unheld ready tickets of the `--from` programme, never of another;
    /// exit 22 and `parked: …` when there are none, then `ready elsewhere: <repo>:<slug> (<n> ready)` for
    /// each programme the person may start instead
    ///
    /// Without `--from`, the first programme with no ticket held. Tickets
    /// for the person (`hitl`) and tickets due later are never listed.
    /// Nothing is reserved: the driver claims each ticket itself.
    Next {
        /// The programme just left, as `<repo>:<slug>`
        #[arg(long, value_parser = programme_from)]
        from: Option<String>,
        /// Directory holding the repositories (default: the parent of the
        /// current repository's main checkout, else the current directory)
        #[arg(long)]
        root: Option<PathBuf>,
        /// The session id (default: from the environment)
        #[arg(long)]
        session: Option<String>,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
}

/// `programme new-ticket`: its own `Args` so its fields are built in their own
/// function, not in the one frame that builds every `programme` verb.
#[derive(Debug, clap::Args)]
pub(crate) struct NewTicketCli {
    /// The programme's slug (or a path ending docs/programmes/<slug>)
    #[arg(value_parser = programme_slug)]
    slug: String,
    /// The ticket's name: its `# ` heading and the end of its file name
    #[arg(long)]
    name: String,
    /// research, prototype, grilling or task
    #[arg(long = "type", default_value = "task")]
    kind: String,
    /// afk or hitl
    #[arg(long, default_value = "afk")]
    mode: String,
    /// YYYY-MM-DD, for a task that waits for a date
    #[arg(long)]
    due: Option<String>,
    /// A ticket id this one waits for (repeatable)
    #[arg(long = "blocked-by")]
    blocked_by: Vec<String>,
    /// A directory inside the map's repository (default: the current one)
    #[arg(long)]
    dir: Option<PathBuf>,
    /// The git remote that holds the id reservations (default:
    /// `GREENLIFT_REMOTE`, then `origin`)
    #[arg(long)]
    remote: Option<String>,
}

/// `programme file-inbox`, as [`NewTicketCli`].
#[derive(Debug, clap::Args)]
pub(crate) struct FileInboxCli {
    /// A directory inside the repository (default: the current one)
    #[arg(long)]
    dir: Option<PathBuf>,
    /// The programme for a line that names none
    #[arg(long, default_value = "follow-ups", value_parser = programme_slug)]
    slug: String,
    /// The git remote that holds the id reservations (default:
    /// `GREENLIFT_REMOTE`, then `origin`)
    #[arg(long)]
    remote: Option<String>,
    /// Also file other sessions' lines under two days old
    #[arg(long)]
    all: bool,
    /// Print what a run would do; change and fetch nothing
    #[arg(short = 'n', long)]
    dry_run: bool,
    /// One JSON object per line, then the pull request
    #[arg(long)]
    json: bool,
}

/// `programme rename-ticket`, as [`NewTicketCli`].
#[derive(Debug, clap::Args)]
pub(crate) struct RenameTicketCli {
    /// The programme's slug (or a path ending docs/programmes/<slug>)
    #[arg(value_parser = programme_slug)]
    slug: String,
    /// The ticket: its full stem or its bare `<adjective>-<noun>`
    ticket: String,
    /// The ticket's new name (default: keep the name in its file name)
    #[arg(long)]
    name: Option<String>,
    /// A directory inside the map's repository (default: the current one)
    #[arg(long)]
    dir: Option<PathBuf>,
    /// The git remote that holds the id reservations (default:
    /// `GREENLIFT_REMOTE`, then `origin`)
    #[arg(long)]
    remote: Option<String>,
}

/// `programme ids`, as [`NewTicketCli`].
#[derive(Debug, clap::Args)]
pub(crate) struct IdsCli {
    /// The programme's slug (or a path ending docs/programmes/<slug>)
    #[arg(value_parser = programme_slug)]
    slug: String,
    /// A directory inside the map's repository (default: the current one)
    #[arg(long)]
    dir: Option<PathBuf>,
    /// The git remote that holds the id reservations (default:
    /// `GREENLIFT_REMOTE`, then `origin`)
    #[arg(long)]
    remote: Option<String>,
    /// Machine-readable output: one JSON array of records
    #[arg(long)]
    json: bool,
    /// End each record with NUL instead of a newline
    #[arg(short = 'z', long = "null")]
    null: bool,
}

#[derive(Subcommand)]
pub(crate) enum QuietCommand {
    /// Poll the active-run directory and print one JSON line per event
    /// until stdout closes or the parent process changes. Reads no stdin.
    Watch {
        /// Print the protocol lines (required: there is no other format)
        #[arg(long, required = true)]
        protocol: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum EvidenceCommand {
    /// Record one piece of evidence produced by another tool against a
    /// run greenlift already reasons over. Recording only: this never marks
    /// a criterion met, changes a run's state, or clears a gap.
    Attach {
        run_id: String,
        /// Path to the evidence file; its content is hashed and the
        /// hash, not the bytes, is what the ledger stores
        #[arg(long = "path")]
        path: PathBuf,
        /// The tool that produced this evidence
        #[arg(long = "tool")]
        tool: Option<String>,
        /// That tool's own identifier for this evidence
        #[arg(long = "external-id")]
        external_id: Option<String>,
        /// The subject this evidence attests to
        #[arg(long = "subject")]
        subject: Option<String>,
        /// The acceptance criterion this evidence answers, when it
        /// answers one; refused if the run's contract does not declare
        /// it
        #[arg(long = "criterion")]
        criterion: Option<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum WaitCommand {
    /// Wait for a run to end. Exits 0 accepted, 10 failed, budget_exhausted
    /// or cancelled, 11 needs_review, needs_decision, blocked or
    /// interrupted (read the state), 75 still running at the cap (run the
    /// last `rerun:` line on stderr again), 3 no such run, 1 the ledger
    /// cannot be read, 2 usage
    Run {
        run_id: String,
        /// Seconds to wait before giving up with 75; 0 reads once; at most
        /// 570 (the Bash tool ends a call at 600 s: set its timeout to the
        /// cap plus 30 s)
        #[arg(long = "wait", value_name = "SECONDS", default_value_t = wait::DEFAULT_CAP_S)]
        wait: u64,
        /// One JSON object on stdout: verb, target, state, exit, elapsed_s,
        /// cap_s, polls, detail, and rerun when pending or stopped
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum CoordinatorCommand {
    /// Run the shared per-user coordinator in the foreground (internal;
    /// the CLI spawns this detached)
    Daemon,
    /// Sessions, runs, agent trees, queued work and the limits in force
    Status {
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Cancel one run, one agent subtree, or one session — never
    /// unrelated tabs
    Cancel {
        #[arg(long)]
        run: Option<String>,
        #[arg(long)]
        dispatch: Option<String>,
        #[arg(long)]
        session: Option<String>,
    },
    /// Ask the running coordinator to exit; runs in flight keep their
    /// ledger state and `greenlift resume` reconciles them
    Stop,
}

#[derive(Subcommand)]
pub(crate) enum RouterCommand {
    /// Write the kept classifier calls that parsed as JSON lines: a header
    /// with the capability table and its version, then one line per call
    /// `{call_id, at, prompt_version, input, answer, split}`, split by time
    /// (newest 20% test, next 10% calibration, the rest train). The input
    /// text is the person's own prompts; nothing leaves the machine except
    /// by this command
    #[command(name = "export-classifier")]
    ExportClassifier {
        /// The file to create (mode 0600, through a temporary file in its
        /// directory, then renamed), or `-` for stdout
        #[arg(long)]
        out: PathBuf,
        /// Only calls made on or after this date (YYYY-MM-DD, UTC)
        #[arg(long)]
        since: Option<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum LearnCommand {
    /// Build the dataset, train, evaluate and promote when allowed. Takes
    /// the Training lease without queueing: a second cycle exits 20.
    /// Not idle (`training_when_idle`) exits 0 as `deferred`
    Cycle {
        /// Do nothing (exit 0, one line) when the last cycle started less
        /// than 20 hours ago or no run reached a terminal state since it
        #[arg(long = "if-due")]
        if_due: bool,
        /// Print the cycle as JSON
        #[arg(long)]
        json: bool,
        /// Append output to this file (created 0600, rotated at 1 MiB with
        /// one old file kept) instead of stdout and stderr
        #[arg(long)]
        log: Option<PathBuf>,
        /// No progress lines on stderr
        #[arg(short, long)]
        quiet: bool,
    },
    /// The most recent learning cycle row, read without migrating the ledger
    Last {
        /// Print the row as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum DatasetCommand {
    /// Snapshot a versioned dataset from the ledger (SPEC §17)
    Build,
    /// Re-run a task's already-accepted run under a candidate recipe, in a
    /// workspace where the accepted answer is genuinely absent (SPEC §24).
    /// Spends real money, subject to the ordinary ceilings, and produces
    /// exactly one arm's result: this compares, scores, ranks and
    /// promotes NOTHING on its own.
    Replay {
        /// The task whose accepted run to replay
        #[arg(long = "task")]
        task: String,
        /// Path to the candidate `greenlift.toml`, admitted through the same
        /// boundary a learner's proposal is (route::validate_candidate);
        /// a candidate it refuses is refused here with that same rejection
        #[arg(long = "recipe")]
        recipe: PathBuf,
        /// Report what would run and spend nothing: no worker dispatched,
        /// no trial recorded, no usage recorded
        #[arg(long = "dry-run")]
        dry_run: bool,
        /// A program design (markdown, at most 16 KiB) handed to the
        /// worker's context package only: the recorded contract and its
        /// hash stay the source run's, and the trial records the design's
        /// sha-256. Read before anything runs; a missing or oversized file
        /// is refused
        #[arg(long)]
        design: Option<PathBuf>,
        /// Speak the protocol of `greenlift run --protocol` on stdout; how
        /// the greenlift plugin starts a replay that spends
        #[arg(long)]
        protocol: bool,
    },
    /// Write one JSON line per recorded task, for a classifier: task id,
    /// repo, kind, objective, write scope and acceptance, with no file
    /// contents. greenlift links no model; the orchestrator labels the
    /// export and `import-task-types` reads the labels back
    #[command(name = "export-tasks")]
    ExportTasks {
        /// The file to create (mode 0600, through a temporary file in its
        /// directory, then renamed), or `-` for stdout
        #[arg(long)]
        out: PathBuf,
    },
    /// Read classified task types, one JSON line each
    /// (`{"task_id": ..., "task_type": ...}`), and store them as
    /// `classified`. Every row is checked first: a file with an unknown
    /// task id or type is refused whole (exit 2, each bad row printed as
    /// `<file>:<line>: <reason>`) and writes nothing. A declared type is
    /// never overwritten, and importing the same file again changes nothing
    #[command(name = "import-task-types")]
    ImportTaskTypes {
        /// The file of labels
        file: PathBuf,
    },
    /// Write a described set of runs (JSON lines; an optional first line
    /// `{"seed_schema": 1}`) into a NEW ledger, so `greenlift report` can be
    /// checked against known counts. Refused (exit 2) unless
    /// `GREENLIFT_STATE_DIR` names a directory other than the default one with
    /// no ledger file in it; a bad file is refused whole, each bad line
    /// printed as `<file>:<line>: <reason>`, and nothing is written. The
    /// ledger appears complete or not at all
    #[command(name = "seed")]
    Seed {
        /// The seed file, or `-` for stdin
        file: PathBuf,
        /// Print `{"seeded": <n>, "ledger": <path>}` on stdout
        #[arg(long)]
        json: bool,
    },
    /// Record a ground-truth verdict on a review-rejected replay trial:
    /// `pass` when the source work has the same defect the review found
    /// (the typed-research gate then counts the trial as accepted), `fail`
    /// when it does not. Refused (exit 2, nothing written) for an unknown
    /// trial, a trial that was not rejected, an empty note, or a trial
    /// already judged the other way; the same verdict again is a no-op
    #[command(name = "judge-trial")]
    JudgeTrial {
        /// The trial to judge
        trial_id: String,
        /// The verdict
        #[arg(long, value_enum)]
        verdict: JudgeVerdict,
        /// The evidence, e.g. which source commit has the same defect
        #[arg(long)]
        note: String,
        /// Print the verdict as JSON
        #[arg(long)]
        json: bool,
    },
}

// The `--state` values of `greenlift native session-state`. A mirror of
// `session_state::State`, so that `greenlift-programme` needs no `clap`.
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum SessionStateArg {
    Working,
    Idle,
    Waiting,
    Ended,
}

impl From<SessionStateArg> for greenlift_programme::programme::session_state::State {
    fn from(arg: SessionStateArg) -> Self {
        match arg {
            SessionStateArg::Working => Self::Working,
            SessionStateArg::Idle => Self::Idle,
            SessionStateArg::Waiting => Self::Waiting,
            SessionStateArg::Ended => Self::Ended,
        }
    }
}

/// The verdicts `greenlift dataset judge-trial` takes.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum JudgeVerdict {
    Pass,
    Fail,
}

#[derive(Subcommand)]
pub(crate) enum TrustCommand {
    /// The grant key, the repository, where machine.toml is, and every
    /// command a grant would authorize. Writes nothing unless
    /// --mark-reported is given.
    Show {
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Record a pending change to the commands as reported, so the
        /// next `trust show` no longer returns it; for the caller that
        /// tells the person
        #[arg(long = "mark-reported")]
        mark_reported: bool,
    },
    /// Trust this repository once, in machine.toml (`[trust_repos]`): every
    /// policy of it is then admitted, a change to its commands warns. With
    /// the deprecated --key, record a legacy grant for the current policy
    /// alone. Never reads stdin; refused when --key is not the current
    /// policy's.
    Grant {
        /// Deprecated: the key `greenlift trust show` printed, for a legacy
        /// grant of this exact policy. Omit it to trust the repository.
        #[arg(long)]
        key: Option<String>,
        /// Who reviewed the commands
        #[arg(long = "reviewed-by")]
        reviewed_by: String,
        /// What was reviewed
        #[arg(long)]
        note: Option<String>,
        /// Who asked the person: `cli` (typed in a shell) or `plugin`
        #[arg(long, value_enum, default_value_t = GrantSource::Cli)]
        source: GrantSource,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Review the holdouts the store declares for this repository, with
    /// their confirmation state (new, changed, confirmed or shadowed), the
    /// complete declaration and the diffs against the confirmed snapshot.
    /// With --accept, confirm one holdout, only at the exact --sha and
    /// --fingerprint the review printed; a store that moved since is refused.
    Holdouts {
        /// The holdout to confirm
        #[arg(long, requires_all = ["sha", "fingerprint"])]
        accept: Option<String>,
        /// The store commit the review printed
        #[arg(long, requires = "accept")]
        sha: Option<String>,
        /// The fingerprint the review printed
        #[arg(long, requires = "accept")]
        fingerprint: Option<String>,
        /// Who asked the person: `cli` (typed in a shell) or `plugin`
        #[arg(long, value_enum, default_value_t = GrantSource::Cli)]
        source: GrantSource,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum GrantSource {
    Cli,
    Plugin,
}

impl GrantSource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            GrantSource::Cli => "cli",
            GrantSource::Plugin => "plugin",
        }
    }
}

/// What a `greenlift trust grant` trusts: the repository once (ADR-0007), or
/// one exact policy through the deprecated `--key`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GrantScope {
    Repository,
    Legacy,
}

impl GrantScope {
    fn as_str(self) -> &'static str {
        match self {
            GrantScope::Repository => "repository",
            GrantScope::Legacy => "legacy",
        }
    }
}

/// Exit 0 acknowledges; non-zero asks the plugin to retry.
#[derive(Subcommand)]
pub(crate) enum NativeCommand {
    /// Mint the session's decide nonce and print it (ADR-0004); with
    /// `--end`, forget it. The plugin calls this at session start and end
    DecideNonce {
        #[arg(long)]
        session: String,
        #[arg(long)]
        end: bool,
    },
    /// Append one line to the session's own state file, as its hook sees a
    /// change (fleet-orchestrator t26): `working`, `idle`, `waiting` with
    /// `--kind` (a Notification's type, or `question`), or `ended`
    SessionState {
        #[arg(long)]
        session: String,
        #[arg(long, value_enum)]
        state: SessionStateArg,
        /// What a `waiting` session waits for; only valid with `--state waiting`
        #[arg(long)]
        kind: Option<String>,
        /// The session's working directory, when the hook knows it
        #[arg(long)]
        cwd: Option<String>,
    },
    /// Confirm the session's ticket lease before a tool call (ADR-0122):
    /// exit 0 to go on, 26 when another holder has it, 27 when the shared
    /// state did not answer for a tick launch, 28 when it was lost but the
    /// session has a terminal
    LeaseFence {
        #[arg(long)]
        session: String,
        /// The session's working directory: its repository keys the ticket
        #[arg(long)]
        cwd: String,
    },
    /// The session's plugin is alive
    Hello {
        #[arg(long)]
        session: String,
    },
    /// The plugin spawned the dispatch's agent
    Bound {
        #[arg(long)]
        dispatch: String,
        #[arg(long)]
        agent: String,
    },
    /// The dispatch's agent ended; `{"agent", "status", "usage", "answer"}`
    /// on stdin
    Stopped {
        #[arg(long)]
        dispatch: String,
    },
    /// The dispatch's agent finished a turn; `{"agent", "turns", "usage",
    /// "message_ids"}` on stdin, the usage cumulative over the dispatch.
    /// Books only what the ledger does not hold yet for the dispatch
    Usage {
        #[arg(long)]
        dispatch: String,
    },
    /// Cancel one run, from the session that started it. A run with no
    /// live driver is marked cancelled at once, from any session; a run
    /// with a live driver of another session is refused (11)
    Cancel {
        /// The run
        #[arg(long)]
        run: String,
        /// The Claude Code session id asking; required, so a session never
        /// cancels another's live run
        #[arg(long)]
        session: Option<String>,
    },
    /// Print a run's timeline as one JSON object: phases, decisions, cost,
    /// outcome and the last 40 lines of check output
    Status {
        /// The run; the latest on this machine when omitted
        #[arg(long)]
        run: Option<String>,
        /// Every run started from this Claude Code session id, newest
        /// first (at most 20), as {"runs":[...]}
        #[arg(long, conflicts_with = "run")]
        session: Option<String>,
    },
    /// A task contract on stdin, validated and saved under the
    /// repository's `.greenlift/tasks/`; prints the path `greenlift run --task`
    /// takes. What the plugin's run tool calls with the model's contract.
    Contract {
        /// Print the path relative to the current directory (`../` steps
        /// up to the repository root, then `.greenlift/tasks/<hash>.json`),
        /// so the driver's argv names no directory a worker's
        /// `pkill -f <path>` could match
        #[arg(long)]
        relative: bool,
    },
    /// What the session router needs to decide (SPEC §30): mode, tiers,
    /// capability table, rates, priors, pins, checks, hold-out and seed,
    /// as one JSON object. Reads only; never creates the ledger
    #[command(name = "router-state")]
    RouterState {
        /// The Claude Code session id
        #[arg(long)]
        session: String,
    },
    /// What amont's pre-push gate stamped on the repository's current tree
    /// (SPEC §30), as JSON: `{"stamped":false}` when there is no stamp.
    /// Reads only; exits non-zero only when git or the directory fails
    #[command(name = "gate-stamp")]
    GateStamp {
        /// The repository
        #[arg(long)]
        cwd: PathBuf,
    },
    /// The session router's records on stdin (decisions, usage,
    /// reassessments, tasks), written in one transaction; 2 when the
    /// payload is invalid, and then nothing is written
    #[command(name = "router-observe")]
    RouterObserve,
    /// Ingest greenbelay's plan-review outcomes ledger: label each
    /// reviewer clean, miss or unknown into the greenlift ledger. Refuses
    /// (3) a ledger that is a symlink, not ours, or open to group or
    /// other; never writes machine.toml
    #[command(name = "review-outcome")]
    ReviewOutcome {
        /// The outcomes ledger (default: greenbelay's, under the Claude
        /// config directory; amont-agent's while greenbelay's is absent)
        #[arg(long)]
        ledger: Option<PathBuf>,
        /// Where the repositories' docs/plans live (default:
        /// $GREENBELAY_PLAN_ROOT, then $AMONT_AGENT_PLAN_ROOT, else
        /// ~/Developer/Perso)
        #[arg(long)]
        plan_root: Option<PathBuf>,
        /// Print the labels that would be assigned; write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Record the person's routing envelope in machine.toml (SPEC §30),
    /// or with `--off` remove it and record that routing is off. Run by
    /// the plugin after its own question; typed in a shell it is recorded
    /// as unattributed
    #[command(name = "router-envelope")]
    RouterEnvelope {
        /// Who granted it (or turned routing off)
        #[arg(long)]
        by: String,
        /// The highest exploration rate allowed, 0 to 1
        #[arg(
            long = "epsilon-max",
            required_unless_present = "off",
            conflicts_with = "off"
        )]
        epsilon_max: Option<f64>,
        /// Turn routing off: remove the envelope, and keep `greenlift install`
        /// from recording it again
        #[arg(long)]
        off: bool,
        /// `plugin-ask` when the plugin asked the person
        #[arg(long, value_enum)]
        source: Option<RouterSource>,
    },
    /// Record the person's automatic-promotion grant in machine.toml
    /// (`[learning] auto_promote`, SPEC §17), or with `--off` remove it and
    /// record that promotion is off. Run by the plugin after its own
    /// question; typed in a shell it is recorded as unattributed
    #[command(name = "learning-envelope")]
    LearningEnvelope {
        /// Who granted it (or turned automatic promotion off)
        #[arg(long)]
        by: String,
        /// Turn automatic promotion off and keep the installer from
        /// recording it again
        #[arg(long)]
        off: bool,
        /// `plugin-ask` when the plugin asked the person
        #[arg(long, value_enum)]
        source: Option<RouterSource>,
    },
}

/// Who wrote a session-routing record: only the plugin's own question
/// is attributed (`greenlift install` attributes its own write).
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum RouterSource {
    #[value(name = "plugin-ask")]
    PluginAsk,
}

/// The raw text of `GREENLIFT_AUTO_PRUNE_DAYS`, `None` when unset. The one
/// reader: a value that is not UTF-8 is kept lossily, so it parses as
/// invalid rather than as unset.
pub(crate) fn read_auto_prune_env() -> Option<String> {
    std::env::var_os(greenlift::prune::AUTO_PRUNE_DAYS_ENV)
        .map(|raw| raw.to_string_lossy().into_owned())
}

pub(crate) fn router_source(source: Option<RouterSource>) -> greenlift_routing::router::Source {
    match source {
        Some(RouterSource::PluginAsk) => greenlift_routing::router::Source::PluginAsk,
        None => greenlift_routing::router::Source::Cli,
    }
}

/// A programme's slug as the claim commands name it. A path to the
/// programme (`docs/programmes/<slug>`, absolute, relative or with a trailing
/// slash) is reduced to its slug, so a path and a slug name one claim key; any
/// other separator-bearing or dot-only text is a usage error (exit 2).
fn programme_slug(text: &str) -> Result<String, String> {
    let trimmed = text.trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    let slug = match parts.as_slice() {
        [one] => *one,
        [.., "docs", "programmes", last] => *last,
        _ => {
            return Err(format!(
                "{text:?} is not a programme slug: give the slug, or a path ending in docs/programmes/<slug>"
            ))
        }
    };
    if slug.is_empty() || slug == "." || slug == ".." {
        return Err(format!(
            "{text:?} is not a programme slug: a slug is one name, not empty, \".\" or \"..\""
        ));
    }
    Ok(slug.to_string())
}

/// `next --from <repo>:<slug>`, the slug half reduced as [`programme_slug`].
fn programme_from(text: &str) -> Result<String, String> {
    match text.split_once(':') {
        Some((repo, slug)) if !repo.is_empty() && !slug.is_empty() => {
            Ok(format!("{repo}:{}", programme_slug(slug)?))
        }
        _ => Err(format!("--from {text}: expected <repo>:<slug>")),
    }
}

/// `--since` of `report runs`: a date (`2026-11-08`, read as UTC
/// midnight) or an RFC3339 time, normalised to RFC3339 in UTC, so the
/// ledger's text comparison and the echoed `since` see one form. Anything
/// else is a usage error (exit 2), never a silently wrong window.
fn parse_since(text: &str) -> Result<String, String> {
    // chrono reads `2026-11-8` as a date too; only the canonical spelling
    // is one, since the ledger compares text.
    if let Some(day) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|day| day.format("%Y-%m-%d").to_string() == text)
    {
        if let Some(midnight) = day.and_hms_opt(0, 0, 0) {
            return Ok(midnight.and_utc().to_rfc3339());
        }
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .map(|at| at.with_timezone(&chrono::Utc).to_rfc3339())
        .map_err(|_| format!("expected a date like 2026-11-08 or an RFC3339 time, got {text:?}"))
}

#[derive(Subcommand)]
pub(crate) enum ReportCommand {
    /// When each run started and ended, and for how many hours, as one
    /// JSON document another tool joins on
    ///
    /// Read-only: it opens the ledger for reading, imports no usage and
    /// runs none of `report`'s other sections. Options go after `runs`:
    /// `greenlift report runs --json --since 2026-11-08`.
    Runs {
        /// Inclusive lower bound: a date (2026-11-08, UTC midnight) or an
        /// RFC3339 time; default the start of the current month, UTC
        #[arg(long, value_parser = parse_since)]
        since: Option<String>,
        /// The only output form; required
        #[arg(long, required = true)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum UsageCommand {
    /// Import orchestration usage from Claude Code session transcripts
    /// (SPEC §11): every session that is the `root_session` of at least
    /// one run, unless `--session` narrows it to one. Idempotent —
    /// importing the same session twice inserts nothing the second time.
    Import {
        /// Import exactly this session instead of every session on
        /// record as a run's root
        #[arg(long)]
        session: Option<String>,
        /// Where Claude Code session transcripts live, instead of
        /// `~/.claude/projects` (or `$CLAUDE_CONFIG_DIR/projects`)
        #[arg(long = "projects-dir")]
        projects_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum RecipeCommand {
    /// List every recipe the repository's greenlift.toml declares (SPEC
    /// §26). Read-only: nothing here replays or evaluates anything.
    List,
    /// Show every revision of one recipe (SPEC §26). Read-only.
    Show {
        /// The recipe's name
        name: String,
    },
    /// Compare a candidate `greenlift.toml`'s recipes against the
    /// repository's own, field by field, and report whether
    /// `route::validate_candidate` would admit it (SPEC §26). Read-only:
    /// nothing here grants, replays, evaluates or writes anything.
    Diff {
        /// Path to the candidate `greenlift.toml`
        candidate: PathBuf,
    },
    /// Read the settled trials for a candidate recipe and report a paired
    /// comparison against the incumbent (SPEC §25). Reads and reports
    /// only: nothing here promotes, writes a policy, or issues a grant.
    Evaluate {
        /// Path to the candidate `greenlift.toml`, admitted through the same
        /// boundary a learner's proposal is (route::validate_candidate)
        candidate: PathBuf,
    },
    /// Add a candidate's new recipe revision(s) to the repository's
    /// `greenlift.toml`, only when the recomputed comparison clears every
    /// gate (SPEC §27). Prints by default; `--write` appends the text.
    /// Never grants trust and never runs anything.
    Promote {
        /// Path to the candidate `greenlift.toml`
        candidate: PathBuf,
        /// Append the fragment(s) to greenlift.toml instead of printing
        #[arg(long)]
        write: bool,
    },
    /// Restore the revision below the effective one by appending a new
    /// revision that repeats it (SPEC §27). Needs no evaluation. Prints
    /// by default; `--write` appends the text. Never grants trust.
    Rollback {
        /// The recipe's name
        name: String,
        /// Append the fragment to greenlift.toml instead of printing
        #[arg(long)]
        write: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum FeedbackOutcome {
    /// Merged and unchanged
    Accepted,
    /// Needed corrections; magnitude and evidence recorded where available
    Corrected,
    /// Backed out
    Reverted,
    /// A later user-reported regression was confirmed
    Regression,
    /// The accepted candidate was abandoned for reasons unrelated to its
    /// quality and never shipped. Takes it out of the accepted count.
    NotShipped,
}

impl From<FeedbackOutcome> for greenlift_policy::outcome::OutcomeKind {
    fn from(outcome: FeedbackOutcome) -> Self {
        match outcome {
            FeedbackOutcome::Accepted => Self::AcceptedUnchanged,
            FeedbackOutcome::Corrected => Self::Corrected,
            FeedbackOutcome::Reverted => Self::Reverted,
            FeedbackOutcome::Regression => Self::ConfirmedRegression,
            FeedbackOutcome::NotShipped => Self::NeverShipped,
        }
    }
}

/// What a person answered `greenlift decide` with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum DecideAnswer {
    /// The candidate is approved. Refused while the run's verification
    /// still carries gaps — a waiver is a policy or contract change, not
    /// a CLI flag.
    Approve,
    /// The candidate is rejected.
    Reject,
    /// The task is being revised; `--successor` names the run that
    /// carries the revision, if one exists yet.
    Revise,
    /// A decision was recorded that is neither an approval, a rejection
    /// nor a revision.
    Decided,
    /// The run is abandoned rather than answered further.
    Abandon,
    /// A person finished and merged specific work — the candidate this
    /// run's own worktree carried, whether the run ended on its own
    /// (terminal) or is still waiting on a person — for a reason
    /// unrelated to the work itself. `decided` resolves a question and
    /// says nothing about whether code shipped; `salvaged` is a person's
    /// acceptance of that specific candidate. `--candidate` is required,
    /// and the run's own reason for stopping is kept, not replaced.
    Salvaged,
    /// The run stopped for a review it could not have (`review_over_budget`,
    /// `review_unavailable`): review the same candidate in parts, one
    /// reviewer dispatch per part. Records a successor intent, a `kind:
    /// verify` of this run's candidate with `review: parts`; refused, before
    /// any intent, when a single file exceeds the review budget or more than
    /// 8 parts would be needed. On a patch within the budget it is one part,
    /// a retry of the review.
    ReviewParts,
}

impl DecideAnswer {
    fn resolution(self) -> Reason {
        match self {
            Self::Approve => Reason::DecisionApproved,
            Self::Reject => Reason::DecisionRejected,
            Self::Revise => Reason::DecisionRevised,
            Self::Decided => Reason::DecisionRecorded,
            Self::Abandon => Reason::DecisionAbandoned,
            Self::Salvaged => Reason::DecisionSalvaged,
            // The answer is a revision of the run: its successor reviews.
            Self::ReviewParts => Reason::DecisionRevised,
        }
    }

    /// The terminal state a person's answer assigns (SPEC §9): approval
    /// accepts, every other answer ends the run without one. Matched
    /// directly over `DecideAnswer`, not the much larger `Reason`, so a
    /// sixth answer added to this enum without a case here does not
    /// compile — the property `decide_answers_every_variant_assigns_a_projected_status`
    /// exercises.
    fn terminal_state(self) -> State {
        match self {
            Self::Approve => State::Accepted,
            Self::Reject | Self::Revise | Self::Decided | Self::Abandon | Self::ReviewParts => {
                State::Cancelled
            }
            Self::Salvaged => State::AcceptedByPerson,
        }
    }
}

/// The argv that asks clap for the help `args` wanted, when an unknown
/// argument stopped the parse and `-h` or `--help` stands before any `--`
/// (cli.help.help-and-version: `greenlift --bogus --help` is someone asking
/// how to use us). It keeps the subcommand path the words name and drops
/// everything else, so clap prints the same help it prints for
/// `greenlift <path> --help`. A word that names no subcommand is skipped, which
/// also skips a flag's value.
fn help_argv(args: &[std::ffi::OsString]) -> Option<Vec<std::ffi::OsString>> {
    use clap::CommandFactory;
    let mut command = Cli::command();
    let mut argv = vec![args.first()?.clone()];
    let mut wants_help = false;
    for arg in args.iter().skip(1) {
        let Some(word) = arg.to_str() else { continue };
        match word {
            "--" => break,
            "-h" | "--help" => wants_help = true,
            _ if word.starts_with('-') => {}
            _ => {
                if let Some(sub) = command.find_subcommand(word).cloned() {
                    argv.push(arg.clone());
                    command = sub;
                }
            }
        }
    }
    wants_help.then(|| {
        argv.push("--help".into());
        argv
    })
}

/// `Cli::parse`, except that help wins over an unknown argument.
fn parse_cli() -> Cli {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(e) if e.kind() == clap::error::ErrorKind::UnknownArgument => {
            match help_argv(&args).map(Cli::try_parse_from) {
                Some(Err(help)) if help.kind() == clap::error::ErrorKind::DisplayHelp => {
                    help.exit()
                }
                _ => e.exit(),
            }
        }
        Err(e) => e.exit(),
    }
}

pub(crate) fn main() {
    let cli = parse_cli();
    // Before anything runs, or prints: `--protocol` takes stdout over.
    let channel = match open_protocol(&cli.command) {
        Ok(channel) => channel,
        Err(e) => {
            eprintln!("greenlift: {e}");
            std::process::exit(exit_code(&e.outcome()));
        }
    };
    // A panic's message is written to fd 2, which `--protocol` points at
    // the mirror's pipe; the channel is closed (the pipe drained into the
    // real stderr and `events.jsonl`) before the panic carries on, so the
    // message is never lost to an exit that beat the mirror thread.
    let dispatched =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(cli.command)));
    let outcome = match dispatched {
        Ok(Ok(outcome)) => {
            // A stdout write that failed for a reason other than a closed
            // pipe left the reader truncated output: an otherwise-0 exit is
            // 1, and the protocol channel is told the same (f125).
            let outcome = ctx::settle_stdout(outcome);
            if channel.is_some() {
                announce_unstarted(outcome, None);
            }
            outcome
        }
        Ok(Err(e)) => {
            ctx::say(format_args!("greenlift: {e}"));
            if channel.is_some() {
                announce_unstarted(e.outcome(), Some(&e));
            }
            e.outcome()
        }
        Err(panic) => {
            if let Some(channel) = channel {
                channel.close();
            }
            std::panic::resume_unwind(panic);
        }
    };
    if let Some(channel) = channel {
        channel.close();
    }
    std::process::exit(exit_code(&outcome));
}

/// The `migrate` command: the CLI's writers around [`greenlift::migrate::run`].
fn migrate_command(request: greenlift::migrate::Request) -> Result<CliOutcome, CliError> {
    struct Writers;
    impl greenlift::migrate::Sink for Writers {
        fn out(&mut self, line: &str) {
            ctx::quiet_stdout(format_args!("{line}"), ctx::LineEnd::Newline);
        }
        fn err(&mut self, line: &str) {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{line}"); // a closed stderr has no reader left to tell; the exit code still says how it ended
        }
    }
    let home = greenlift_core::paths::home_dir().map_err(|e| CliError::Usage {
        detail: e.to_string(),
    })?;
    let layout = greenlift::migrate::Layout::under(&home).with_env(&|name| std::env::var_os(name));
    let ended = greenlift::migrate::run(
        &layout,
        &request,
        &|name| std::env::var_os(name),
        &mut Writers,
    );
    Ok(match ended {
        greenlift::migrate::Ended::Done => CliOutcome::Accepted,
        greenlift::migrate::Ended::StepFailed => CliOutcome::OperationalFailure,
        greenlift::migrate::Ended::Usage => CliOutcome::InvalidInput,
        greenlift::migrate::Ended::Refused => CliOutcome::Blocked,
    })
}

/// Route one parsed invocation to its handler. Every handler returns the
/// same pair, so the exit code is decided in exactly one place.
// holds-until: 2027-01-06 — one match arm per subcommand; a split is its own refactor
pub(crate) fn dispatch(command: Command) -> Result<CliOutcome, CliError> {
    match command {
        Command::Doctor {
            json,
            effort_template,
        } => {
            if effort_template {
                doctor_effort_template_command()
            } else {
                error_object_under_json(Format::from_json_flag(json), doctor_command(json))
            }
        }
        Command::Hook { probe, record } => match (probe, record) {
            (true, Some(dir)) => hook_command(&dir),
            (false, None) => Ok(hook_respond_command()),
            (true, None) => Err(CliError::Usage {
                detail: "hook --probe: needs --record <dir>".into(),
            }),
            (false, Some(_)) => Err(CliError::Usage {
                detail: "hook --record: needs --probe".into(),
            }),
        },
        Command::Init {
            detect,
            json,
            write,
            command,
        } => {
            if detect {
                init_detect_command(json, write, command.as_deref())
            } else {
                init_command()
            }
        }
        Command::Plan { task, revise, json } => {
            let format = if json {
                PlanFormat::Json
            } else {
                PlanFormat::Text
            };
            plan_command(&task, revise.as_deref(), format)
        }
        Command::Run {
            task,
            intent,
            revise,
            protocol,
            workspace,
        } => {
            let host = std::env::var("GREENLIFT_HOST").ok();
            let permission_mode = std::env::var("GREENLIFT_PERMISSION_MODE").ok();
            // Read once, then gone from this process before the run spawns
            // any child: no check, hook or stamp of the run inherits the
            // plugin's session mode (ADR-0016). A non-UTF-8 value reads as
            // absent, so it is never a bypass. The only thread already
            // running is `--protocol`'s stderr mirror, which reads its pipe
            // and never the environment. Edition 2024 makes this `unsafe`:
            // that invariant is its SAFETY argument.
            std::env::remove_var("GREENLIFT_PERMISSION_MODE");
            let origin = greenlift_core::native::RunOrigin {
                protocol,
                host: host.as_deref(),
                permission_mode: permission_mode.as_deref(),
            };
            let source = match (&task, &intent) {
                (Some(task), None) => RunSource::Task(task),
                (None, Some(intent)) => RunSource::Intent(intent),
                _ => {
                    return Err(CliError::Usage {
                        detail: "run: name exactly one of --task and --intent".into(),
                    })
                }
            };
            run_command(source, revise.as_deref(), &origin, workspace.as_deref())
        }
        Command::Native { cmd } => native_command(cmd),
        Command::FindSession { name, json } => {
            find_session::find_session_command(&name, programme::Format::from_json_flag(json))
        }
        Command::Quiet { cmd } => quiet_command(cmd),
        Command::Trust { cmd } => {
            let json = match &cmd {
                TrustCommand::Show { json, .. }
                | TrustCommand::Grant { json, .. }
                | TrustCommand::Holdouts { json, .. } => *json,
            };
            error_object_under_json(Format::from_json_flag(json), trust_command(cmd))
        }
        Command::Status { run_id } => status_command(run_id.as_deref()),
        Command::Explain { run_id } => explain_command(&run_id),
        Command::Wait {
            cmd: WaitCommand::Run { run_id, wait, json },
        } => wait::run_command(&run_id, wait, json),
        Command::Resume {
            run_id,
            retire,
            worker_stopped,
            all: _,
            no_prune,
            log,
            prune_runs,
            write,
        } => match (log, prune_runs, run_id) {
            (Some(log), _, _) => resume_logged(&log),
            (None, Some(days), _) => prune_runs_command(days, Prune::from_flag(write)),
            (None, None, Some(run_id)) => resume_command(
                &run_id,
                Retire::from_flag(retire),
                WorkerStopped::from_flag(worker_stopped),
            ),
            (None, None, None) => retire_all_command(AutoPruneChoice::from_flag(no_prune)),
        },
        Command::Report {
            cmd: Some(ReportCommand::Runs { since, json: _ }),
            ..
        } => {
            // `--json` is required here, so the contract's object always applies.
            error_object_under_json(Format::Json, report_runs_command(since.as_deref()))
        }
        Command::Report {
            since,
            json,
            by,
            no_import,
            cmd: None,
        } => error_object_under_json(
            Format::from_json_flag(json),
            report_command(since.as_deref(), json, by, no_import),
        ),
        Command::Counter { days, json } => {
            let format = Format::from_json_flag(json);
            error_object_under_json(format, counter::counter_command(days, format))
        }
        Command::Usage { cmd } => match cmd {
            UsageCommand::Import {
                session,
                projects_dir,
            } => usage_import_command(session.as_deref(), projects_dir.as_deref()),
        },
        Command::Dataset { cmd } => match cmd {
            DatasetCommand::Build => dataset_build_command(),
            DatasetCommand::ExportTasks { out } => export_tasks_command(&out),
            DatasetCommand::ImportTaskTypes { file } => import_task_types_command(&file),
            DatasetCommand::Seed { file, json } => {
                let output = if json {
                    SeedOutput::Json
                } else {
                    SeedOutput::Human
                };
                seed_command(&file, output)
            }
            DatasetCommand::JudgeTrial {
                trial_id,
                verdict,
                note,
                json,
            } => judge_trial_command(&trial_id, verdict, &note, json),
            DatasetCommand::Replay {
                task,
                recipe,
                dry_run,
                design,
                protocol,
            } => {
                let host = std::env::var("GREENLIFT_HOST").ok();
                // A replay never runs as a bypass session (ADR-0016).
                let origin = greenlift_core::native::RunOrigin {
                    protocol,
                    host: host.as_deref(),
                    permission_mode: None,
                };
                replay_command(&task, &recipe, dry_run, design.as_deref(), &origin)
            }
        },
        Command::Recipe { cmd } => match cmd {
            RecipeCommand::List => recipe_list_command(),
            RecipeCommand::Show { name } => recipe_show_command(&name),
            RecipeCommand::Diff { candidate } => recipe_diff_command(&candidate),
            RecipeCommand::Evaluate { candidate } => recipe_evaluate_command(&candidate),
            RecipeCommand::Promote { candidate, write } => {
                recipe_promote_command(&candidate, AmendMode::from_flag(write))
            }
            RecipeCommand::Rollback { name, write } => {
                recipe_rollback_command(&name, AmendMode::from_flag(write))
            }
        },
        Command::Train => train_command(),
        Command::Evaluate { artifact } => evaluate_command(&artifact),
        Command::Promote { artifact_id } => promote_command(&artifact_id),
        Command::Learn { cmd } => match cmd {
            LearnCommand::Cycle {
                if_due,
                json,
                log,
                quiet,
            } => error_object_under_json(
                Format::from_json_flag(json),
                learn_cycle_command(if_due, json, log.as_deref(), quiet),
            ),
            LearnCommand::Last { json } => learn_last_command(json),
        },
        Command::Router { cmd } => match cmd {
            RouterCommand::ExportClassifier { out, since } => {
                export_classifier_command(&out, since.as_deref())
            }
        },
        Command::Rollback { json } => rollback_command(json),
        Command::Feedback {
            run_id,
            task,
            outcome,
            candidate,
            magnitude,
            evidence,
            actor,
            note,
            json,
            proof_stdin,
        } => feedback_command(FeedbackRequest {
            run_id,
            task,
            outcome,
            candidate,
            magnitude,
            evidence,
            actor,
            note,
            json,
            proof_stdin,
        }),
        Command::Install {
            claude,
            git,
            watcher,
            hooks,
            write,
            user,
        } => install_targets(&InstallArgs {
            claude,
            git,
            watcher,
            write,
            user,
            targets: Targets::from_flag(hooks),
        }),
        Command::Uninstall {
            claude,
            watcher,
            hooks,
            write,
            user,
        } => uninstall_targets(&InstallArgs {
            claude,
            git: false,
            watcher,
            write,
            user,
            targets: Targets::from_flag(hooks),
        }),
        Command::Coordinator { cmd } => coordinator_command(cmd),
        Command::Decide {
            run_id,
            answer,
            actor,
            person_quote,
            json,
            proof_stdin,
            note,
            successor,
            criterion,
            candidate,
            widen_scope,
            successor_contract,
            rerun_verify,
        } => decide_command(DecideRequest {
            widen_scope,
            rerun_verify,
            successor_contract: successor_contract.as_deref(),
            run_id: &run_id,
            answer,
            actor: &actor,
            person_quote: person_quote.as_deref(),
            note: note.as_deref(),
            successor: successor.as_deref(),
            criterion: criterion.as_deref(),
            candidate: candidate.as_deref(),
            json,
            proof_stdin,
        }),
        Command::Orchestrator { cmd } => orchestrator::orchestrator_command(&cmd),
        Command::Migrate {
            dry_run,
            revert,
            repos,
        } => migrate_command(greenlift::migrate::Request {
            mode: if dry_run {
                greenlift::migrate::Mode::DryRun
            } else {
                greenlift::migrate::Mode::Apply
            },
            action: match revert {
                Some(steps) => greenlift::migrate::Action::Revert { steps },
                None => greenlift::migrate::Action::Migrate { repos },
            },
        }),
        Command::Slots {
            once,
            ascii,
            width,
            height,
        } => slots::slots_command(slots::SlotsArgs {
            once,
            ascii,
            width,
            height,
        }),
        Command::Programme { cmd } => match cmd {
            ProgrammeCommand::List {
                root,
                json,
                no_fetch,
            } => programme_list_command(
                root.as_deref(),
                Format::from_json_flag(json),
                Fetch::from_no_fetch_flag(no_fetch),
            ),
            ProgrammeCommand::MergeMap {
                base,
                ours,
                theirs,
                path,
                marker_size,
                base_label,
                ours_label,
                theirs_label,
            } => programme_merge_map_command(&MergeMapArgs {
                base: &base,
                ours: &ours,
                theirs: &theirs,
                path: &path,
                marker_size,
                base_label: base_label.as_deref(),
                ours_label: ours_label.as_deref(),
                theirs_label: theirs_label.as_deref(),
            }),
            ProgrammeCommand::NextId { dir } => programme_next_id_command(&dir),
            ProgrammeCommand::Frontier {
                dir,
                all,
                json,
                no_fetch,
            } => programme_frontier_command(
                &dir,
                Listing::from_all_flag(all),
                Format::from_json_flag(json),
                Fetch::from_no_fetch_flag(no_fetch),
            ),
            ProgrammeCommand::Bump {
                ticket,
                why,
                by,
                root,
                json,
            } => programme_bump_command(&ProgrammeBumpArgs {
                ticket: &ticket,
                why: why.as_deref(),
                by: by.as_deref(),
                root: root.as_deref(),
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Unbump { ticket, why, by } => {
                programme_unbump_command(&ticket, why.as_deref(), by.as_deref())
            }
            ProgrammeCommand::Bumps { root, json } => {
                programme_bumps_command(root.as_deref(), Format::from_json_flag(json))
            }
            ProgrammeCommand::Graph {
                dir,
                once,
                ascii,
                width,
                height,
                no_fetch,
            } => programme_graph_command(ProgrammeGraphArgs {
                dir,
                once,
                ascii,
                width,
                height,
                fetch: Fetch::from_no_fetch_flag(no_fetch),
            }),
            ProgrammeCommand::Show {
                dir,
                json,
                no_fetch,
            } => programme_show_command(
                &dir,
                Format::from_json_flag(json),
                Fetch::from_no_fetch_flag(no_fetch),
            ),
            ProgrammeCommand::Waits {
                action:
                    WaitsCommand::Refresh {
                        dir,
                        no_fetch,
                        json,
                        ..
                    },
            } => programme_waits_refresh_command(
                &dir.as_deref()
                    .map_or(RefreshTarget::All, RefreshTarget::Dir),
                Fetch::from_no_fetch_flag(no_fetch),
                Format::from_json_flag(json),
            ),
            ProgrammeCommand::Check {
                dir,
                json,
                no_fetch,
                with_ref,
            } => programme_check_command(
                &dir,
                Format::from_json_flag(json),
                Fetch::from_no_fetch_flag(no_fetch),
                with_ref.as_deref(),
            ),
            ProgrammeCommand::NewTicket(NewTicketCli {
                slug,
                name,
                kind,
                mode,
                due,
                blocked_by,
                dir,
                remote,
            }) => programme_new_ticket_command(&ProgrammeNewTicketArgs {
                slug: &slug,
                name: &name,
                kind: &kind,
                mode: &mode,
                due: due.as_deref(),
                blocked_by: &blocked_by,
                dir: dir.as_deref(),
                remote: remote.as_deref(),
            }),
            ProgrammeCommand::FileInbox(FileInboxCli {
                dir,
                slug,
                remote,
                all,
                dry_run,
                json,
            }) => programme_file_inbox_command(&ProgrammeFileInboxArgs {
                dir: dir.as_deref(),
                slug: &slug,
                remote: remote.as_deref(),
                claimants: ProgrammeClaimants::from_all_flag(all),
                mode: ProgrammeRunMode::from_dry_run_flag(dry_run),
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::RenameTicket(RenameTicketCli {
                slug,
                ticket,
                name,
                dir,
                remote,
            }) => programme_rename_ticket_command(&ProgrammeRenameTicketArgs {
                slug: &slug,
                ticket: &ticket,
                name: name.as_deref(),
                dir: dir.as_deref(),
                remote: remote.as_deref(),
            }),
            ProgrammeCommand::Ids(IdsCli {
                slug,
                dir,
                remote,
                json,
                null,
            }) => programme_ids_command(&ProgrammeIdsArgs {
                slug: &slug,
                dir: dir.as_deref(),
                remote: remote.as_deref(),
                format: Format::from_json_flag(json),
                nul_records: null,
            }),
            ProgrammeCommand::Claim {
                slug,
                id,
                dir,
                session,
                steal,
            } => programme_claim_command(
                &slug,
                &id,
                dir.as_deref(),
                session.as_deref(),
                greenlift_programme::programme::claim::Contest::from_steal_flag(steal),
            ),
            ProgrammeCommand::Relaunch {
                slug,
                id,
                dir,
                session,
            } => programme_relaunch_command(&ProgrammeRelaunchArgs {
                slug: &slug,
                id: &id,
                dir: dir.as_deref(),
                session: session.as_deref(),
            }),
            ProgrammeCommand::Launch {
                slug,
                id,
                dir,
                driver,
                model,
                budget_cap,
                permission_mode,
                actor,
                cluster,
                detach,
                json,
            } => programme_launch_command(&ProgrammeLaunchArgs {
                slug: &slug,
                id: &id,
                dir: dir.as_deref(),
                driver: driver.as_deref(),
                model: model.as_deref(),
                budget_cap: budget_cap.as_deref(),
                permission_mode: &permission_mode,
                runs: match (cluster, actor) {
                    (true, _) => ProgrammeRuns::Cluster,
                    (false, true) => ProgrammeRuns::Actor,
                    (false, false) => ProgrammeRuns::Here,
                },
                detach,
                format: Format::from_json_flag(json),
                retry: None,
            }),
            ProgrammeCommand::Launches {
                slug,
                dir,
                driver,
                prune,
                no_fetch,
                json,
            } => programme_launches_command(&ProgrammeLaunchesArgs {
                slug: &slug,
                dir: dir.as_deref(),
                driver: driver.as_deref(),
                prune,
                fetch: Fetch::from_no_fetch_flag(no_fetch),
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Follow {
                session,
                cwd,
                exit_file,
                pid,
                label,
            } => match (exit_file, pid, label) {
                (Some(exit_file), Some(pid), Some(label)) => programme_follow_resumed_command(
                    &session,
                    cwd.as_deref(),
                    &exit_file,
                    pid,
                    &label,
                ),
                _ => programme_follow_command(&session, cwd.as_deref()),
            },
            ProgrammeCommand::ClosePane { pane } => programme_close_pane_command(&pane),
            ProgrammeCommand::Wait {
                slug,
                id,
                dir,
                wait,
                json,
            } => programme_wait_command(
                &slug,
                &id,
                dir.as_deref(),
                wait,
                Format::from_json_flag(json),
            ),
            ProgrammeCommand::Watch {
                slug,
                all: _,
                dir,
                end_dead,
                resume,
                json,
            } => programme_watch_command(&ProgrammeWatchArgs {
                slug: slug.as_deref(),
                dir: dir.as_deref(),
                end_dead,
                resume,
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Capacity {
                dir,
                ready,
                bumped,
                no_cluster,
                json,
            } => programme_capacity_command(
                dir.as_deref(),
                ready,
                if bumped {
                    AskedFor::BumpedTicket
                } else {
                    AskedFor::Map
                },
                if no_cluster {
                    ClusterPool::Skip
                } else {
                    ClusterPool::List
                },
                Format::from_json_flag(json),
            ),
            ProgrammeCommand::Drive {
                slug,
                all: _,
                root,
                dir,
                no_fetch,
                dry_run,
                json,
            } => programme_drive_command(&ProgrammeDriveArgs {
                slug: slug.as_deref(),
                root: root.as_deref(),
                dir: dir.as_deref(),
                fetch: Fetch::from_no_fetch_flag(no_fetch),
                dry_run,
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Rearm {
                slug,
                all: _,
                from,
                to,
                ticket,
                held,
                rerun,
                dir,
                dry_run,
                json,
            } => programme_rearm_command(&ProgrammeRearmArgs {
                slug: slug.as_deref(),
                from: from.as_deref(),
                to: to.as_deref(),
                ticket: ticket.as_deref(),
                held,
                rerun,
                dir: dir.as_deref(),
                dry_run,
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Reap {
                slug,
                all: _,
                dir,
                root,
                dry_run,
                json,
            } => programme_reap_command(&ProgrammeReapArgs {
                slug: slug.as_deref(),
                dir: dir.as_deref(),
                root: root.as_deref(),
                effects: greenlift_programme::programme::Effects::from_dry_run(dry_run),
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Replay {
                slug,
                result,
                ticket,
                dir,
                json,
            } => programme_replay_command(&ProgrammeReplayArgs {
                slug: &slug,
                dir: dir.as_deref(),
                result: &result,
                ticket: ticket.as_deref(),
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Reclaim {
                root,
                dry_run,
                yes,
                json,
            } => programme_reclaim_command(&ProgrammeReclaimArgs {
                root: root.as_deref(),
                effects: greenlift_programme::programme::Effects::from_dry_run(dry_run),
                removals: if yes {
                    greenlift_programme::programme::reclaim::repository::Removals::Allowed
                } else {
                    greenlift_programme::programme::reclaim::repository::Removals::NotConfirmed
                },
                format: Format::from_json_flag(json),
            }),
            ProgrammeCommand::Stranded {
                repos,
                root,
                dry_run,
                yes,
                json,
                quiet,
                from_tick,
            } => programme_stranded_command(&ProgrammeStrandedArgs {
                repos: &repos,
                root: root.as_deref(),
                effects: greenlift_programme::programme::Effects::from_dry_run(dry_run),
                format: Format::from_json_flag(json),
                quiet,
                yes,
                from_tick,
            }),
            ProgrammeCommand::Repos { root, json, action } => match action {
                None => programme_repos_command(root.as_deref(), Format::from_json_flag(json)),
                Some(ReposAction::Clone { .. }) if json => Err(CliError::Usage {
                    detail: "`repos clone` has no --json output; its exit status says it".into(),
                }),
                Some(ReposAction::Clone { name }) => {
                    programme_repos_clone_command(root.as_deref(), &name)
                }
            },
            ProgrammeCommand::Tick {
                root,
                dry_run,
                quiet,
            } => programme_tick_command(&ProgrammeTickArgs {
                root: root.as_deref(),
                dry_run,
                quiet,
            }),
            ProgrammeCommand::Notify {
                dry_run,
                digest,
                quiet,
            } => programme_notify_command(&ProgrammeNotifyArgs {
                dry_run,
                digest: digest.as_deref(),
                quiet,
                caller: ProgrammeNotifyCaller::Command,
            }),
            ProgrammeCommand::Holders { json } => {
                programme_holders_command(Format::from_json_flag(json))
            }
            ProgrammeCommand::Release {
                slug,
                id,
                dir,
                session,
            } => programme_release_command(&slug, &id, dir.as_deref(), session.as_deref()),
            ProgrammeCommand::Session {
                session,
                previous: _,
                dir,
                json,
                no_fetch,
            } => programme_session_command(
                session.as_deref(),
                dir.as_deref(),
                Format::from_json_flag(json),
                Fetch::from_no_fetch_flag(no_fetch),
            ),
            ProgrammeCommand::Next {
                from,
                root,
                session,
                json,
            } => programme_next_command(
                from.as_deref(),
                root.as_deref(),
                session.as_deref(),
                Format::from_json_flag(json),
            ),
        },
        Command::Evidence { cmd } => match cmd {
            EvidenceCommand::Attach {
                run_id,
                path,
                tool,
                external_id,
                subject,
                criterion,
            } => evidence_attach_command(
                &run_id,
                &path,
                tool.as_deref(),
                external_id.as_deref(),
                subject.as_deref(),
                criterion.as_deref(),
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_state_mirror_follows_state() {
        use greenlift_programme::programme::session_state::State;
        for arg in SessionStateArg::value_variants() {
            let state = State::from(*arg);
            let name = arg.to_possible_value().map(|v| v.get_name().to_owned());
            assert_eq!(name.as_deref(), Some(state.as_str()));
        }
        // No wildcard: a new `State` variant breaks the build until the
        // mirror follows.
        let mirror = |state: State| match state {
            State::Working => SessionStateArg::Working,
            State::Idle => SessionStateArg::Idle,
            State::Waiting => SessionStateArg::Waiting,
            State::Ended => SessionStateArg::Ended,
        };
        for arg in SessionStateArg::value_variants() {
            assert_eq!(State::from(mirror(State::from(*arg))), State::from(*arg));
        }
    }

    #[test]
    fn a_resumed_follow_needs_all_three_flags() {
        let parse = |words: &[&str]| {
            let mut args = vec!["greenlift", "programme", "follow", "s"];
            args.extend_from_slice(words);
            Cli::try_parse_from(args).map(|_| ())
        };
        assert!(parse(&["--pid", "5"]).is_err());
        assert!(parse(&["--exit-file", "f", "--label", "x"]).is_err());
        assert!(parse(&["--exit-file", "f", "--label", "x", "--pid", "0"]).is_err());
        assert!(parse(&["--exit-file", "f", "--label", "x", "--pid", "5"]).is_ok());
    }

    /// Every `slug` argument under `programme` carries the parser (a new
    /// site without it fails here).
    #[test]
    fn every_programme_slug_argument_reduces_a_path() {
        use clap::CommandFactory;
        let mut seen = 0;
        let root = Cli::command();
        let programme = root.find_subcommand("programme").expect("programme");
        for sub in programme.get_subcommands() {
            for _ in sub.get_arguments().filter(|a| a.get_id() == "slug") {
                seen += 1;
                // A required option (`new-ticket --name`) gets a value too.
                let required: Vec<String> = sub
                    .get_opts()
                    .filter(|option| option.is_required_set())
                    .filter_map(|option| option.get_long())
                    .map(|long| format!("--{long}"))
                    .collect();
                let mut argv = vec!["greenlift", "programme", sub.get_name()];
                for positional in sub.get_positionals() {
                    argv.push(if positional.get_id() == "slug" {
                        "docs/programmes/x"
                    } else {
                        "v"
                    });
                }
                for flag in &required {
                    argv.extend([flag.as_str(), "v"]);
                }
                // `file-inbox` takes it as an option.
                if sub.get_opts().any(|option| option.get_id() == "slug") {
                    argv.extend(["--slug", "docs/programmes/x"]);
                }
                let matches = root
                    .clone()
                    .try_get_matches_from(&argv)
                    .unwrap_or_else(|e| panic!("{argv:?}: {e}"));
                let (_, programme_matches) = matches.subcommand().expect("programme");
                let (_, sub_matches) = programme_matches.subcommand().expect("sub");
                assert_eq!(
                    sub_matches.get_one::<String>("slug").map(String::as_str),
                    Some("x"),
                    "{}",
                    sub.get_name()
                );
            }
        }
        assert_eq!(seen, 15);
    }

    #[test]
    fn next_from_reduces_the_slug_half() {
        assert_eq!(
            programme_from("alpha:docs/programmes/p/").as_deref(),
            Ok("alpha:p")
        );
        assert_eq!(programme_from("alpha:p").as_deref(), Ok("alpha:p"));
        assert!(programme_from("alpha:a/b").is_err());
        assert!(programme_from("alpha").is_err());
    }

    #[test]
    fn a_programme_path_reduces_to_its_slug_and_other_paths_are_refused() {
        for (given, slug) in [
            ("p", "p"),
            ("docs/programmes/p", "p"),
            ("docs/programmes/p/", "p"),
            ("/r/alpha/docs/programmes/p", "p"),
            ("./docs/programmes/p", "p"),
            ("a/docs/programmes/p", "p"),
        ] {
            assert_eq!(programme_slug(given).as_deref(), Ok(slug), "{given}");
        }
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a//b",
            "docs/p",
            "docs/programmes/",
            "docs/programmes/..",
            "docs/programmes//x",
            "docs/programmes/x/y",
            "docs/programmes/x/map.md",
            "/",
        ] {
            assert!(programme_slug(bad).is_err(), "{bad:?}");
        }
    }
    use greenlift_ledger::Ledger;
    pub(crate) fn temp_ledger(label: &str) -> (Ledger, greenlift_core::test_support::TempDir) {
        // Through the shared helper, not a hand-rolled path: this one
        // built its own `greenlift-main-test-*` directory under the
        // per-user temp root with no guard at all, which is the fourth
        // creator this change had to find — and a grep for
        // `from("/tmp")` does not see it.
        let dir = greenlift_core::test_support::short_temp_dir(&format!("main-{label}"));
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger opens");
        (ledger, dir)
    }

    #[test]
    fn help_wins_over_an_unknown_argument() {
        let argv = |words: &[&str]| -> Vec<std::ffi::OsString> {
            std::iter::once("greenlift")
                .chain(words.iter().copied())
                .map(Into::into)
                .collect()
        };
        let kind = |words: &[&str]| {
            help_argv(&argv(words)).map(|a| Cli::try_parse_from(a).err().map(|e| e.kind()))
        };
        let help = Some(Some(clap::error::ErrorKind::DisplayHelp));
        assert_eq!(kind(&["--bogus", "--help"]), help);
        assert_eq!(kind(&["--bogus", "-h"]), help);
        assert_eq!(
            help_argv(&argv(&["coordinator", "status", "--bogus", "--help"])),
            Some(argv(&["coordinator", "status", "--help"]))
        );
        assert_eq!(
            kind(&["run", "--task", "t.json", "--bogus", "--help"]),
            help
        );
        // No help asked, or asked only after `--`: the usage error stands.
        assert_eq!(help_argv(&argv(&["--bogus-flag-for-probe"])), None);
        assert_eq!(help_argv(&argv(&["run", "--", "--help"])), None);
        assert_eq!(
            Cli::try_parse_from(argv(&["--bogus-flag-for-probe"]))
                .err()
                .map(|e| e.exit_code()),
            Some(2)
        );
    }

    #[test]
    fn the_native_flags_are_gone_and_the_native_callbacks_parse() {
        let parse_run = |args: &[&str]| {
            Cli::try_parse_from(["greenlift", "run", "--task", "t.json"].iter().chain(args))
        };
        assert!(parse_run(&["--protocol"]).is_ok());
        assert!(parse_run(&[]).is_ok());
        assert!(parse_run(&["--native"]).is_err());
        assert!(parse_run(&["--native-spawn-wait", "30"]).is_err());
        let parse = |args: &[&str]| Cli::try_parse_from(["greenlift", "native"].iter().chain(args));
        assert!(parse(&["hello", "--session", "s1"]).is_ok());
        assert!(parse(&["bound", "--dispatch", "d1", "--agent", "a1"]).is_ok());
        assert!(parse(&["bound", "--dispatch", "d1"]).is_err());
        assert!(parse(&["stopped", "--dispatch", "d1"]).is_ok());
        assert!(parse(&["status"]).is_ok());
        assert!(parse(&["status", "--run", "run-1"]).is_ok());
    }

    /// greenlift keeps no OS sandbox, so there is nothing for the flag to
    /// verify: it no longer parses.
    #[test]
    fn doctor_verify_sandbox_is_a_usage_error() {
        let parse = |args: &[&str]| Cli::try_parse_from(["greenlift", "doctor"].iter().chain(args));
        assert!(parse(&[]).is_ok());
        assert!(parse(&["--json"]).is_ok());
        assert!(parse(&["--verify-sandbox"]).is_err());
        assert!(parse(&["--json", "--verify-sandbox"]).is_err());
    }

    /// Walks every `DecideAnswer` and asserts the terminal state it
    /// assigns: `approve` accepts, `salvaged` reaches its own distinct
    /// accepted state, every other answer cancels. Matched directly over
    /// `DecideAnswer` in `terminal_state`, so a seventh variant added to
    /// that enum without a case there fails to compile this test along
    /// with everything else in the crate.
    #[test]
    fn decide_answers_every_variant_assigns_a_projected_status() {
        for answer in [
            DecideAnswer::Approve,
            DecideAnswer::Reject,
            DecideAnswer::Revise,
            DecideAnswer::Decided,
            DecideAnswer::Abandon,
            DecideAnswer::Salvaged,
            DecideAnswer::ReviewParts,
        ] {
            let expected = match answer {
                DecideAnswer::Approve => State::Accepted,
                DecideAnswer::Salvaged => State::AcceptedByPerson,
                DecideAnswer::Reject
                | DecideAnswer::Revise
                | DecideAnswer::Decided
                | DecideAnswer::Abandon
                | DecideAnswer::ReviewParts => State::Cancelled,
            };
            assert_eq!(answer.terminal_state(), expected, "{answer:?}");
        }
    }
}
