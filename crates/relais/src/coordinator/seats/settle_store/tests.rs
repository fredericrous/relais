use super::*;
use crate::shared_state::{Principal, PrincipalKind};

fn settle(dispatch: &str, with_reservation: bool) -> PendingSettle {
    PendingSettle {
        dispatch: dispatch.into(),
        reservation: with_reservation.then(|| Reservation {
            id: format!("r-{dispatch}"),
            amount: MicroUsd::from_micros(5),
            seat: LeaseToken {
                resource: ResourceId::Seat {
                    node: "n1".into(),
                    dispatch: dispatch.into(),
                },
                holder: Principal {
                    kind: PrincipalKind::Node,
                    id: "n1".into(),
                },
                epoch: 3,
                expires_at: Some(99),
            },
        }),
        actual: MicroUsd::from_micros(7),
        since: 11,
        tries: 2,
    }
}

#[test]
fn save_then_load_round_trips_with_owner_only_mode() {
    let dir = greenlift_core::test_support::temp_dir("store-rt");
    let path = dir.join(SETTLES_FILE);
    let settles = vec![settle("a", true), settle("b", false)];
    let saved = save(&path, &settles);
    assert_eq!(saved.unsaveable, 0);
    saved.written.unwrap();
    assert_eq!(load(&path).unwrap(), Some(settles));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(waiting_settles(&path).unwrap().len(), 2);
}

#[test]
fn saving_an_empty_list_removes_the_file_and_a_missing_file_loads_none() {
    let dir = greenlift_core::test_support::temp_dir("store-empty");
    let path = dir.join(SETTLES_FILE);
    save(&path, &[settle("a", false)]).written.unwrap();
    save(&path, &[]).written.unwrap();
    assert!(!path.exists());
    save(&path, &[]).written.unwrap();
    assert_eq!(load(&path).unwrap(), None);
}

#[test]
fn a_hand_written_pre_split_file_still_reads() {
    let dir = greenlift_core::test_support::temp_dir("store-legacy");
    let path = dir.join(SETTLES_FILE);
    std::fs::write(
        &path,
        r#"{"settles":[{"dispatch":"d","actual":4,"since":9,"tries":0,"reservation":null}]}"#,
    )
    .unwrap();
    assert_eq!(
        waiting_settles(&path).unwrap(),
        vec![WaitingSettle {
            micros: 4,
            since: 9
        }]
    );
}

#[test]
fn an_unknown_holder_kind_is_an_error() {
    let dir = greenlift_core::test_support::temp_dir("store-kind");
    let path = dir.join(SETTLES_FILE);
    std::fs::write(
        &path,
        r#"{"settles":[{"dispatch":"d","actual":1,"since":1,"tries":0,"reservation":{"id":"r","amount":1,"node":"n","seat_dispatch":"d","holder_kind":"alien","holder_id":"x","epoch":1,"expires_at":null}}]}"#,
    )
    .unwrap();
    assert!(matches!(load(&path), Err(SettleFileError::HolderKind(k)) if k == "alien"));
}
