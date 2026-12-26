//! `greenlift native usage` (SPEC §23), through the real binary: a dispatch's
//! cumulative usage is booked as a delta, once, whatever the order and the
//! number of callers.

use crate::common;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Output, Stdio};

use greenlift_core::ids::{DispatchId, RunId, TaskId};
use greenlift_core::test_support::short_temp_dir;
use greenlift_ledger::Ledger;
use greenlift_ledger::RoutedBy;

const BIN: &str = env!("CARGO_BIN_EXE_greenlift");
const DISPATCH: &str = "d-1";

struct World {
    _scratch: greenlift_core::test_support::TempDir,
    root: PathBuf,
    state: PathBuf,
    /// Released only after the scratch directory is gone, so the cap bounds
    /// live worlds, not finished ones.
    _permit: std::sync::Arc<common::WorldPermit>,
}

impl World {
    fn new(tag: &str) -> Self {
        Self::with_permit(tag, std::sync::Arc::new(common::WorldPermit::acquire(1)))
    }

    /// Builds a world under a permit the caller already holds, so a test
    /// with several worlds takes one `acquire(n)` for all of them.
    fn with_permit(tag: &str, permit: std::sync::Arc<common::WorldPermit>) -> Self {
        let scratch = short_temp_dir(&format!("nu-{tag}"));
        let root = scratch.to_path_buf();
        let state = root.join("state");
        std::fs::create_dir_all(&state).expect("state");
        let world = Self {
            _permit: permit,
            _scratch: scratch,
            state,
            root,
        };
        let ledger = world.ledger();
        let run = RunId::from_stored("run-u");
        ledger
            .insert_run(
                &run,
                "/repo",
                Some("s"),
                &TaskId::from_stored("run-u"),
                "rk",
            )
            .expect("run");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored(DISPATCH),
                &run,
                None,
                &serde_json::json!({ "kind": "initial", "model": "m" }),
                0,
                RoutedBy::RiskFloor,
            )
            .expect("dispatch");
        drop(ledger);
        world
    }

    fn ledger(&self) -> Ledger {
        Ledger::open(&self.state.join("ledger.sqlite")).expect("ledger")
    }

    fn usage(&self, stdin: Option<&str>) -> Output {
        let mut child = common::greenlift(BIN)
            .args(["native", "usage", "--dispatch", DISPATCH])
            .current_dir(&self.root)
            .env("GREENLIFT_STATE_DIR", &self.state)
            .env("GREENLIFT_CONFIG_DIR", self.root.join("cfg"))
            .env("HOME", &self.root)
            .env("USERPROFILE", &self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("greenlift runs");
        if let Some(text) = stdin {
            child
                .stdin
                .take()
                .expect("stdin")
                .write_all(text.as_bytes())
                .expect("write");
        }
        child.wait_with_output().expect("output")
    }

    fn booked_input(&self) -> i64 {
        let conn = rusqlite::Connection::open(self.state.join("ledger.sqlite")).expect("conn");
        conn.query_row(
            "SELECT COALESCE(SUM(input_tokens), 0) FROM usage_events WHERE run_id = 'run-u'",
            [],
            |row| row.get(0),
        )
        .expect("sum")
    }

    fn rows(&self) -> i64 {
        let conn = rusqlite::Connection::open(self.state.join("ledger.sqlite")).expect("conn");
        conn.query_row(
            "SELECT COUNT(*) FROM usage_events WHERE run_id = 'run-u'",
            [],
            |row| row.get(0),
        )
        .expect("count")
    }

    fn events(&self) -> String {
        std::fs::read_to_string(self.state.join("runs").join("run-u").join("events.jsonl"))
            .unwrap_or_default()
    }
}

fn report(input: u64, model: &str) -> String {
    serde_json::json!({
        "agent": "a-1",
        "turns": 1,
        "usage": { "input_tokens": input, "output_tokens": 1, "model": model },
        "message_ids": [format!("msg-{input}")],
    })
    .to_string()
}

#[test]
fn eight_concurrent_calls_with_shuffled_totals_book_exactly_the_final_total() {
    let world = World::new("conc");
    let totals = [30_u64, 80, 10, 100, 50, 20, 90, 60];
    std::thread::scope(|scope| {
        for total in totals {
            let world = &world;
            scope.spawn(move || {
                let output = world.usage(Some(&report(total, "m")));
                assert_eq!(output.status.code(), Some(0), "{output:?}");
            });
        }
    });
    assert_eq!(world.booked_input(), 100);
}

#[test]
fn a_lower_cumulative_books_nothing_and_the_same_one_twice_books_once() {
    let world = World::new("order");
    assert_eq!(world.usage(Some(&report(50, "m"))).status.code(), Some(0));
    assert_eq!(world.booked_input(), 50);
    assert_eq!(world.usage(Some(&report(20, "m"))).status.code(), Some(0));
    assert_eq!(world.booked_input(), 50);
    assert_eq!(world.usage(Some(&report(70, "m"))).status.code(), Some(0));
    assert_eq!(world.usage(Some(&report(70, "m"))).status.code(), Some(0));
    assert_eq!(world.booked_input(), 70);
    assert_eq!(world.rows(), 2);
}

#[test]
fn stopped_after_usage_books_only_the_remaining_delta() {
    let world = World::new("stopped");
    assert_eq!(world.usage(Some(&report(60, "m"))).status.code(), Some(0));
    let ledger = world.ledger();
    // What the runner books when `stopped` arrives (the runner's own path
    // is `runner::tests::stopped_after_per_turn_usage_books_only_the_rest_in_one_phase`):
    // the dispatch's whole usage, under the dispatch's own id.
    let template = greenlift_ledger::UsageEvent {
        event_id: DISPATCH.into(),
        run_id: RunId::from_stored("run-u"),
        attempt_id: None,
        parent_event_id: None,
        model: Some("m".into()),
        input_tokens: Some(100),
        output_tokens: Some(1),
        cache_read_tokens: None,
        cache_write_tokens: None,
        cost: None,
        cost_kind: greenlift_core::money::CostKind::EstimatedApiEquivalent,
        completeness: greenlift_core::money::CostCompleteness::Unknown,
        inclusive: false,
        at: ledger.now(),
        phase: None,
        duration_ms: None,
        requested_model: None,
        requested_effort: None,
        harness: None,
    };
    let delta = ledger
        .record_usage_delta(&template, &[], greenlift_ledger::Booking::Final)
        .expect("book")
        .expect("something new");
    assert_eq!(delta.input_tokens, Some(40));
    assert_eq!(
        delta.event_id, DISPATCH,
        "the final row carries the bare id"
    );
    assert_eq!(world.booked_input(), 100);
    assert!(ledger
        .record_usage_delta(&template, &[], greenlift_ledger::Booking::Final)
        .expect("book")
        .is_none());
}

#[test]
fn empty_stdin_exits_2_and_never_blocks() {
    let world = World::new("empty");
    let output = world.usage(Some(""));
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!output.stderr.is_empty());
    assert_eq!(world.rows(), 0);
}

/// The first cost event the world's run recorded.
fn cost_event(world: &World) -> serde_json::Value {
    world
        .events()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|line| line["event"]["kind"] == "cost")
        .expect("a cost event")["event"]
        .clone()
}

#[test]
fn a_turn_is_priced_from_the_built_in_list_and_a_machine_entry_wins() {
    // 100 input tokens and 1 output token at $2 and $10 per million.
    let world = World::new("built-in");
    let output = world.usage(Some(&report(100, "claude-sonnet-5-6")));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let event = cost_event(&world);
    assert_eq!(event["booked"], 210, "{event}");
    assert_eq!(event["completeness"], "estimated", "{event}");

    // The machine prices the same model at $1 for both.
    drop(world);
    let world = World::new("own-price");
    let config = world.root.join("cfg");
    std::fs::create_dir_all(&config).expect("config");
    std::fs::write(
        config.join("machine.toml"),
        "schema_version = 1\n[pricing]\nversion = \"mine\"\n[[pricing.models]]\n\
         ids = [\"claude-sonnet-5-6\"]\ninput = 1000000\noutput = 1000000\ncache_read = 0\n\
         cache_write_5m = 0\ncache_write_1h = 0\n",
    )
    .expect("machine.toml");
    let output = world.usage(Some(&report(100, "claude-sonnet-5-6")));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let event = cost_event(&world);
    assert_eq!(event["booked"], 101, "{event}");
}

#[test]
fn a_session_import_prices_from_the_built_in_list() {
    let world = World::new("import");
    let projects = world.root.join("projects");
    std::fs::create_dir_all(projects.join("-slug")).expect("projects");
    std::fs::write(
        projects.join("-slug").join("s.jsonl"),
        serde_json::json!({
            "type": "assistant",
            "timestamp": "2026-12-22T10:00:00Z",
            "message": {
                "id": "msg-i",
                "model": "claude-sonnet-5-6",
                "usage": { "input_tokens": 100, "output_tokens": 1, "cache_read_input_tokens": 0 },
            },
        })
        .to_string(),
    )
    .expect("transcript");
    let output = common::greenlift(BIN)
        .args(["usage", "import", "--session", "s", "--projects-dir"])
        .arg(&projects)
        .current_dir(&world.root)
        .env("GREENLIFT_STATE_DIR", &world.state)
        .env("GREENLIFT_CONFIG_DIR", world.root.join("cfg"))
        .env("HOME", &world.root)
        .env("USERPROFILE", &world.root)
        .output()
        .expect("greenlift runs");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let conn = rusqlite::Connection::open(world.state.join("ledger.sqlite")).expect("conn");
    let row: (Option<i64>, Option<String>) = conn
        .query_row(
            "SELECT cost_micros, pricing_version FROM orchestration_usage",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("one row");
    assert_eq!(row.0, Some(210));
    assert_eq!(row.1.as_deref(), Some("greenlift built-in 2026-12-24"));
}

#[test]
fn an_unpriced_model_is_named_in_the_cost_event_with_a_clean_short_name() {
    let world = World::new("unpriced");
    let model = format!("evil\u{1b}[31m{}\u{7}", "x".repeat(80));
    let output = world.usage(Some(&report(5, &model)));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let events = world.events();
    let line = events
        .lines()
        .find(|line| line.contains("\"kind\":\"cost\""))
        .expect("a cost event");
    let event: serde_json::Value = serde_json::from_str(line).expect("json");
    let reason = event["event"]["unpriced_reason"]
        .as_str()
        .expect("a reason");
    assert!(!reason.chars().any(char::is_control), "{reason:?}");
    let name = reason.split(" has no ").next().expect("name");
    assert!(name.starts_with("evil"), "{name}");
    assert!(name.chars().count() <= 40, "{name}");
}

#[test]
fn a_model_reported_without_token_fields_books_an_unknown_cost_not_zero() {
    let world = World::new("tokenless");
    let tokenless = serde_json::json!({
        "agent": "a-1",
        "turns": 1,
        "usage": { "model": "m" },
        "message_ids": ["msg-t"],
    })
    .to_string();
    assert_eq!(world.usage(Some(&tokenless)).status.code(), Some(0));
    let events = world.events();
    let cost: serde_json::Value = events
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|line| line["event"]["kind"] == "cost")
        .expect("a cost event");
    assert!(cost["event"]["booked"].is_null(), "{cost}");
    assert_eq!(cost["event"]["completeness"], "unknown", "{cost}");
}
