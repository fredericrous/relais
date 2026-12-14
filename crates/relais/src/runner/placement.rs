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
    // holds-until: 2027-03-01 — `away` is always false until t02 lands and
    // the previous side is persisted; no run leaves the laptop before then.
    let decided = load5
        .zip(ncpu)
        .and_then(|(load5, ncpu)| greenlift_ledger::Placement::decide(load5, ncpu, false));
    let Some(placement) = decided else {
        if cfg!(unix) {
            let missing = if load5.is_none() {
                "load average"
            } else {
                "cpu count"
            };
            eprintln!("relais: placement not recorded: {missing} unreadable; run continues");
        }
        return;
    };
    if let Err(error) = ledger.record_placement(run, &placement) {
        eprintln!("relais: placement not recorded: ledger write failed ({error}); run continues");
    }
}

#[cfg(test)]
mod tests {
    use super::record_placement;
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
}
