// Preflight's call that records where a run takes place (homelab-offload
// t40): root runs record one, package runs record none, and a failed ledger
// write never fails the run. The helper itself is tested beside it in
// `runner/placement.rs`; these tests pin the call.

use super::*;

fn placement_rows(fixture: &Fixture) -> Vec<String> {
    let ledger = rusqlite::Connection::open(fixture.dir.join("ledger.sqlite")).expect("ledger");
    let mut statement = ledger
        .prepare("SELECT run_id FROM run_placements ORDER BY run_id")
        .expect("prepare");
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .collect::<Result<Vec<_>, _>>()
        .expect("rows");
    rows
}

fn single_worker(fixture: &Fixture) -> (TaskContract, MockBackend) {
    let backend = MockBackend::new(|spec| {
        std::fs::write(spec.work_dir.join("src/added.rs"), "pub fn added() {}\n").expect("write");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    (fixture.contract(Review::Off), backend)
}

#[test]
fn a_root_run_records_its_place_at_preflight() {
    if !cfg!(unix) {
        return; // no load average to read elsewhere
    }
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let (contract, backend) = single_worker(&fixture);
    let outcome = fixture.execute(&contract, &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    assert_eq!(
        placement_rows(&fixture),
        vec![outcome.run_id.as_str().to_string()]
    );
    let placement = fixture
        .ledger
        .run_placement(&outcome.run_id)
        .expect("read")
        .expect("recorded");
    assert!(
        placement.line().starts_with("place laptop"),
        "{}",
        placement.line()
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_package_run_records_no_place_of_its_own() {
    if !cfg!(unix) {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let launches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let backend = package_worker(Arc::clone(&launches));
    let contract = decomposed_contract(&fixture, plan_json(false));
    let outcome = fixture.execute(&contract, &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let children = fixture
        .ledger
        .child_runs(&outcome.run_id)
        .expect("children");
    assert_eq!(children.len(), 2, "one child run per package");
    assert_eq!(
        placement_rows(&fixture),
        vec![outcome.run_id.as_str().to_string()],
        "only the root holds a place"
    );
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_failed_placement_write_does_not_fail_the_run() {
    if !cfg!(unix) {
        return; // no load average, so no write is attempted to fail
    }
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    rusqlite::Connection::open(fixture.dir.join("ledger.sqlite"))
        .expect("ledger")
        .execute_batch(
            "CREATE TRIGGER refuse_placement BEFORE INSERT ON run_placements
             BEGIN SELECT RAISE(ABORT, 'placement refused'); END;",
        )
        .expect("trigger");
    let (contract, backend) = single_worker(&fixture);
    let outcome = fixture.execute(&contract, &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "a refused placement write must not end the run: {outcome:?}"
    );
    assert_eq!(placement_rows(&fixture), Vec::<String>::new());
    std::fs::remove_dir_all(&fixture.dir).ok();
}
