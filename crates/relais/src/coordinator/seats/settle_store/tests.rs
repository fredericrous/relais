use super::*;
use crate::shared_state::{Principal, PrincipalKind};

fn unreserved_settle(dispatch: &str) -> PendingSettle {
    PendingSettle {
        reservation: None,
        ..reserved_settle(dispatch)
    }
}

fn reserved_settle(dispatch: &str) -> PendingSettle {
    PendingSettle {
        dispatch: dispatch.into(),
        reservation: Some(Reservation {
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
    let settles = vec![reserved_settle("a"), unreserved_settle("b")];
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
    save(&path, &[unreserved_settle("a")]).written.unwrap();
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
    assert_eq!(load(&path).unwrap().unwrap().len(), 1);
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

#[test]
fn a_settle_whose_reservation_is_not_under_a_seat_is_counted_unsaveable() {
    let dir = greenlift_core::test_support::temp_dir("store-unsaveable");
    let path = dir.join(SETTLES_FILE);
    let mut ticket = reserved_settle("t");
    if let Some(reservation) = ticket.reservation.as_mut() {
        reservation.seat.resource = ResourceId::Intent("i".into());
    }
    let kept = unreserved_settle("k");
    let saved = save(&path, &[ticket, kept.clone()]);
    assert_eq!(saved.unsaveable, 1);
    saved.written.unwrap();
    assert_eq!(load(&path).unwrap(), Some(vec![kept]));
}
