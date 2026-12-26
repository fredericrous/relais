// -- kind: verify (docs/plans/2026-10-14-runs-survive-a-loaded-machine.md
// A1, A2, A3) -----------------------------------------------------------
//
// A source run produces a candidate; a second run, `kind: verify`, applies
// that candidate to the current base without a worker.

use std::sync::atomic::AtomicUsize;
use std::sync::Mutex;

use greenlift_verify::verify::Receipt;

use super::*;

/// The number of worker launches a backend saw.
fn launches() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

/// A source run that removes `src/main.rs`, accepted: its candidate is what
/// the tests verify. Returns its id and its receipt.
pub(super) fn accepted_source(fixture: &Fixture) -> (RunId, Receipt) {
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let backend = conditional_worker("greenlift task");
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
    else {
        panic!("the source run is accepted");
    };
    (run_id, *receipt)
}

/// Move the repository's `HEAD` on: the verify run's target base differs
/// from the base the candidate was made against.
fn commit_file(fixture: &Fixture, path: &str, content: &str) {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(fixture.repo.join(parent)).expect("mkdir");
    }
    std::fs::write(fixture.repo.join(path), content).expect("write");
    git(&fixture.repo, &["add", "-A"]);
    git(&fixture.repo, &["commit", "-q", "-m", "move the target on"]);
}

fn verify_contract(source: &RunId, index: Option<u32>) -> TaskContract {
    let mut candidate = serde_json::json!({ "run": source.as_str() });
    if let Some(index) = index {
        candidate["index"] = serde_json::json!(index);
    }
    TaskContract::from_json_str(
        &serde_json::json!({
            "schema_version": 1,
            "kind": "verify",
            "objective": "Verify the candidate on the current base",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "candidate": candidate,
            "acceptance": ["the profile's checks pass"],
            "verification_profile": "profile",
            "review": "off",
        })
        .to_string(),
    )
    .expect("a verify contract")
}

fn repo_key_of(fixture: &Fixture) -> String {
    repo_key(&greenlift_verify::repo::identity(&fixture.repo))
}

/// A run row of the fixture's repository (or another's), left in the state
/// the test chooses.
fn recorded_run(fixture: &Fixture, repo_key: &str, end: Option<State>) -> RunId {
    let run = fixture.ids.run_id().expect("a run id");
    let task = derive_task_id(repo_key, run.as_str());
    fixture
        .ledger
        .insert_typed_run(
            &run,
            &fixture.repo.to_string_lossy(),
            None,
            &task,
            repo_key,
            None,
        )
        .expect("run row");
    if let Some(end) = end {
        let moved = fixture
            .ledger
            .transition_if(
                State::Prepared,
                &Transition {
                    run_id: run.clone(),
                    attempt_id: None,
                    from_state: Some(State::Prepared),
                    to_state: end,
                    reason: Reason::BlockedPreflight.as_str().into(),
                    detail: None,
                    at: fixture.ledger.now(),
                },
            )
            .expect("transition");
        assert!(moved);
    }
    run
}

fn blocked_by(outcome: RunOutcome) -> (RunId, Reason, String) {
    match outcome {
        RunOutcome {
            run_id,
            terminal: Terminal::BlockedBy { reason, detail },
        } => (run_id, reason, detail),
        other => panic!("expected a candidate block, got {other:?}"),
    }
}

#[test]
fn a_clean_verify_dispatches_no_worker_and_persists_the_resolved_candidate() {
    let fixture = Fixture::new();
    let (source, source_receipt) = accepted_source(&fixture);
    let source_base = source_receipt.base_sha.clone();
    commit_file(&fixture, "README.md", "unrelated\n");
    let target_base = git(&fixture.repo, &["rev-parse", "HEAD"])
        .trim()
        .to_string();
    assert_ne!(source_base, target_base);

    let seen = launches();
    let backend = counting_worker(Arc::clone(&seen));
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = fixture.execute(&verify_contract(&source, None), &repo, &backend)
    else {
        panic!("a clean candidate whose checks pass is accepted");
    };
    assert_eq!(seen.load(Ordering::SeqCst), 0, "no worker was dispatched");
    assert_eq!(fixture.ledger.dispatch_count(&run_id).expect("count"), 0);
    assert_eq!(receipt.attempts, 1);

    // The six fields, resolved once.
    let patch = std::fs::read(
        fixture
            .artifacts
            .join(source.as_str())
            .join("candidate-1.patch"),
    )
    .expect("the source's patch");
    let resolved = receipt.candidate.clone().expect("the receipt carries it");
    assert_eq!(resolved.source_run, source.as_str());
    assert_eq!(resolved.index, 1);
    assert_eq!(resolved.candidate_commit, source_receipt.candidate_sha);
    assert_eq!(
        resolved.patch_sha256,
        greenlift_core::ids::sha256_hex(&patch)
    );
    assert_eq!(resolved.source_base_sha, source_base);
    assert_eq!(resolved.target_base_sha, target_base);
    // ... persisted in `candidate_inputs` ...
    assert_eq!(
        fixture.ledger.candidate_input(&run_id).expect("read"),
        Some(resolved.clone())
    );
    // ... and on the receipt file.
    let written: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fixture.artifacts.join(run_id.as_str()).join("receipt.json"))
            .expect("receipt.json"),
    )
    .expect("json");
    assert_eq!(written["candidate"]["source_run"], source.as_str());
    assert_eq!(written["candidate"]["patch_sha256"], resolved.patch_sha256);

    // The conflict test's event-log assertion is not vacuous: a run that
    // reaches the baseline does write this step.
    let events =
        std::fs::read_to_string(fixture.artifacts.join(run_id.as_str()).join("events.jsonl"))
            .expect("events");
    assert!(events.contains("\"name\":\"baseline\""), "{events}");

    // The candidate really is applied: the merge result has the source's
    // deletion and the target's new file.
    let tree = git(
        &fixture.repo,
        &["ls-tree", "-r", "--name-only", &receipt.candidate_sha],
    );
    assert!(tree.contains("README.md"), "{tree}");
    assert!(!tree.contains("src/main.rs"), "{tree}");

    // `report` counts it as its own kind.
    let report =
        greenlift_report::report::runs_report(&fixture.ledger, "1970-01-01", None).expect("report");
    assert_eq!(report.runs.iter().filter(|run| run.verify).count(), 1);
    assert!(report.render().contains("verify runs: 1 of 2"));
    assert!(report
        .runs
        .iter()
        .any(|run| run.run_id == run_id.as_str() && run.verify));
    assert!(report
        .runs
        .iter()
        .any(|run| run.run_id == source.as_str() && !run.verify));
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_verify_whose_check_fails_ends_failed_without_a_repair() {
    let fixture = Fixture::new();
    let (source, _) = accepted_source(&fixture);
    commit_file(&fixture, "README.md", "unrelated\n");

    let seen = launches();
    let backend = counting_worker(Arc::clone(&seen));
    // The candidate removes src/main.rs; this check wants it.
    let repo = fixture.repo_policy(vec![sh("test -f src/main.rs")], 3);
    let outcome = fixture.execute(&verify_contract(&source, Some(1)), &repo, &backend);
    let RunOutcome {
        run_id,
        terminal: Terminal::Failed { detail },
    } = outcome
    else {
        panic!("a failed check ends the run failed, got {outcome:?}");
    };
    assert!(detail.contains("no worker was dispatched"), "{detail}");
    assert_eq!(seen.load(Ordering::SeqCst), 0, "no repair, no escalation");
    assert_eq!(
        fixture.ledger.attempt_count(&run_id).expect("attempts"),
        1,
        "one verified attempt and nothing after it"
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_conflicting_candidate_is_blocked_before_the_baseline() {
    let fixture = Fixture::new();
    let (source, _) = accepted_source(&fixture);
    // The target changed the file the candidate deleted.
    commit_file(
        &fixture,
        "src/main.rs",
        "fn main() { println!(\"moved\"); }\n",
    );

    let marker = fixture.dir.join("baseline-ran");
    let seen = launches();
    let backend = counting_worker(Arc::clone(&seen));
    let repo = fixture.repo_policy(vec![sh(&format!("touch {}", marker.display()))], 3);
    let (run_id, reason, detail) =
        blocked_by(fixture.execute(&verify_contract(&source, None), &repo, &backend));
    assert_eq!(reason, Reason::CandidateDoesNotApply);
    assert!(detail.contains("src/main.rs"), "names the files: {detail}");
    assert!(!marker.exists(), "no baseline command ran");
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    let events =
        std::fs::read_to_string(fixture.artifacts.join(run_id.as_str()).join("events.jsonl"))
            .expect("events");
    assert!(
        !events.contains("\"name\":\"baseline\""),
        "the run never reached the baseline: {events}"
    );
    assert_eq!(
        fixture.ledger.run_status(&run_id).expect("status"),
        Some(State::Blocked)
    );
    // The resolved candidate is on record even though the run ended.
    assert!(fixture
        .ledger
        .candidate_input(&run_id)
        .expect("read")
        .is_some());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_patch_changed_after_validation_ends_candidate_digest_mismatch() {
    let fixture = Fixture::new();
    let (source, _) = accepted_source(&fixture);
    commit_file(&fixture, "README.md", "unrelated\n");
    let latest = fixture
        .artifacts
        .join(source.as_str())
        .join("candidate-latest.patch");
    // The baseline step comes after validation and before the candidate is
    // applied: it is where the file changes. The base is deferred
    // (ADR-0013), so nothing runs there; the change is made by a reader
    // of the run's own events as the step is announced.
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    struct TamperAtBaseline {
        patch: PathBuf,
    }
    impl std::io::Write for TamperAtBaseline {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let line = String::from_utf8_lossy(buf);
            if line.contains("\"name\":\"baseline\"") && line.contains("deferred") {
                let mut file = std::fs::OpenOptions::new().append(true).open(&self.patch)?;
                file.write_all(b"tampered\n")?;
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let wire = Wire::to(TamperAtBaseline {
        patch: latest.clone(),
    });
    let seen = launches();
    let backend = counting_worker(Arc::clone(&seen));
    let (run_id, reason, detail) = blocked_by(fixture.execute_on(
        wire,
        None,
        &verify_contract(&source, None),
        &repo,
        &backend,
    ));
    assert_eq!(reason, Reason::CandidateDigestMismatch, "{detail}");
    assert!(detail.contains("candidate-latest.patch"), "{detail}");
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert_eq!(
        fixture.ledger.run_status(&run_id).expect("status"),
        Some(State::Blocked)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_source_that_has_not_ended_is_refused() {
    let fixture = Fixture::new();
    let running = recorded_run(&fixture, &repo_key_of(&fixture), None);
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = counting_worker(launches());
    let (_, reason, detail) =
        blocked_by(fixture.execute(&verify_contract(&running, None), &repo, &backend));
    assert_eq!(reason, Reason::CandidateSourceRunning, "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_source_without_a_candidate_or_without_its_commit_is_missing() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = counting_worker(launches());

    // A run that ended before it produced anything.
    let empty = recorded_run(&fixture, &repo_key_of(&fixture), Some(State::Blocked));
    let (_, reason, detail) =
        blocked_by(fixture.execute(&verify_contract(&empty, None), &repo, &backend));
    assert_eq!(reason, Reason::CandidateMissing, "{detail}");
    assert!(detail.contains("no candidate"), "{detail}");

    // A run nobody recorded.
    let (_, reason, _) = blocked_by(fixture.execute(
        &verify_contract(&RunId::from_stored("run-never-recorded"), None),
        &repo,
        &backend,
    ));
    assert_eq!(reason, Reason::CandidateMissing);

    // A run whose commit object is gone from the repository.
    let (source, receipt) = accepted_source(&fixture);
    git(
        &fixture.repo,
        &[
            "update-ref",
            "-d",
            &workspace::candidate_ref(source.as_str(), 1),
        ],
    );
    git(
        &fixture.repo,
        &["reflog", "expire", "--expire=now", "--all"],
    );
    git(&fixture.repo, &["gc", "--prune=now", "-q"]);
    assert!(!workspace::commit_exists(
        &fixture.repo,
        &receipt.candidate_sha
    ));
    let (_, reason, detail) =
        blocked_by(fixture.execute(&verify_contract(&source, None), &repo, &backend));
    assert_eq!(reason, Reason::CandidateMissing, "{detail}");
    assert!(detail.contains(&receipt.candidate_sha), "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_source_from_another_repository_is_refused() {
    let fixture = Fixture::new();
    let foreign = recorded_run(&fixture, "another-repository-key", Some(State::Accepted));
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = counting_worker(launches());
    let (_, reason, detail) =
        blocked_by(fixture.execute(&verify_contract(&foreign, None), &repo, &backend));
    assert_eq!(reason, Reason::CandidateForeignRepo, "{detail}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

/// Resolution rewrites a ref that was lost, from the commit the ledger
/// recorded: the ref is a convenience, the ledger is the identity.
#[test]
fn resolution_applies_the_recorded_commit_and_rewrites_a_lost_ref() {
    let fixture = Fixture::new();
    let (source, receipt) = accepted_source(&fixture);
    let name = workspace::candidate_ref(source.as_str(), 1);
    git(&fixture.repo, &["update-ref", "-d", &name]);
    commit_file(&fixture, "README.md", "unrelated\n");
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let backend = counting_worker(launches());
    let outcome = fixture.execute(&verify_contract(&source, None), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    assert_eq!(
        git(&fixture.repo, &["rev-parse", &name]).trim(),
        receipt.candidate_sha,
        "the ref names the recorded commit again"
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

/// While a run that has not ended references a candidate, a reap leaves its
/// ref and patch file alone; once that run ends they are released.
#[test]
fn a_pinned_candidate_survives_release_while_its_consumer_is_running() {
    let fixture = Fixture::new();
    let (source, receipt) = accepted_source(&fixture);
    let consumer = recorded_run(&fixture, &repo_key_of(&fixture), None);
    fixture
        .ledger
        .record_candidate_input(
            &consumer,
            &greenlift_core::contract::ResolvedCandidate {
                source_run: source.as_str().to_string(),
                index: 1,
                candidate_commit: receipt.candidate_sha.clone(),
                patch_sha256: "0".repeat(64),
                source_base_sha: receipt.base_sha.clone(),
                target_base_sha: receipt.base_sha.clone(),
            },
        )
        .expect("pin");
    let source_dir = fixture.artifacts.join(source.as_str());
    let name = workspace::candidate_ref(source.as_str(), 1);

    let kept =
        crate::reap::release_candidates(&fixture.ledger, &fixture.repo, &source, &source_dir)
            .expect("release");
    assert!(
        kept.refs_removed.is_empty() && kept.patches_removed.is_empty(),
        "{kept:?}"
    );
    assert!(kept.kept.contains(&name), "{kept:?}");
    assert!(git(&fixture.repo, &["rev-parse", "--verify", &name]).trim() == receipt.candidate_sha);
    assert!(source_dir.join("candidate-1.patch").is_file());
    assert!(source_dir.join("candidate-latest.patch").is_file());

    // The consumer ends: nothing holds the candidate any more.
    let moved = fixture
        .ledger
        .transition_if(
            State::Prepared,
            &Transition {
                run_id: consumer.clone(),
                attempt_id: None,
                from_state: Some(State::Prepared),
                to_state: State::Failed,
                reason: Reason::BehavioralFailure.as_str().into(),
                detail: None,
                at: fixture.ledger.now(),
            },
        )
        .expect("end the consumer");
    assert!(moved);
    let released =
        crate::reap::release_candidates(&fixture.ledger, &fixture.repo, &source, &source_dir)
            .expect("release");
    assert_eq!(released.refs_removed, vec![name.clone()]);
    assert!(!source_dir.join("candidate-1.patch").exists());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

// -- from_candidate on kind: change (A4) ---------------------------------

/// The contract of a change that continues from `source`'s candidate.
fn continue_contract(source: &RunId) -> TaskContract {
    TaskContract::from_json_str(
        &serde_json::json!({
            "schema_version": 1,
            "kind": "change",
            "objective": "Carry on from the earlier candidate",
            "base_ref": "HEAD",
            "write_scope": ["src/**"],
            "from_candidate": { "run": source.as_str() },
            "acceptance": ["the profile's checks pass"],
            "verification_profile": "profile",
            "review": "off",
        })
        .to_string(),
    )
    .expect("a from_candidate contract")
}

/// A source run whose candidate rewrites `src/main.rs`, accepted.
fn rewriting_source(fixture: &Fixture) -> RunId {
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = MockBackend::new(|spec| {
        std::fs::write(
            spec.work_dir.join("src/main.rs"),
            "fn main() { /* candidate */ }\n",
        )
        .expect("the worker rewrites the file");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(_),
    } = fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
    else {
        panic!("the source run is accepted");
    };
    run_id
}

#[test]
fn a_conflicting_from_candidate_hands_the_merge_to_the_worker_and_refuses_the_snapshot_until_resolved(
) {
    let fixture = Fixture::new();
    let source = rewriting_source(&fixture);
    commit_file(
        &fixture,
        "src/main.rs",
        "fn main() { println!(\"target\"); }\n",
    );
    let target_base = git(&fixture.repo, &["rev-parse", "HEAD"])
        .trim()
        .to_string();

    // What each launch saw in its tree and its prompt.
    let seen: Arc<std::sync::Mutex<Vec<(String, String, String)>>> = Arc::default();
    let record = Arc::clone(&seen);
    let backend = MockBackend::new(move |spec| {
        let unmerged = git(&spec.work_dir, &["ls-files", "-u", "--", "src/main.rs"]);
        let file = std::fs::read_to_string(spec.work_dir.join("src/main.rs")).unwrap_or_default();
        let mut record = record.lock().expect("lock");
        record.push((spec.prompt.clone(), unmerged, file));
        // The first launch leaves the conflict alone; the second resolves.
        if record.len() == 2 {
            std::fs::write(
                spec.work_dir.join("src/main.rs"),
                "fn main() { /* both */ }\n",
            )
            .expect("resolve");
            git(&spec.work_dir, &["add", "src/main.rs"]);
        }
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = fixture.execute(&continue_contract(&source), &repo, &backend)
    else {
        panic!("the resolved candidate is accepted");
    };

    let seen = seen.lock().expect("lock");
    assert_eq!(seen.len(), 2, "one attempt refused, one repair");
    let (prompt, unmerged, file) = &seen[0];
    assert!(
        unmerged.contains("src/main.rs") && unmerged.lines().count() >= 2,
        "unmerged stages in the index: {unmerged}"
    );
    assert!(file.contains("<<<<<<<"), "markers in the file: {file}");
    assert!(prompt.contains("conflicts: [{"), "{prompt}");
    assert!(prompt.contains("\"path\":\"src/main.rs\""), "{prompt}");
    assert!(prompt.contains("\"ours\":\"target_base\""), "{prompt}");
    assert!(prompt.contains("\"theirs\":\"candidate\""), "{prompt}");
    assert!(prompt.contains("resolve these first"), "{prompt}");
    assert!(
        seen[1].0.contains("unresolved_conflict: src/main.rs"),
        "the repair is told why the first attempt was refused: {}",
        seen[1].0
    );
    assert!(seen[1].0.contains("resolve these first"));

    // The refused attempt is a failed attempt on record.
    let transitions = fixture.ledger.transitions(&run_id).expect("transitions");
    assert!(
        transitions.iter().any(|t| t
            .detail
            .as_ref()
            .is_some_and(|d| d.to_string().contains("unresolved_conflict: src/main.rs"))),
        "{transitions:?}"
    );
    // Patch and scope stay relative to the target base.
    assert_eq!(receipt.base_sha, target_base);
    let content = git(
        &fixture.repo,
        &["show", &format!("{}:src/main.rs", receipt.candidate_sha)],
    );
    assert_eq!(content, "fn main() { /* both */ }\n");
    assert_eq!(
        receipt.candidate.as_ref().map(|c| c.source_run.as_str()),
        Some(source.as_str())
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch fixture; a leftover directory is harmless
}

#[test]
fn a_timed_out_worker_that_leaves_a_conflict_unresolved_leaves_no_candidate() {
    let fixture = Fixture::new();
    let source = rewriting_source(&fixture);
    commit_file(
        &fixture,
        "src/main.rs",
        "fn main() { println!(\"target\"); }\n",
    );
    let backend = MockBackend::new(|_| MockOutcome {
        exit_code: Some(0),
        timed_out: true,
        timed_out_stop: Some(greenlift_policy::backend::TimedOutStop { agent: None }),
        usage: Some(usage(100)),
        ..Default::default()
    });
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let outcome = fixture.execute(&continue_contract(&source), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Interrupted { .. }),
        "{:?}",
        outcome.terminal
    );
    assert!(fixture
        .ledger
        .candidate_attempts(&outcome.run_id)
        .expect("candidates")
        .is_empty());
    let crash = fixture
        .ledger
        .transitions(&outcome.run_id)
        .expect("history")
        .into_iter()
        .find(|transition| transition.reason == "process_crash")
        .and_then(|transition| transition.detail)
        .expect("a process_crash detail");
    assert!(crash.get("candidate").is_none(), "{crash}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_clean_from_candidate_starts_with_the_candidate_applied_and_no_conflict_text() {
    let fixture = Fixture::new();
    let source = rewriting_source(&fixture);
    commit_file(&fixture, "README.md", "unrelated\n");
    let seen: Arc<std::sync::Mutex<Vec<(String, String)>>> = Arc::default();
    let record = Arc::clone(&seen);
    let backend = MockBackend::new(move |spec| {
        let file = std::fs::read_to_string(spec.work_dir.join("src/main.rs")).unwrap_or_default();
        record
            .lock()
            .expect("lock")
            .push((spec.prompt.clone(), file));
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let outcome = fixture.execute(&continue_contract(&source), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let seen = seen.lock().expect("lock");
    // Line endings normalised: a Windows git with `core.autocrlf` checks the
    // candidate's `\n` out as `\r\n`, which is still the candidate's file.
    assert_eq!(
        seen[0].1.replace("\r\n", "\n"),
        "fn main() { /* candidate */ }\n"
    );
    assert!(!seen[0].0.contains("resolve these first"), "{}", seen[0].0);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

// -- from_candidate read hints resolve in the merged tree ------------------

/// A source run whose candidate adds `src/parent_only.rs`, accepted.
fn creating_source(fixture: &Fixture) -> RunId {
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = MockBackend::new(|spec| {
        std::fs::write(spec.work_dir.join("src/parent_only.rs"), "// parent\n")
            .expect("the worker creates the file");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(_),
    } = fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
    else {
        panic!("the source run is accepted");
    };
    run_id
}

fn hinted_continue_contract(source: &RunId, hint: &str) -> TaskContract {
    let mut contract = continue_contract(source);
    contract.read_hints = vec![hint.into()];
    contract
}

fn manifest_of(fixture: &Fixture, run_id: &RunId) -> ContextManifest {
    serde_json::from_str(
        &std::fs::read_to_string(
            fixture
                .artifacts
                .join(run_id.as_str())
                .join("manifest.json"),
        )
        .expect("manifest"),
    )
    .expect("parses")
}

#[test]
fn a_from_candidate_hint_may_name_a_file_only_its_parent_created() {
    let fixture = Fixture::new();
    let source = creating_source(&fixture);
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = conditional_worker("greenlift task");
    let outcome = fixture.execute(
        &hinted_continue_contract(&source, "src/parent_only.rs"),
        &repo,
        &backend,
    );
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = outcome
    else {
        panic!("a parent-created hint resolves: {outcome:?}");
    };
    let manifest = manifest_of(&fixture, &run_id);
    assert_eq!(manifest.fingerprints.len(), 1);
    assert_eq!(manifest.fingerprints[0].path, "src/parent_only.rs");
    let source_candidate = receipt
        .candidate
        .as_ref()
        .expect("candidate")
        .candidate_commit
        .clone();
    let expected = git(
        &fixture.repo,
        &[
            "rev-parse",
            &format!("{source_candidate}:src/parent_only.rs"),
        ],
    );
    assert_eq!(manifest.fingerprints[0].blob, expected.trim());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_from_candidate_hint_hash_matches_the_merged_tree_after_the_target_advanced() {
    let fixture = Fixture::new();
    let source = creating_source(&fixture);
    commit_file(&fixture, "src/other.rs", "// target\n");
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = conditional_worker("greenlift task");
    let outcome = fixture.execute(&hinted_continue_contract(&source, "src"), &repo, &backend);
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = outcome
    else {
        panic!("{outcome:?}");
    };
    let manifest = manifest_of(&fixture, &run_id);
    let paths: Vec<&str> = manifest
        .fingerprints
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert!(
        paths.contains(&"src/parent_only.rs") && paths.contains(&"src/other.rs"),
        "the merged tree has both sides: {paths:?}"
    );
    let source_candidate = receipt
        .candidate
        .as_ref()
        .expect("candidate")
        .candidate_commit
        .clone();
    let expected = git(
        &fixture.repo,
        &[
            "rev-parse",
            &format!("{source_candidate}:src/parent_only.rs"),
        ],
    );
    let parent_only = manifest
        .fingerprints
        .iter()
        .find(|f| f.path == "src/parent_only.rs")
        .expect("fingerprinted");
    assert_eq!(parent_only.blob, expected.trim());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_conflicting_from_candidate_resolves_its_hints_against_the_prepared_conflict_tree() {
    let fixture = Fixture::new();
    let source = rewriting_source(&fixture);
    commit_file(
        &fixture,
        "src/main.rs",
        "fn main() { println!(\"target\"); }\n",
    );
    let target_blob = git(&fixture.repo, &["rev-parse", "HEAD:src/main.rs"]);
    let candidate_commit = fixture
        .ledger
        .latest_attempt_candidate(&source)
        .expect("reads")
        .expect("the source run has a candidate");
    let candidate_blob = git(
        &fixture.repo,
        &["rev-parse", &format!("{candidate_commit}:src/main.rs")],
    );
    // The blob of the conflicted file as the worker finds it at launch.
    let worker_blob: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let record = Arc::clone(&worker_blob);
    let backend = MockBackend::new(move |spec| {
        let mut record = record.lock().expect("lock");
        record.push(git(&spec.work_dir, &["hash-object", "src/main.rs"]));
        if record.len() == 1 {
            std::fs::write(
                spec.work_dir.join("src/main.rs"),
                "fn main() { /* both */ }\n",
            )
            .expect("resolve");
            git(&spec.work_dir, &["add", "src/main.rs"]);
        }
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let outcome = fixture.execute(
        &hinted_continue_contract(&source, "src/main.rs"),
        &repo,
        &backend,
    );
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(_),
    } = outcome
    else {
        panic!("{outcome:?}");
    };
    let manifest = manifest_of(&fixture, &run_id);
    assert_eq!(manifest.fingerprints.len(), 1);
    let hinted = manifest.fingerprints[0].blob.as_str();
    let conflicted = worker_blob.lock().expect("lock")[0].clone();
    assert_eq!(
        hinted,
        conflicted.trim(),
        "the hint is the conflict tree's file"
    );
    assert_ne!(hinted, target_blob.trim(), "not the target base's file");
    assert_ne!(hinted, candidate_blob.trim(), "not the candidate's file");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_change_without_from_candidate_still_blocks_on_a_hint_missing_at_base() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = conditional_worker("greenlift task");
    let mut contract = fixture.contract(Review::Off);
    contract.read_hints = vec!["src/parent_only.rs".into()];
    let outcome = fixture.execute(&contract, &repo, &backend);
    let RunOutcome {
        terminal: Terminal::Blocked { code, .. },
        ..
    } = outcome
    else {
        panic!("{outcome:?}");
    };
    assert_eq!(code, BlockCode::ReadHintUnresolvable);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

// -- successor intent: widen scope (A5) -----------------------------------

#[test]
fn a_widened_scope_verify_names_the_source_run_and_its_receipt_carries_the_delta() {
    use crate::runner::successor;
    use greenlift_ledger::DecisionAnswer;

    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    // A person answers this overflow: greenlift's small rule is off.
    repo.execution.widen_scope_small_max_files = 0;
    // The worker leaves the scope the contract declares (`src/**`).
    let backend = MockBackend::new(|spec| {
        std::fs::create_dir_all(spec.work_dir.join("docs")).expect("mkdir");
        std::fs::write(spec.work_dir.join("docs/extra.md"), "one\ntwo\n").expect("write");
        std::fs::write(
            spec.work_dir.join("src/main.rs"),
            "fn main() {}\n// edited\n",
        )
        .expect("write");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let RunOutcome {
        run_id: decided,
        terminal: Terminal::NeedsDecision { reason, detail },
    } = fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
    else {
        panic!("a write outside the scope waits on a person");
    };
    assert_eq!(reason, Reason::ScopeExceeded);
    // The decision text lists the out-of-scope path with +/- counts.
    assert!(detail.contains("docs/extra.md (+2/-0)"), "{detail}");

    // The recorded paths are the bare out-of-scope ones.
    let paths = successor::out_of_scope_paths(&fixture.ledger, &decided).expect("paths");
    assert_eq!(paths, vec!["docs/extra.md".to_string()]);

    // The widened contract: same contract, kind verify, this run's
    // candidate, scope plus exactly those paths.
    let (original, _) = fixture
        .ledger
        .run_contract_and_tier(&decided)
        .expect("read")
        .expect("recorded");
    let widened = successor::widened_contract(&original, &decided, &paths).expect("widened");
    assert!(widened.is_verify());
    assert_eq!(
        widened.candidate().map(|c| (c.run.as_str(), c.index)),
        Some((decided.as_str(), None))
    );
    assert_eq!(
        widened.scope_patterns(),
        vec!["src/**".to_string(), "docs/extra.md".to_string()]
    );
    assert_eq!(widened.objective, original.objective);
    assert_eq!(widened.acceptance, original.acceptance);

    // Answering writes the decision and the intent together.
    let intent = successor::plan(
        &fixture.ledger,
        &decided,
        &widened,
        paths.clone(),
        &fixture.artifacts,
    )
    .expect("planned");
    assert_eq!(
        intent.candidate.as_ref().map(|c| c.source_run.as_str()),
        Some(decided.as_str()),
        "the candidate is resolved and pinned with the answer"
    );
    let stored = fixture
        .ledger
        .resolve_decision_with_intent(
            &decided,
            &DecisionAnswer {
                resolution: Reason::DecisionRevised,
                actor: greenlift_ledger::Actor::Orchestrator,
                person_quote: None,
                recorded_via: greenlift_ledger::RecordedVia::Cli,
                note: None,
                successor_run: None,
                from_state: State::NeedsDecision,
                to_state: State::Failed,
            },
            &intent,
        )
        .expect("written")
        .expect("open decision");

    // The plugin's side: claim for a run id, run the intent's contract.
    let new_run = fixture.ids.run_id().expect("a run id");
    assert!(matches!(
        fixture
            .ledger
            .claim_intent(&stored.intent_id, &new_run, &|_| {
                greenlift_ledger::SuccessorProcess::Alive { started: None }
            })
            .expect("claim"),
        greenlift_ledger::Claim::Claimed(_)
    ));
    let contract = TaskContract::from_json_str(&stored.contract_json).expect("the stored contract");
    let seen = launches();
    let counting = counting_worker(Arc::clone(&seen));
    let RunOutcome {
        run_id,
        terminal: Terminal::Accepted(receipt),
    } = fixture.execute_as(Some(new_run.clone()), &contract, &repo, &counting)
    else {
        panic!("the widened verify is accepted");
    };
    assert_eq!(run_id, new_run);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        0,
        "a verify dispatches no worker"
    );
    let predecessor = receipt
        .predecessor
        .expect("the receipt names its predecessor");
    assert_eq!(predecessor.run, decided.as_str());
    assert_eq!(predecessor.intent_id, stored.intent_id);
    assert_eq!(predecessor.scope_delta, vec!["docs/extra.md".to_string()]);
    assert_eq!(
        receipt.candidate.map(|c| c.source_run),
        Some(decided.as_str().to_string())
    );
    let written: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fixture.artifacts.join(run_id.as_str()).join("receipt.json"))
            .expect("receipt.json"),
    )
    .expect("json");
    assert_eq!(written["predecessor"]["scope_delta"][0], "docs/extra.md");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_stored_row_resolved_against_another_base_is_refused_in_preflight() {
    let fixture = Fixture::new();
    let (source, _) = accepted_source(&fixture);
    commit_file(&fixture, "README.md", "unrelated\n");
    let base = git(&fixture.repo, &["rev-parse", "HEAD"])
        .trim()
        .to_string();
    let run = fixture.ids.run_id().expect("a run id");
    let stale = "0".repeat(40);
    fixture
        .ledger
        .record_candidate_input(
            &run,
            &greenlift_core::contract::ResolvedCandidate {
                source_run: source.as_str().to_string(),
                index: 1,
                candidate_commit: "1".repeat(40),
                patch_sha256: "2".repeat(64),
                source_base_sha: "3".repeat(40),
                target_base_sha: stale.clone(),
            },
        )
        .expect("record");
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let seen = launches();
    let backend = counting_worker(Arc::clone(&seen));
    let outcome = fixture.execute_as(
        Some(run.clone()),
        &verify_contract(&source, None),
        &repo,
        &backend,
    );
    let detail = format!("{outcome:?}");
    assert!(
        detail.contains(&stale) && detail.contains(&base),
        "{detail}"
    );
    assert_eq!(
        fixture.ledger.run_status(&run).expect("status"),
        Some(State::Blocked)
    );
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_user_diff_config_does_not_change_the_candidate_digest() {
    let fixture = Fixture::new();
    let (source, _) = accepted_source(&fixture);
    commit_file(&fixture, "README.md", "unrelated\n");
    git(&fixture.repo, &["config", "diff.noprefix", "true"]);
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let backend = counting_worker(launches());
    let outcome = fixture.execute(&verify_contract(&source, None), &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

/// A predictor that always estimates, and counts how often it was asked:
/// a route that consulted it carries estimates.
struct CountingPredictor(AtomicUsize);

impl greenlift_routing::route::RoutePredictor for CountingPredictor {
    fn estimate(
        &self,
        _contract: &TaskContract,
        _authority: &greenlift_policy::policy::EffectiveAuthority,
        arms: &[greenlift_routing::route::Arm],
    ) -> Option<greenlift_routing::route::Estimates> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Some(greenlift_routing::route::Estimates {
            artifact_id: "artifact-verify-test".into(),
            input_hash: "in".into(),
            acceptance: arms.iter().map(|arm| (arm.clone(), 0.9)).collect(),
            cost: arms
                .iter()
                .map(|arm| {
                    (
                        arm.clone(),
                        greenlift_core::money::MicroUsd::from_micros(10),
                    )
                })
                .collect(),
            raw: serde_json::Value::Null,
        })
    }
}

/// `Fixture::execute` with a learned predictor in the route.
fn execute_predicted(
    fixture: &Fixture,
    contract: &TaskContract,
    repo: &RepoPolicy,
    backend: &dyn Backend,
    predictor: &dyn greenlift_routing::route::RoutePredictor,
) -> RunOutcome {
    let mut machine = fixture.machine_for(repo);
    machine.routing.learned_enabled = true;
    let resolver = |_: &str, _: Option<&str>| GreentopoVerdict::Active {
        adr: "ADR-0001".into(),
        choice: None,
        reason: None,
    };
    execute(&RunConfig {
        workspace: greenlift_admission::workspace::reuse::Workspace::Isolated,
        tier_cap: None,
        repo_dir: &fixture.repo,
        contract,
        repo_policy: repo,
        machine: &machine,
        ledger: &fixture.ledger,
        ids: &fixture.ids,
        home: &fixture.home,
        backend,
        git: &greenlift_admission::workspace::SystemGit,
        hooks: &greenlift_verify::verify::FixedInventory(None),
        attest: &greenlift_verify::verify::FixedAttest::default(),
        artifacts_dir: fixture.artifacts.clone(),
        greentopo_resolver: &resolver,
        predictor: Some(predictor),
        gate: None,
        session_id: "test-session".into(),
        heartbeat_every: Duration::from_millis(50),
        settle_retry_pause: Duration::ZERO,
        task_override: None,
        purpose: None,
        run_id: None,
        wire: Wire::process(),
        design: DesignSource::Contract,
        declarations: &greenlift_routing::trust::NoHistory,
        shared_state: &crate::shared_state::LocalState::new(),
        node_host: Some("test-node".into()),
        host_marker: &greenlift_verify::verify::HostMarker::absent(),
        bypass_session: false,
    })
    .expect("the fixture's id source mints identifiers")
}

#[test]
fn a_verify_run_records_no_routing_prediction() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![main_gone_check()], 3);
    let predictor = CountingPredictor(AtomicUsize::new(0));

    // A change routed through the predictor records its prediction.
    let change = execute_predicted(
        &fixture,
        &fixture.contract(Review::Off),
        &repo,
        &conditional_worker("greenlift task"),
        &predictor,
    );
    assert!(
        matches!(change.terminal, Terminal::Accepted(_)),
        "{change:?}"
    );
    assert_eq!(
        fixture
            .ledger
            .predictions(&change.run_id)
            .expect("predictions")
            .len(),
        1
    );

    // A verify of that change's candidate dispatches no worker and
    // records none, though the predictor is in its route as well.
    let asked_before = predictor.0.load(Ordering::SeqCst);
    let verify = execute_predicted(
        &fixture,
        &verify_contract(&change.run_id, None),
        &repo,
        &counting_worker(launches()),
        &predictor,
    );
    assert!(
        matches!(verify.terminal, Terminal::Accepted(_)),
        "{verify:?}"
    );
    assert!(predictor.0.load(Ordering::SeqCst) > asked_before);
    assert!(fixture
        .ledger
        .predictions(&verify.run_id)
        .expect("predictions")
        .is_empty());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

/// Which of the runs a test launched for an intent have a row, whatever the
/// intent's claim names now: a duplicate shows here even when the claim
/// points elsewhere.
fn runs_with_a_row<'a>(ledger: &Ledger, launched: &[&'a RunId]) -> Vec<&'a RunId> {
    launched
        .iter()
        .copied()
        .filter(|run| ledger.run_exists(run).expect("read"))
        .collect()
}

#[test]
fn a_launch_that_dies_before_its_id_is_returned_leaves_exactly_one_successor_run() {
    use crate::runner::successor;
    use greenlift_ledger::{failpoint, Claim, DecisionAnswer, SuccessorProcess};

    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = MockBackend::new(|spec| {
        std::fs::create_dir_all(spec.work_dir.join("docs")).expect("mkdir");
        std::fs::write(spec.work_dir.join("docs/extra.md"), "one\n").expect("write");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    let RunOutcome {
        run_id: decided,
        terminal: Terminal::NeedsDecision { .. },
    } = fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
    else {
        panic!("a write outside the scope waits on a person");
    };
    let paths = successor::out_of_scope_paths(&fixture.ledger, &decided).expect("paths");
    let (original, _) = fixture
        .ledger
        .run_contract_and_tier(&decided)
        .expect("read")
        .expect("recorded");
    let widened = successor::widened_contract(&original, &decided, &paths).expect("widened");
    let intent = successor::plan(
        &fixture.ledger,
        &decided,
        &widened,
        paths,
        &fixture.artifacts,
    )
    .expect("planned");
    let stored = fixture
        .ledger
        .resolve_decision_with_intent(
            &decided,
            &DecisionAnswer {
                resolution: Reason::DecisionRevised,
                actor: greenlift_ledger::Actor::Orchestrator,
                person_quote: None,
                recorded_via: greenlift_ledger::RecordedVia::Cli,
                note: None,
                successor_run: None,
                from_state: State::NeedsDecision,
                to_state: State::Failed,
            },
            &intent,
        )
        .expect("written")
        .expect("open decision");
    let alive = |_: u32| SuccessorProcess::Alive { started: None };
    let first = fixture.ids.run_id().expect("a run id");
    assert!(matches!(
        fixture
            .ledger
            .claim_intent(&stored.intent_id, &first, &alive)
            .expect("claim"),
        Claim::Claimed(_)
    ));
    let contract = TaskContract::from_json_str(&stored.contract_json).expect("the stored contract");

    // The launch inserts the run row, then dies before the caller learns
    // the run id.
    failpoint::arm(failpoint::AFTER_LAUNCH);
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.execute_as(Some(first.clone()), &contract, &repo, &backend)
    }));
    failpoint::disarm();
    assert!(crashed.is_err(), "the failpoint fired");

    // Recovery: the plugin polls again and claims again. The run that was
    // launched holds the claim; no second run is made.
    let retry = fixture.ids.run_id().expect("a run id");
    assert_eq!(
        fixture
            .ledger
            .claim_intent(&stored.intent_id, &retry, &alive)
            .expect("claim"),
        Claim::AlreadyClaimed { run: first.clone() }
    );
    assert_eq!(
        runs_with_a_row(&fixture.ledger, &[&first, &retry]),
        vec![&first],
        "the crashed launch made one run; the retry made none"
    );

    // The launched run is presented as gone. A run that has a row and a
    // recorded pid whose process is gone is abandoned at once: the grace
    // period applies only to a claim whose run has no usable pid. The claim
    // moves, once, to the retry.
    let gone = |_: u32| SuccessorProcess::Gone;
    assert!(matches!(
        fixture
            .ledger
            .claim_intent(&stored.intent_id, &retry, &gone)
            .expect("claim"),
        Claim::Claimed(intent) if intent.run_id == Some(retry.clone())
    ));
    let third = fixture.ids.run_id().expect("a run id");
    assert!(
        matches!(
            fixture
                .ledger
                .claim_intent(&stored.intent_id, &third, &alive)
                .expect("claim"),
            Claim::AlreadyClaimed { run } if run == retry
        ),
        "the claim moved once"
    );
    // The second run launches; the intent now names it alone.
    fixture.execute_as(Some(retry.clone()), &contract, &repo, &backend);
    // Total rows tied to this intent: the crashed first run and the retry,
    // never a third.
    assert_eq!(
        runs_with_a_row(&fixture.ledger, &[&first, &retry, &third]),
        vec![&first, &retry],
        "two launches in total, one abandoned, and none for the refused third claim"
    );
    assert_eq!(
        fixture
            .ledger
            .successor_intent(&stored.intent_id)
            .expect("read")
            .expect("the intent")
            .run_id,
        Some(retry.clone())
    );
    assert_eq!(fixture.ledger.count_successor_intents().expect("count"), 1);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

// -- a scope overflow made only of tests is widened by greenlift ------------

/// A run whose worker writes `files` beside its edit of `src/main.rs`,
/// under `repo`'s policy.
fn overflowing_run(fixture: &Fixture, repo: &RepoPolicy, files: &[&str]) -> RunOutcome {
    overflowing_run_on(fixture, repo, files, Review::Off, Wire::process())
}

/// `overflowing_run` with the contract's review setting and the protocol
/// channel the test reads.
fn overflowing_run_on(
    fixture: &Fixture,
    repo: &RepoPolicy,
    files: &[&str],
    review: Review,
    wire: Wire,
) -> RunOutcome {
    let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
    let backend = MockBackend::new(move |spec| {
        for file in &files {
            let path = spec.work_dir.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, "// edit\n").expect("write");
        }
        std::fs::write(spec.work_dir.join("src/main.rs"), "fn main() {}\n// e\n").expect("write");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    fixture.execute_on(wire, None, &fixture.contract(review), repo, &backend)
}

/// A protocol channel whose lines the test reads back.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("lines").extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Lines {
    fn done(&self) -> serde_json::Value {
        let text = String::from_utf8(self.0.lock().expect("lines").clone()).expect("utf8");
        text.lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find(|line| line["greenlift"] == "done")
            .expect("a done line")
    }
}

/// The run a tests-only overflow ended: greenlift answered it, so the
/// outcome is the resolved `cancelled` carrying the widening code's sentence.
fn widened_run(outcome: RunOutcome) -> RunId {
    assert!(
        matches!(&outcome.terminal, Terminal::Cancelled { detail }
            if detail.contains("greenlift widened the scope")),
        "{outcome:?}"
    );
    outcome.run_id
}

fn needs_decision_run(outcome: RunOutcome) -> RunId {
    assert!(
        matches!(
            outcome.terminal,
            Terminal::NeedsDecision {
                reason: Reason::ScopeExceeded,
                ..
            }
        ),
        "{outcome:?}"
    );
    outcome.run_id
}

#[test]
fn a_tests_only_overflow_is_answered_by_greenlift_with_a_widened_successor() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let wire = Lines::default();
    let run = widened_run(overflowing_run_on(
        &fixture,
        &repo,
        &["tests/extra_test.rs", "pkg/fixtures/data.json"],
        Review::Off,
        Wire::to(wire.clone()),
    ));

    let decision = fixture
        .ledger
        .decision_of_run(&run)
        .expect("read")
        .expect("a decision row");
    assert_eq!(decision.resolution, Some(Reason::DecisionRevised));
    assert_eq!(decision.actor.as_deref(), Some("greenlift"));
    let intent = fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .expect("a successor intent");
    let mut delta = intent.scope_delta.clone();
    delta.sort();
    assert_eq!(
        delta,
        vec![
            "pkg/fixtures/data.json".to_string(),
            "tests/extra_test.rs".to_string()
        ]
    );
    let contract = TaskContract::from_json_str(&intent.contract_json).expect("contract");
    assert!(contract.is_verify());
    let patterns = contract.scope_patterns();
    assert_eq!(patterns.len(), 3, "{patterns:?}");
    assert_eq!(&patterns[0], "src/**");

    let events = std::fs::read_to_string(fixture.artifacts.join(run.as_str()).join("events.jsonl"))
        .expect("events");
    let outcome: serde_json::Value = events
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|line| line["event"].clone())
        .find(|event| event["kind"] == "outcome")
        .expect("an outcome event");
    assert_eq!(
        outcome["successor_intent"]["intent_id"],
        intent.intent_id.as_str()
    );
    assert!(outcome["successor_intent"]["repo"].is_string(), "{outcome}");

    // The ledger, the outcome event and the `done` message agree on the
    // resolved state, and both carry the successor.
    assert_eq!(
        fixture.ledger.run_status(&run).expect("status"),
        Some(State::Cancelled)
    );
    assert_eq!(outcome["state"], "cancelled", "{outcome}");
    let done = wire.done();
    assert_eq!(done["outcome"], "cancelled", "{done}");
    assert_eq!(done["code"], "scope_widened_for_tests", "{done}");
    assert_eq!(done["successor_intent"], outcome["successor_intent"]);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

/// The successor of a tests-only overflow, run with review on: the
/// reviewer's prompt names the widened test path.
#[test]
fn the_successors_reviewer_prompt_names_the_widened_test_path() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let run = widened_run(overflowing_run_on(
        &fixture,
        &repo,
        &["tests/extra_test.rs"],
        Review::Required,
        Wire::process(),
    ));
    let intent = fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .expect("a successor intent");
    let new_run = fixture.ids.run_id().expect("a run id");
    assert!(matches!(
        fixture
            .ledger
            .claim_intent(&intent.intent_id, &new_run, &|_| {
                greenlift_ledger::SuccessorProcess::Alive { started: None }
            })
            .expect("claim"),
        greenlift_ledger::Claim::Claimed(_)
    ));
    let contract = TaskContract::from_json_str(&intent.contract_json).expect("the contract");
    let prompts = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = Arc::clone(&prompts);
    let backend = MockBackend::new(move |spec| {
        log.lock().expect("log").push(spec.prompt.clone());
        MockOutcome {
            result_text: Some("FINDINGS: none".into()),
            exit_code: Some(0),
            usage: Some(usage(10)),
            ..Default::default()
        }
    });
    fixture.execute_as(Some(new_run), &contract, &repo, &backend);
    let seen = prompts.lock().expect("log");
    let reviewer = seen
        .iter()
        .find(|prompt| prompt.contains("semantic reviewer"))
        .unwrap_or_else(|| panic!("a reviewer was launched: {seen:?}"));
    assert!(reviewer.contains("WIDENED"), "{reviewer}");
    assert!(reviewer.contains("tests/extra_test.rs"), "{reviewer}");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn the_successor_of_a_review_off_small_widen_still_dispatches_a_reviewer() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    repo.execution.widen_scope_small_max_files = 1;
    let run = widened_run(overflowing_run_on(
        &fixture,
        &repo,
        &["examples/app.rs"],
        Review::Off,
        Wire::process(),
    ));
    let intent = fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .expect("a successor intent");
    let new_run = fixture.ids.run_id().expect("a run id");
    assert!(matches!(
        fixture
            .ledger
            .claim_intent(&intent.intent_id, &new_run, &|_| {
                greenlift_ledger::SuccessorProcess::Alive { started: None }
            })
            .expect("claim"),
        greenlift_ledger::Claim::Claimed(_)
    ));
    let contract = TaskContract::from_json_str(&intent.contract_json).expect("the contract");
    let prompts = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = Arc::clone(&prompts);
    let backend = MockBackend::new(move |spec| {
        log.lock().expect("log").push(spec.prompt.clone());
        MockOutcome {
            result_text: Some("FINDINGS: none".into()),
            exit_code: Some(0),
            usage: Some(usage(10)),
            ..Default::default()
        }
    });
    fixture.execute_as(Some(new_run), &contract, &repo, &backend);
    let seen = prompts.lock().expect("log");
    assert!(
        seen.iter()
            .any(|prompt| prompt.contains("semantic reviewer")),
        "a reviewer was launched: {seen:?}"
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch directory
}

/// The shipped small-overflow defaults, with the keys unset: the execution
/// table of a policy that never names them (ADR-0012, amended 2026-11-16).
fn default_small_scope_repo(fixture: &Fixture) -> RepoPolicy {
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    repo.execution = RepoPolicy::from_toml_str(
        "schema_version = 1\n\
         [models.research]\nid = \"haiku\"\n\
         [models.implementation]\nid = \"sonnet\"\n\
         [models.escalation]\nid = \"fable\"\n\
         [execution]\nmax_attempts = 3\nmax_repairs_before_escalation = 1\nmax_wall_seconds = 120\n\
         [verification.profiles.profile]\ncommands = []\n",
    )
    .expect("a policy that leaves the small limits unset parses")
    .execution;
    assert_eq!(repo.execution.widen_scope_small_max_files, 2);
    assert_eq!(repo.execution.widen_scope_small_max_lines, 20);
    repo
}

/// An out-of-scope overflow of `edits` (file, changed lines each).
fn overflow_with_lines(
    fixture: &Fixture,
    repo: &RepoPolicy,
    edits: &[(&str, usize)],
) -> RunOutcome {
    let edits: Vec<(String, usize)> = edits.iter().map(|(f, n)| (f.to_string(), *n)).collect();
    let backend = MockBackend::new(move |spec| {
        for (file, lines) in &edits {
            let path = spec.work_dir.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, "// edit\n".repeat(*lines)).expect("write");
        }
        std::fs::write(spec.work_dir.join("src/main.rs"), "fn main() {}\n// e\n").expect("write");
        MockOutcome {
            result_text: Some("DONE".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    fixture.execute_on(
        Wire::process(),
        None,
        &fixture.contract(Review::Required),
        repo,
        &backend,
    )
}

#[test]
fn two_files_of_twenty_lines_widen_at_the_default_limits() {
    let fixture = Fixture::new();
    let repo = default_small_scope_repo(&fixture);
    let run = widened_run(overflow_with_lines(
        &fixture,
        &repo,
        &[("examples/a.rs", 10), ("examples/b.rs", 10)],
    ));
    assert!(fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .is_some());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn three_files_or_twenty_one_lines_stop_at_the_default_limits() {
    let fixture = Fixture::new();
    let repo = default_small_scope_repo(&fixture);
    let three = needs_decision_run(overflow_with_lines(
        &fixture,
        &repo,
        &[
            ("examples/a.rs", 1),
            ("examples/b.rs", 1),
            ("examples/c.rs", 1),
        ],
    ));
    assert!(fixture
        .ledger
        .intent_of_decision(&three)
        .expect("read")
        .is_none());
    let twenty_one = needs_decision_run(overflow_with_lines(
        &fixture,
        &repo,
        &[("examples/a.rs", 11), ("examples/b.rs", 10)],
    ));
    assert!(fixture
        .ledger
        .intent_of_decision(&twenty_one)
        .expect("read")
        .is_none());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

// The fixture's policy has the small rule off: under the default policy tests
// plus small edits within 2 files / 20 lines widen, and this test is about the
// mixed shape only.
#[test]
fn a_mixed_overflow_still_waits_on_a_person() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let run = needs_decision_run(overflowing_run(
        &fixture,
        &repo,
        &["tests/extra_test.rs", "docs/extra.md"],
    ));
    assert!(fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .is_none());
    assert_eq!(fixture.ledger.open_decisions().expect("open").len(), 1);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn a_test_path_under_a_protected_prefix_still_waits_on_a_person() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let run = needs_decision_run(overflowing_run(
        &fixture,
        &repo,
        &[".claude/tests/a_test.rs"],
    ));
    assert!(fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .is_none());
    assert_eq!(fixture.ledger.open_decisions().expect("open").len(), 1);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn widening_for_tests_can_be_switched_off_in_policy() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    repo.execution.widen_scope_for_tests = false;
    let run = needs_decision_run(overflowing_run(&fixture, &repo, &["tests/extra_test.rs"]));
    assert!(fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .is_none());
    assert_eq!(fixture.ledger.open_decisions().expect("open").len(), 1);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

#[test]
fn one_small_source_overflow_is_widened_with_its_own_code_and_a_required_review() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    repo.execution.widen_scope_small_max_files = 1;
    let wire = Lines::default();
    let run = widened_run(overflowing_run_on(
        &fixture,
        &repo,
        &["examples/app.rs"],
        Review::Off,
        Wire::to(wire.clone()),
    ));
    let done = wire.done();
    assert_eq!(done["code"], "scope_widened_small", "{done}");
    let decision = fixture
        .ledger
        .decision_of_run(&run)
        .expect("read")
        .expect("a decision row");
    assert_eq!(decision.actor.as_deref(), Some("greenlift"));
    let intent = fixture
        .ledger
        .intent_of_decision(&run)
        .expect("read")
        .expect("a successor intent");
    let contract = TaskContract::from_json_str(&intent.contract_json).expect("contract");
    assert!(contract.review >= Review::Required, "{:?}", contract.review);
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch directory
}

#[test]
fn tests_plus_one_small_source_file_is_widened() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    repo.execution.widen_scope_small_max_files = 1;
    let wire = Lines::default();
    widened_run(overflowing_run_on(
        &fixture,
        &repo,
        &["tests/extra_test.rs", "examples/app.rs"],
        Review::Off,
        Wire::to(wire.clone()),
    ));
    assert_eq!(wire.done()["code"], "scope_widened_small");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch directory
}

#[test]
fn two_source_files_a_zero_limit_or_too_many_lines_stop_for_a_decision() {
    let fixture = Fixture::new();
    let mut repo = fixture.repo_policy(vec![passing_check()], 3);
    repo.execution.widen_scope_small_max_files = 1;
    needs_decision_run(overflowing_run(
        &fixture,
        &repo,
        &["examples/a.rs", "examples/b.rs"],
    ));
    let mut off = fixture.repo_policy(vec![passing_check()], 3);
    off.execution.widen_scope_small_max_files = 0;
    needs_decision_run(overflowing_run(&fixture, &off, &["examples/c.rs"]));
    let mut tight = fixture.repo_policy(vec![passing_check()], 3);
    tight.execution.widen_scope_small_max_files = 1;
    tight.execution.widen_scope_small_max_lines = 0;
    needs_decision_run(overflowing_run(&fixture, &tight, &["examples/d.rs"]));
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a scratch directory
}

#[test]
fn widenable_counts_lines_and_refuses_unknown_counts() {
    use crate::runner::successor::{widenable, ScopeChange, SmallScopeLimits, WidenRule};
    let profile = greenlift_policy::policy::VerificationProfile::default();
    let limits = SmallScopeLimits {
        max_files: 1,
        max_lines: 10,
    };
    let change = |path: &str, added, removed| ScopeChange {
        path: path.into(),
        added,
        removed,
    };
    assert!(matches!(
        widenable(
            &profile,
            &[change("examples/a.rs", Some(7), Some(3))],
            limits
        ),
        Some(WidenRule::Small(_))
    ));
    assert_eq!(
        widenable(
            &profile,
            &[change("examples/a.rs", Some(7), Some(4))],
            limits
        ),
        None
    );
    assert_eq!(
        widenable(&profile, &[change("examples/a.rs", None, None)], limits),
        None
    );
    assert_eq!(
        widenable(
            &profile,
            &[change(".claude/x.md", Some(1), Some(0))],
            limits
        ),
        None
    );
    let with_input = greenlift_policy::policy::VerificationProfile {
        inputs: vec!["scripts/check.sh".into()],
        ..Default::default()
    };
    assert_eq!(
        widenable(
            &with_input,
            &[change("scripts/check.sh", Some(1), Some(0))],
            limits
        ),
        None
    );
}

#[test]
fn a_persons_non_test_widen_gets_a_block_that_does_not_call_it_a_test() {
    let block = crate::runner::review::widened_scope_block(&["docs/extra.md".to_string()]);
    assert!(block.contains("OUT-OF-SCOPE"), "{block}");
    assert!(block.contains("docs/extra.md"), "{block}");
    assert!(!block.contains("(tests the original"), "{block}");
    assert!(!block.contains("tests"), "{block}");
    assert!(crate::runner::review::widened_scope_block(&[]).is_empty());
}

// #352: a successor is reviewed on its own changes

/// One backend for a source run and its successor: the worker writes
/// `file` (so each run's patch differs), a reviewer answers `answer` and
/// every reviewer prompt is kept.
fn reviewing_backend(
    prompts: &Arc<Mutex<Vec<String>>>,
    file: &'static str,
    answer: &'static str,
) -> MockBackend {
    let prompts = Arc::clone(prompts);
    MockBackend::new(move |spec| {
        let text = if spec.prompt.contains("semantic reviewer") {
            prompts.lock().expect("lock").push(spec.prompt.clone());
            answer
        } else {
            std::fs::write(spec.work_dir.join(file), "pub fn added() {}\n").expect("write");
            "DONE"
        };
        MockOutcome {
            result_text: Some(text.into()),
            exit_code: Some(0),
            usage: Some(usage(10)),
            ..Default::default()
        }
    })
}

fn review_contract(from: Option<&RunId>, review: &str) -> TaskContract {
    let mut contract = serde_json::json!({
        "schema_version": 1,
        "kind": "change",
        "objective": "Add a file",
        "base_ref": "HEAD",
        "write_scope": ["src/**"],
        "acceptance": ["the profile's checks pass"],
        "verification_profile": "profile",
        "review": review,
    });
    if let Some(source) = from {
        contract["from_candidate"] = serde_json::json!({ "run": source.as_str() });
    }
    TaskContract::from_json_str(&contract.to_string()).expect("a review contract")
}

/// What a reviewed successor run left behind: the reviewer prompts, the
/// receipt's review record, the successor's events and the dispatch that
/// reviewed its source.
struct SuccessorRun {
    prompts: Vec<String>,
    review: verify::ReviewRecord,
    events: String,
    source_review_dispatch: Option<String>,
}

/// Run a reviewed source, then a reviewed successor whose backend
/// `child_backend` builds. `between` runs after the source, before the
/// successor.
fn successor_run(
    source_review: &str,
    source_answer: &'static str,
    between: impl FnOnce(&Fixture),
    child_backend: impl FnOnce(&Fixture, &Arc<Mutex<Vec<String>>>) -> MockBackend,
) -> SuccessorRun {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 1);
    let source_prompts = Arc::default();
    let source = fixture.execute(
        &review_contract(None, source_review),
        &repo,
        &reviewing_backend(&source_prompts, "src/parent.rs", source_answer),
    );
    between(&fixture);
    let prompts = Arc::default();
    let child = fixture.execute(
        &review_contract(Some(&source.run_id), "required"),
        &repo,
        &child_backend(&fixture, &prompts),
    );
    let source_review_dispatch = fixture
        .ledger
        .review_cleared(
            &source.run_id,
            &greenlift_admission::workspace::tree_of(
                &fixture.repo,
                &greenlift_admission::workspace::candidate_ref(source.run_id.as_str(), 1),
            )
            .expect("the source candidate's tree"),
            &greenlift_core::ids::sha256_hex(b""),
        )
        .ok()
        .flatten();
    let run = SuccessorRun {
        prompts: prompts.lock().expect("lock").clone(),
        review: review_record_of(&fixture.ledger, &child.run_id).expect("review record"),
        events: std::fs::read_to_string(
            fixture
                .artifacts
                .join(child.run_id.as_str())
                .join("events.jsonl"),
        )
        .expect("events.jsonl"),
        source_review_dispatch,
    };
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a test temp dir
    run
}

fn child_reviewer(_: &Fixture, prompts: &Arc<Mutex<Vec<String>>>) -> MockBackend {
    reviewing_backend(prompts, "src/child.rs", "FINDINGS: none")
}

fn assert_fell_back_to_base(run: &SuccessorRun) {
    assert!(
        matches!(run.review, verify::ReviewRecord::AgainstBase { .. }),
        "{:?}",
        run.review
    );
    assert!(run.events.contains("review_basis"), "{}", run.events);
}

const INHERITED: &str = "files the predecessor run changed (inherited)";
const SUCCESSOR_ONLY: &str = "holds only this candidate's own changes";
const FULL_PATCH: &str = "no successful review of the predecessor's tree is on record";

#[test]
fn a_successor_of_a_reviewed_predecessor_is_reviewed_on_its_own_changes() {
    let run = successor_run("required", "FINDINGS: none", |_| {}, child_reviewer);
    let prompts = &run.prompts;
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    let prompt = &prompts[0];
    let cleared_by = run
        .source_review_dispatch
        .clone()
        .expect("the predecessor's review dispatch");
    assert!(
        matches!(
            &run.review,
            verify::ReviewRecord::SuccessorOnly { cleared_by: recorded, .. }
                if *recorded == cleared_by
        ),
        "{:?}",
        run.review
    );
    assert!(
        run.events.contains("review_basis") && run.events.contains(&cleared_by),
        "{}",
        run.events
    );
    assert!(
        prompt.contains(INHERITED) && prompt.contains("src/parent.rs"),
        "{prompt}"
    );
    assert!(prompt.contains(SUCCESSOR_ONLY), "{prompt}");
    assert!(prompt.contains("src/child.rs"), "{prompt}");
    let changed = prompt
        .split("the candidate patch is the file")
        .nth(1)
        .expect("changed files block");
    assert!(
        changed.contains("src/child.rs") && !changed.contains("src/parent.rs"),
        "the patch holds the successor's changes only: {changed}"
    );
}

#[test]
fn a_successor_only_review_names_the_predecessors_dispatch_in_the_run_events() {
    let run = successor_run("required", "FINDINGS: none", |_| {}, child_reviewer);
    let cleared_by = run
        .source_review_dispatch
        .as_deref()
        .expect("the predecessor's review dispatch");
    assert!(
        run.events.contains("review_basis") && run.events.contains(cleared_by),
        "{}",
        run.events
    );
}

#[test]
fn a_successor_of_an_unreviewed_predecessor_is_reviewed_on_the_full_patch() {
    let run = successor_run(
        "required",
        "FINDINGS:\n1. [high] src/parent.rs:1 bad. Fix.\n",
        |_| {},
        child_reviewer,
    );
    assert_fell_back_to_base(&run);
    let prompts = &run.prompts;
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    let prompt = &prompts[0];
    assert!(
        prompt.contains(INHERITED) && prompt.contains(FULL_PATCH),
        "{prompt}"
    );
    let changed = prompt
        .split("the candidate patch is the file")
        .nth(1)
        .expect("changed files block");
    assert!(
        changed.contains("src/parent.rs") && changed.contains("src/child.rs"),
        "an inherited violation still reaches the reviewer: {changed}"
    );
}

#[test]
fn a_merge_that_changed_the_inherited_tree_is_reviewed_on_the_full_patch() {
    let run = successor_run(
        "required",
        "FINDINGS: none",
        |fixture| {
            commit_file(fixture, "README.md", "the target moved on\n");
        },
        child_reviewer,
    );
    assert_fell_back_to_base(&run);
    let prompts = &run.prompts;
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    let prompt = &prompts[0];
    assert!(
        prompt.contains(FULL_PATCH) && !prompt.contains(SUCCESSOR_ONLY),
        "{prompt}"
    );
    let changed = prompt
        .split("the candidate patch is the file")
        .nth(1)
        .expect("changed files block");
    assert!(changed.contains("src/parent.rs"), "{changed}");
}

#[test]
fn a_successor_of_a_predecessor_that_was_never_reviewed_is_reviewed_on_the_full_patch() {
    let run = successor_run("off", "FINDINGS: none", |_| {}, child_reviewer);
    assert_fell_back_to_base(&run);
    let prompts = &run.prompts;
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    let prompt = &prompts[0];
    assert!(
        prompt.contains(INHERITED) && prompt.contains(FULL_PATCH),
        "{prompt}"
    );
    let changed = prompt
        .split("the candidate patch is the file")
        .nth(1)
        .expect("patch block");
    assert!(
        changed.contains("src/parent.rs") && changed.contains("src/child.rs"),
        "{changed}"
    );
}

#[test]
fn a_cleared_successor_reviewed_in_parts_reads_the_full_patch_against_the_base() {
    let fixture = Fixture::new();
    let repo = fixture.repo_policy(vec![passing_check()], 1);
    let source = fixture.execute(
        &review_contract(None, "required"),
        &repo,
        &reviewing_backend(&Arc::default(), "src/parent.rs", "FINDINGS: none"),
    );
    // The successor's reviewer is refused once, so the run stops needs_review
    // and a `review-parts` answer asks for the review again, in parts.
    let refuse = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let prompts: Arc<Mutex<Vec<String>>> = Arc::default();
    let backend = {
        let (refuse, prompts) = (Arc::clone(&refuse), Arc::clone(&prompts));
        MockBackend::new(move |spec| {
            if spec.prompt.contains("semantic reviewer") {
                if refuse.load(std::sync::atomic::Ordering::SeqCst) {
                    return MockOutcome {
                        exit_code: Some(1),
                        ..Default::default()
                    };
                }
                prompts.lock().expect("lock").push(spec.prompt.clone());
                return MockOutcome {
                    result_text: Some("FINDINGS: none".into()),
                    exit_code: Some(0),
                    usage: Some(usage(10)),
                    ..Default::default()
                };
            }
            std::fs::write(spec.work_dir.join("src/child.rs"), "pub fn added() {}\n")
                .expect("write");
            MockOutcome {
                result_text: Some("DONE".into()),
                exit_code: Some(0),
                usage: Some(usage(10)),
                ..Default::default()
            }
        })
    };
    let stopped = fixture.execute(
        &review_contract(Some(&source.run_id), "required"),
        &repo,
        &backend,
    );
    assert!(
        matches!(stopped.terminal, Terminal::NeedsReview { .. }),
        "{stopped:?}"
    );
    refuse.store(false, std::sync::atomic::Ordering::SeqCst);
    // The answer records the `review: parts` intent on the new run; the run
    // itself is the cleared successor of `source`, a change with its own work.
    let (_, new_run) =
        super::review_parts::answer_review_parts(&fixture, &stopped.run_id, State::NeedsReview);
    let contract = review_contract(Some(&source.run_id), "required");
    let outcome = fixture.execute_as(Some(new_run.clone()), &contract, &repo, &backend);
    assert!(
        matches!(outcome.terminal, Terminal::Accepted(_)),
        "{outcome:?}"
    );
    let prompts = prompts.lock().expect("lock").clone();
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert!(
        prompts[0].contains("src/parent.rs") && prompts[0].contains("src/child.rs"),
        "{}",
        prompts[0]
    );
    assert!(!prompts[0].contains(SUCCESSOR_ONLY), "{}", prompts[0]);
    // The part's own patch section, not the inherited-files block (which
    // lists src/parent.rs whatever the basis): the full patch reached it.
    let part = prompts[0]
        .split("the candidate patch is the file")
        .nth(1)
        .expect("the part's patch section");
    assert!(
        part.contains("src/parent.rs") && part.contains("src/child.rs"),
        "{part}"
    );
    assert_eq!(
        fixture.ledger.review_basis(&new_run).expect("basis"),
        Some(greenlift_ledger::ReviewBasis::AgainstBase)
    );
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort cleanup of a test temp dir
}

/// A source run whose worker rewrites `src/main.rs` (or, with `edit`
/// false, changes nothing) and then claims a blockage.
fn blocked_source(fixture: &Fixture, edit: bool) -> RunOutcome {
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let backend = MockBackend::new(move |spec| {
        if edit {
            std::fs::write(
                spec.work_dir.join("src/main.rs"),
                "fn main() { /* blocked */ }\n",
            )
            .expect("the worker rewrites the file");
        }
        MockOutcome {
            result_text: Some("greenlift-blocked: the focused test run has no result yet".into()),
            exit_code: Some(0),
            usage: Some(usage(100)),
            ..Default::default()
        }
    });
    fixture.execute(&fixture.contract(Review::Off), &repo, &backend)
}

/// f10: a run blocked `env_missing` keeps the tree its worker left as the
/// blocked attempt's candidate, names it, and a `kind: verify` run finds
/// and applies it.
#[test]
fn a_blocked_worker_that_edited_leaves_a_candidate_verify_applies() {
    let fixture = Fixture::new();
    let outcome = blocked_source(&fixture, true);
    let source = outcome.run_id.clone();
    let Terminal::Blocked { code, detail } = &outcome.terminal else {
        panic!("expected blocked, got {outcome:?}");
    };
    assert_eq!(*code, BlockCode::EnvMissing);
    assert!(
        detail.contains(&format!("candidate {{run: {}, index: 1}}", source.as_str())),
        "{detail}"
    );
    let candidates = fixture
        .ledger
        .candidate_attempts(&source)
        .expect("candidates");
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    let endings = fixture.ledger.attempt_endings(&source).expect("endings");
    assert!(
        endings
            .iter()
            .any(|(_, state, sha)| state == "blocked" && sha.is_some()),
        "{endings:?}"
    );
    let stop = fixture
        .ledger
        .transitions(&source)
        .expect("history")
        .into_iter()
        .find(|transition| transition.reason == "env_missing")
        .and_then(|transition| transition.detail)
        .expect("an env_missing detail");
    assert_eq!(stop["candidate"]["index"], 1, "{stop}");
    assert_eq!(stop["candidate"]["sha"], candidates[0].1.as_str(), "{stop}");

    let seen = launches();
    let repo = fixture.repo_policy(vec![passing_check()], 3);
    let RunOutcome {
        terminal: Terminal::Accepted(receipt),
        ..
    } = fixture.execute(
        &verify_contract(&source, None),
        &repo,
        &counting_worker(Arc::clone(&seen)),
    )
    else {
        panic!("the blocked run's candidate is verified");
    };
    assert_eq!(seen.load(Ordering::SeqCst), 0, "no worker was dispatched");
    let content = git(
        &fixture.repo,
        &["show", &format!("{}:src/main.rs", receipt.candidate_sha)],
    );
    assert_eq!(content, "fn main() { /* blocked */ }\n");
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}

/// A blocked worker that changed nothing leaves no candidate and says none.
#[test]
fn a_blocked_worker_that_changed_nothing_leaves_no_candidate() {
    let fixture = Fixture::new();
    let outcome = blocked_source(&fixture, false);
    let Terminal::Blocked { detail, .. } = &outcome.terminal else {
        panic!("expected blocked, got {outcome:?}");
    };
    assert!(!detail.contains("candidate is kept"), "{detail}");
    assert!(fixture
        .ledger
        .candidate_attempts(&outcome.run_id)
        .expect("candidates")
        .is_empty());
    std::fs::remove_dir_all(&fixture.dir).ok(); // best-effort scratch cleanup; the test has already decided its result
}
