//! The cost of a ticket session that ran in a cluster actor (t49). Its
//! transcript stays in the actor, so the day's measure takes the cost from
//! the launcher's readback instead: the `total_cost_usd` of the result file
//! the launcher wrote at `launches/<session>.json`.

use std::collections::BTreeMap;
use std::path::Path;

use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::launch::result_cost_micros;

/// What an actor session cost, and when its result was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Readback {
    pub(super) micros: i64,
    /// The result file's modification time, `%Y-%m-%dT%H:%M:%S` in UTC: the
    /// result JSON carries no timestamp.
    pub(super) finished: String,
}

/// The readback of `session`: `Ok(None)` while no result is there yet,
/// `Err` with the reason when a result is there and gives no cost (it cannot
/// be read, holds no readable `total_cost_usd`, or its time cannot be read).
pub(super) fn read(launches: &Path, session: &str) -> Result<Option<Readback>, String> {
    let bytes = match record::read_result_file(launches, session) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let micros = result_cost_micros(&String::from_utf8_lossy(&bytes))
        .ok_or_else(|| "no readable total_cost_usd".to_string())?;
    let modified = std::fs::metadata(record::result_path(launches, session))
        .and_then(|meta| meta.modified())
        .map_err(|error| error.to_string())?;
    Ok(Some(Readback {
        micros,
        finished: chrono::DateTime::<chrono::Utc>::from(modified)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string(),
    }))
}

/// The readback of each actor session among `launched` (`(session, actor)`
/// pairs), and one stderr line for each result that gives no cost. A session
/// with no readback maps to `None`: unknown, so estimated.
pub(super) fn readbacks(
    launches: &Path,
    launched: &[(String, bool)],
) -> (BTreeMap<String, Option<Readback>>, Vec<String>) {
    let mut found = BTreeMap::new();
    let mut lines = Vec::new();
    for (session, _) in launched.iter().filter(|(_, actor)| *actor) {
        let readback = match read(launches, session) {
            Ok(readback) => readback,
            Err(why) => {
                lines.push(unreadable_line(launches, session, &why));
                None
            }
        };
        found.insert(session.clone(), readback);
    }
    (found, lines)
}

/// The stderr line for a result that gives no cost.
pub(super) fn unreadable_line(launches: &Path, session: &str, why: &str) -> String {
    format!(
        "greenlift: session {session} result {:?} unreadable: {why}; its cost is estimated",
        record::result_path(launches, session)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(modified: std::time::SystemTime) -> String {
        chrono::DateTime::<chrono::Utc>::from(modified)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string()
    }

    fn dir() -> impl std::ops::Deref<Target = Path> {
        greenlift_core::test_support::short_temp_dir("actor-readback")
    }

    #[test]
    fn a_result_with_a_cost_is_a_readback_stamped_by_its_mtime() {
        let launches = dir();
        let path = record::result_path(&launches, "s1");
        std::fs::write(&path, r#"{"type":"result","total_cost_usd":30.0}"#).unwrap();
        let read = read(&launches, "s1").unwrap().expect("readback");
        assert_eq!(read.micros, 30_000_000);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(read.finished, stamp(modified));
    }

    #[test]
    fn no_result_yet_is_none_not_an_error() {
        let launches = dir();
        assert_eq!(read(&launches, "s1"), Ok(None));
    }

    #[test]
    fn a_result_without_a_cost_or_half_written_is_an_error() {
        let launches = dir();
        for body in [r#"{"type":"result"}"#, r#"{"type":"result","total_c"#, ""] {
            std::fs::write(record::result_path(&launches, "s1"), body).unwrap();
            assert!(read(&launches, "s1").is_err(), "{body:?}");
        }
    }

    #[test]
    fn the_launch_record_is_never_read_as_a_result() {
        let launches = dir();
        std::fs::write(
            record::record_path(&launches, "s1"),
            r#"{"type":"result","total_cost_usd":30.0}"#,
        )
        .unwrap();
        assert_eq!(read(&launches, "s1"), Ok(None));
    }

    #[test]
    fn only_actor_sessions_are_read_and_a_bad_result_names_its_line() {
        let launches = dir();
        let write = |session: &str, body: &str| {
            std::fs::write(record::result_path(&launches, session), body).unwrap();
        };
        write("good", r#"{"type":"result","total_cost_usd":30.0}"#);
        write("bad", r#"{"type":"result"}"#);
        write("local", r#"{"type":"result","total_cost_usd":9.0}"#);
        let launched = vec![
            ("good".to_string(), true),
            ("bad".to_string(), true),
            ("late".to_string(), true),
            ("local".to_string(), false),
        ];
        let (found, lines) = readbacks(&launches, &launched);
        assert_eq!(found.len(), 3, "the local session is not an actor");
        assert_eq!(found["good"].as_ref().map(|r| r.micros), Some(30_000_000));
        assert_eq!(found["bad"], None);
        assert_eq!(found["late"], None);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("greenlift: session bad result \""),
            "{lines:?}"
        );
        assert!(lines[0].ends_with("unreadable: no readable total_cost_usd; its cost is estimated"));
    }
}
