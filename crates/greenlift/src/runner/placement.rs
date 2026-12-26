//! Where a root run takes place, recorded at preflight.

/// Record where a root run takes place (homelab-offload t40). A load or CPU
/// count that cannot be read, or a ledger write that fails, records nothing,
/// says so once on stderr (unix only: elsewhere no load exists to read) and
/// never fails the run.
pub(super) fn record_placement(
    ledger: &greenlift_ledger::Ledger,
    run: &greenlift_core::ids::RunId,
    load5: Option<f64>,
    ncpu: Option<usize>,
) {
    // holds-until: 2027-03-01 — the previous place is always `PreviousPlace::Stayed` until t02 lands and
    // the previous side is persisted; no run leaves the laptop before then.
    let decided = load5.zip(ncpu).and_then(|(load5, ncpu)| {
        greenlift_ledger::Placement::decide(load5, ncpu, greenlift_ledger::PreviousPlace::Stayed)
    });
    let Some(placement) = decided else {
        if cfg!(unix) {
            eprintln!("{}", unreadable_notice(load5));
        }
        return;
    };
    if let Err(error) = ledger.record_placement(run, &placement) {
        eprintln!(
            "greenlift: placement not recorded: ledger write failed ({error}); run continues"
        );
    }
}

/// The input `Placement::decide` cannot use: the load average when it is
/// missing, not finite or negative, else the cpu count. Asked only once
/// `decide` has answered `None`; with both bad, the load average is named.
fn rejected_input(load5: Option<f64>) -> &'static str {
    let load_usable = load5.is_some_and(|load| load.is_finite() && load >= 0.0);
    if load_usable {
        "cpu count"
    } else {
        "load average"
    }
}

/// The one stderr line for a placement that could not be decided.
fn unreadable_notice(load5: Option<f64>) -> String {
    let missing = rejected_input(load5);
    format!("greenlift: placement not recorded: {missing} unreadable; run continues")
}

#[cfg(test)]
mod tests {
    use super::{record_placement, rejected_input, unreadable_notice};
    use greenlift_core::ids::{RunId, TaskId};

    fn ledger() -> (greenlift_ledger::Ledger, RunId) {
        let dir = greenlift_core::test_support::short_temp_dir("preflight-place");
        let ledger = greenlift_ledger::Ledger::open(&dir.to_path_buf().join("ledger.sqlite"))
            .expect("ledger");
        let run = RunId::from_stored("run-pl");
        ledger
            .insert_run(&run, "/repo", None, &TaskId::from_stored("task-pl"), "rk")
            .expect("run");
        (ledger, run)
    }

    #[test]
    fn a_readable_load_is_recorded_on_the_laptop() {
        let (ledger, run) = ledger();
        record_placement(&ledger, &run, Some(3.1), Some(12));
        let placement = ledger.run_placement(&run).expect("read").expect("recorded");
        assert_eq!(
            placement.line(),
            "place laptop  reason below-threshold: load5 3.1 of 12 CPUs (limit 9.0)"
        );
    }

    #[test]
    fn an_unreadable_load_or_cpu_count_records_nothing() {
        let (ledger, run) = ledger();
        record_placement(&ledger, &run, None, Some(12));
        record_placement(&ledger, &run, Some(1.0), None);
        record_placement(&ledger, &run, Some(1.0), Some(0));
        assert_eq!(ledger.run_placement(&run).expect("read"), None);
    }

    #[test]
    fn the_message_names_the_rejected_input() {
        for load in [None, Some(f64::NAN), Some(f64::INFINITY), Some(-1.0)] {
            assert_eq!(rejected_input(load), "load average");
        }
        assert_eq!(rejected_input(Some(1.0)), "cpu count");
        assert_eq!(
            unreadable_notice(Some(1.0)),
            "greenlift: placement not recorded: cpu count unreadable; run continues"
        );
        assert_eq!(
            unreadable_notice(Some(f64::NAN)),
            "greenlift: placement not recorded: load average unreadable; run continues"
        );
    }

    #[test]
    fn the_name_agrees_with_what_decide_rejects() {
        let loads = [
            None,
            Some(f64::NAN),
            Some(f64::INFINITY),
            Some(f64::NEG_INFINITY),
            Some(-1.0),
            Some(0.0),
            Some(1.0),
        ];
        for load in loads {
            for ncpu in [None, Some(0), Some(12)] {
                let decided = load.zip(ncpu).and_then(|(load, cpus)| {
                    greenlift_ledger::Placement::decide(
                        load,
                        cpus,
                        greenlift_ledger::PreviousPlace::Stayed,
                    )
                });
                if decided.is_none() {
                    let load_bad = load
                        .map(|load| {
                            greenlift_ledger::Placement::decide(
                                load,
                                12,
                                greenlift_ledger::PreviousPlace::Stayed,
                            )
                            .is_none()
                        })
                        .unwrap_or(true);
                    let want = if load_bad {
                        "load average"
                    } else {
                        "cpu count"
                    };
                    assert_eq!(rejected_input(load), want, "{load:?} {ncpu:?}");
                }
            }
        }
    }
}
