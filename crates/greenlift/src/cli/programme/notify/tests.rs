use super::state::{read_state, write_state};
use super::*;
use greenlift_programme::programme::notify::{DaySpend, State};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::rc::Rc;

const URL: &str = "https://discord.com/api/webhooks/123/SECRETtoken_abc";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("greenlift-notify-{name}-{}", std::process::id()));
    let _removed = std::fs::remove_dir_all(&dir); // absent on a first run
    std::fs::create_dir_all(dir.join("orchestrator")).expect("scratch");
    dir
}

fn args() -> NotifyArgs<'static> {
    NotifyArgs {
        dry_run: false,
        digest: None,
        quiet: true,
        caller: Caller::Tick,
    }
}

fn clock() -> Clock {
    Clock {
        now: rules::parse_at("2026-12-08T18:00:00Z").expect("now"),
        local_hour: 9,
    }
}

/// Answers each post from `answers` in turn (then `Ok`), and records each
/// body.
struct Fake {
    answers: RefCell<Vec<Posted>>,
    bodies: Rc<RefCell<Vec<Value>>>,
}

impl Poster for Fake {
    fn post(&self, body: &Value) -> Posted {
        self.bodies.borrow_mut().push(body.clone());
        let mut answers = self.answers.borrow_mut();
        if answers.is_empty() {
            Posted::Ok
        } else {
            answers.remove(0)
        }
    }
}

fn held(ticket: &str, at: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({"at": at, "kind": "ticket_held", "programme": "p",
            "ticket": ticket, "title": "T", "event": "s"})
    )
}

fn append(files: &Files, text: &str) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&files.events)
        .expect("events");
    file.write_all(text.as_bytes()).expect("append");
}

/// One run with a fake answering `answers`; returns the run and the bodies
/// posted.
fn one(files: &Files, answers: Vec<Posted>) -> (Ran, Vec<Value>) {
    let bodies = Rc::new(RefCell::new(Vec::new()));
    let shared = bodies.clone();
    let answers = RefCell::new(answers);
    let make = move |_url: WebhookUrl| -> Box<dyn Poster> {
        Box::new(Fake {
            answers: RefCell::new(answers.borrow_mut().drain(..).collect()),
            bodies: shared.clone(),
        })
    };
    let webhook = Webhook::Ready(WebhookUrl(URL.into()));
    let ran = unbusy(|| run(files, &webhook, &make, clock(), &args(), None));
    let posted = bodies.borrow().clone();
    (ran, posted)
}

/// Runs `notify` until it takes its lock. The lock is a `flock`: a process
/// another test spawns at that moment holds a copy of the descriptor until
/// it execs (see `LockFile`), so a released lock can briefly read as busy.
fn unbusy(mut notify: impl FnMut() -> Ran) -> Ran {
    // The window is a fork-to-exec: yielding outlasts it, no clock needed.
    for _ in 0..100_000 {
        let ran = notify();
        if !ran.busy {
            return ran;
        }
        std::thread::yield_now();
    }
    panic!("the notify lock stayed busy")
}

fn offset(files: &Files) -> u64 {
    read_state(&files.state)
        .expect("read")
        .expect("state")
        .offset
}

#[test]
fn a_first_run_pages_no_history_then_each_identity_once() {
    let dir = scratch("first");
    let files = Files::under(&dir);
    append(&files, &held("old", "2026-12-08T09:00:00+00:00"));
    let (ran, bodies) = one(&files, vec![]);
    assert_eq!((ran.paged, bodies.len()), (0, 0), "history is not paged");
    append(&files, &held("t1", "2026-12-08T10:00:00+00:00"));
    let (ran, bodies) = one(&files, vec![]);
    assert_eq!(ran.paged, 1);
    assert!(bodies[0]["content"]
        .as_str()
        .expect("content")
        .starts_with("HELD p/t1 - T"));
    // The same event again the same day (a relaunch held again): none.
    append(&files, &held("t1", "2026-12-08T11:00:00+00:00"));
    let (ran, bodies) = one(&files, vec![]);
    assert_eq!((ran.paged, bodies.len()), (0, 0));
    // A torn tail waits; once whole it pages.
    append(
        &files,
        "{\"at\":\"2026-12-08T12:00:00+00:00\",\"kind\":\"ticket_held\",",
    );
    assert_eq!(one(&files, vec![]).0.paged, 0);
    append(&files, "\"programme\":\"p\",\"ticket\":\"t2\"}\n");
    assert_eq!(one(&files, vec![]).0.paged, 1);
}

#[test]
fn eight_pages_go_out_five_then_three() {
    let dir = scratch("cap");
    let files = Files::under(&dir);
    one(&files, vec![]);
    for n in 0..8 {
        append(&files, &held(&format!("t{n}"), "2026-12-08T10:00:00+00:00"));
    }
    assert_eq!(one(&files, vec![]).0.paged, 5);
    assert_eq!(one(&files, vec![]).0.paged, 3);
    assert_eq!(one(&files, vec![]).0.paged, 0);
}

#[test]
fn a_transient_failure_keeps_the_line_and_a_refusal_moves_on() {
    let dir = scratch("fail");
    let files = Files::under(&dir);
    one(&files, vec![]);
    append(&files, &held("t1", "2026-12-08T10:00:00+00:00"));
    append(&files, &held("t2", "2026-12-08T10:00:00+00:00"));
    let (ran, bodies) = one(&files, vec![Posted::Transient("HTTP 500".into())]);
    assert!(ran.failed);
    assert_eq!(
        (ran.paged, bodies.len()),
        (0, 1),
        "stopped at the first failure"
    );
    let (ran, bodies) = one(&files, vec![Posted::Refused("HTTP 400".into())]);
    assert_eq!((ran.paged, bodies.len()), (1, 2), "t1 refused, t2 paged");
    let (ran, bodies) = one(&files, vec![]);
    assert_eq!(
        (ran.paged, bodies.len()),
        (0, 0),
        "a refused page is not retried"
    );
    let state = read_state(&files.state).expect("read").expect("state");
    assert!(state
        .last_error
        .as_deref()
        .is_some_and(|error| error.contains("400")));
    // A gone webhook stops the run and keeps the line.
    append(&files, &held("t3", "2026-12-08T10:00:00+00:00"));
    assert_eq!(
        one(&files, vec![Posted::Gone("HTTP 404".into())]).0.paged,
        0
    );
    assert_eq!(one(&files, vec![]).0.paged, 1);
}

/// A state whose digest for 2026-12-07 is due, with a day's logs.
fn digest_world(name: &str) -> (PathBuf, Files) {
    let dir = scratch(name);
    let files = Files::under(&dir);
    let mut state = State {
        offset: 0,
        digest_day: Some("2026-12-06".into()),
        ..State::default()
    };
    state.spend_by_day.insert(
        "2026-12-07".into(),
        DaySpend {
            spend_micros: 1_500_000,
            complete: true,
        },
    );
    write_state(&files.state, &state).expect("state");
    append(&files, &held("t1", "2026-12-07T10:00:00+00:00"));
    let pass = dir.join("drive/0123456789ab-p");
    std::fs::create_dir_all(&pass).expect("drive");
    std::fs::write(
        pass.join("pass.log"),
        "2026-12-07T09:00:00+00:00 launched t1 abc\n2026-12-07T09:00:01+00:00 pass launched=1 events=0 held=0 failed=0\n",
    )
    .expect("pass.log");
    (dir, files)
}

#[test]
fn the_digest_goes_out_once_for_yesterday_with_its_spend() {
    let (_dir, files) = digest_world("digest");
    let (ran, bodies) = one(&files, vec![]);
    assert_eq!(ran.digest, DigestOutcome::Posted);
    let text = bodies.last().expect("digest")["content"]
        .as_str()
        .expect("text")
        .to_string();
    assert!(
        text.starts_with("Digest for 2026-12-07 (00:00-24:00 UTC)\n"),
        "{text}"
    );
    assert!(text.contains("started (1): p/t1\n"), "{text}");
    assert!(text.contains("held (1): p/t1\n"), "{text}");
    assert!(
        text.ends_with("spend (notional, lower bound): USD 1.50"),
        "{text}"
    );
    assert_eq!(one(&files, vec![]).0.digest, DigestOutcome::NotDue);
}

#[test]
fn a_refused_digest_is_not_retried_and_a_gone_webhook_skips_it() {
    let (_dir, files) = digest_world("digest-refused");
    let (ran, _) = one(&files, vec![Posted::Refused("HTTP 400".into())]);
    assert_eq!(ran.digest, DigestOutcome::Refused);
    assert_eq!(one(&files, vec![]).0.digest, DigestOutcome::NotDue);
    let (_dir, files) = digest_world("digest-gone");
    // A fresh page goes first and finds the webhook gone.
    append(&files, &held("t2", "2026-12-08T10:00:00+00:00"));
    let (ran, bodies) = one(&files, vec![Posted::Gone("HTTP 404".into())]);
    assert_eq!(ran.digest, DigestOutcome::Skipped);
    assert_eq!(bodies.len(), 1, "no digest post after a gone webhook");
}

#[test]
fn an_absent_webhook_posts_nothing_and_a_loose_one_is_refused() {
    let dir = scratch("webhook");
    let path = dir.join("hook");
    assert!(matches!(read_webhook(&path), Webhook::Absent(_)));
    std::fs::write(&path, format!("{URL}\n")).expect("write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        let Webhook::Refused(line) = read_webhook(&path) else {
            panic!("a loose file is refused");
        };
        assert!(line.contains("chmod 600"), "{line}");
        assert!(!line.contains("SECRET"), "{line}");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
    }
    let Webhook::Ready(url) = read_webhook(&path) else {
        panic!("ready");
    };
    assert_eq!(format!("{url:?}"), "WebhookUrl(<redacted>)");
    std::fs::write(&path, "https://discord.com/api/webhooks/1/a\"b").expect("write");
    assert!(matches!(read_webhook(&path), Webhook::Refused(_)));
    std::fs::write(&path, "https://example.com/api/webhooks/1/a").expect("write");
    assert!(matches!(read_webhook(&path), Webhook::Refused(_)));
    assert!(matches!(read_webhook(&dir), Webhook::Refused(_)));
    let files = Files::under(&dir);
    let make = |_url: WebhookUrl| -> Box<dyn Poster> { panic!("nothing posts") };
    let ran = run(
        &files,
        &Webhook::Absent(path),
        &make,
        clock(),
        &args(),
        None,
    );
    assert_eq!(ran.digest, DigestOutcome::Off);
    assert!(!ran.failed);
}

#[test]
fn the_url_is_in_no_argument() {
    let args = curl_args(Path::new("/tmp/body.json"), Protocols::HttpsOnly);
    assert!(args.iter().all(|arg| !arg.contains("discord")));
    assert!(args.windows(2).any(|pair| pair == ["--proto", "=https"]));
    assert!(args.windows(2).any(|pair| pair == ["-K", "-"]));
}

#[test]
fn each_http_code_maps_to_its_outcome() {
    assert_eq!(outcome_of("204", ""), Posted::Ok);
    assert!(matches!(outcome_of("429", ""), Posted::Transient(_)));
    assert!(matches!(outcome_of("503", ""), Posted::Transient(_)));
    assert!(matches!(outcome_of("000", "timeout"), Posted::Transient(_)));
    assert!(matches!(outcome_of("", ""), Posted::Transient(_)));
    for code in ["401", "403", "404"] {
        assert!(matches!(outcome_of(code, ""), Posted::Gone(_)), "{code}");
    }
    assert!(matches!(outcome_of("400", ""), Posted::Refused(_)));
}

#[test]
fn a_digest_day_must_be_before_today() {
    let now = clock().now;
    assert!(parse_digest_day("2026-12-07", now).is_ok());
    assert!(parse_digest_day("2026-12-08", now).is_err());
    assert!(parse_digest_day("12/07/2026", now).is_err());
}

/// An HTTP server answering each request with the next of `statuses`;
/// returns its webhook-shaped URL and, once joined, the requests.
fn listen(statuses: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let url = format!("http://127.0.0.1:{port}/api/webhooks/1/SECRET");
    let handle = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for status in statuses {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut head = String::new();
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("line");
                if let Some(declared_length) =
                    line.to_ascii_lowercase().strip_prefix("content-length:")
                {
                    length = declared_length.trim().parse().expect("length");
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).expect("body");
            let mut stream = stream;
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .expect("answer");
            requests.push(head + &String::from_utf8_lossy(&body));
        }
        requests
    });
    (url, handle)
}

fn loopback(url: &str, bodies: PathBuf) -> Curl {
    Curl {
        url: WebhookUrl(url.to_string()),
        body_dir: bodies,
        protocols: Protocols::WithHttp,
    }
}

#[test]
fn unreadable_events_fail_the_run_and_keep_the_state() {
    let dir = scratch("unreadable");
    let files = Files::under(&dir);
    let (first, _) = one(&files, vec![]);
    assert!(!first.failed);
    let state_before = std::fs::read(&files.state).expect("state");
    let _removed = std::fs::remove_file(&files.events); // absent when nothing was logged
    std::fs::create_dir_all(&files.events).expect("events as a directory");
    let (ran, posted) = one(&files, vec![]);
    assert!(ran.failed, "an unreadable events file is not empty");
    assert!(posted.is_empty());
    assert_eq!(std::fs::read(&files.state).expect("state"), state_before);
}

/// The plan's pilot: real curl through `run`, twice, then a 500, then a
/// forced `--digest` that leaves `digest_day` alone.
#[test]
fn curl_pages_once_through_run_and_a_500_keeps_the_cursor() {
    Command::new("curl")
        .arg("--version")
        .output()
        .expect("curl is installed: the pager posts through it");
    let dir = scratch("curl");
    let files = Files::under(&dir);
    let (url, server) = listen(vec![
        "204 No Content",
        "500 Internal Server Error",
        "204 No Content",
        "204 No Content",
    ]);
    let bodies = files.bodies.clone();
    let make =
        move |_url: WebhookUrl| -> Box<dyn Poster> { Box::new(loopback(&url, bodies.clone())) };
    let webhook = Webhook::Ready(WebhookUrl(URL.into()));
    let tick = |files: &Files| unbusy(|| run(files, &webhook, &make, clock(), &args(), None));
    tick(&files);
    append(&files, &held("t1", "2026-12-08T10:00:00+00:00"));
    assert_eq!(tick(&files).paged, 1, "one POST");
    append(&files, &held("t1", "2026-12-08T11:00:00+00:00"));
    assert_eq!(tick(&files).paged, 0, "then none");
    append(&files, &held("t2", "2026-12-08T11:00:00+00:00"));
    let before = offset(&files);
    let ran = tick(&files);
    assert!(ran.failed && ran.paged == 0);
    assert_eq!(offset(&files), before, "the 500 keeps the cursor");
    let day = NaiveDate::from_ymd_opt(2026, 12, 6).expect("day");
    let forced = unbusy(|| run(&files, &webhook, &make, clock(), &args(), Some(day)));
    assert_eq!(forced.paged, 1, "the kept line pages first");
    assert_eq!(forced.digest, DigestOutcome::Posted);
    let state = read_state(&files.state).expect("read").expect("state");
    assert_eq!(
        state.digest_day.as_deref(),
        Some("2026-12-07"),
        "a forced digest leaves digest_day"
    );
    let requests = server.join().expect("server");
    assert_eq!(requests.len(), 4);
    assert!(
        requests[3].contains("\"content\":\"Digest for 2026-12-06 "),
        "{}",
        requests[3]
    );
    assert!(
        requests[0].starts_with("POST /api/webhooks/1/SECRET "),
        "{}",
        requests[0]
    );
    assert!(
        requests[0].contains("\"content\":\"HELD p/t1 - T\\n"),
        "{}",
        requests[0]
    );
    assert_eq!(
        std::fs::read_dir(&files.bodies).expect("dir").count(),
        0,
        "no body file left"
    );
}

#[test]
fn a_curl_error_never_carries_the_url() {
    Command::new("curl")
        .arg("--version")
        .output()
        .expect("curl is installed");
    // A port nobody listens on: curl fails to connect and names the host.
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port();
    let url = format!("http://127.0.0.1:{port}/api/webhooks/1/SECRETtoken");
    let dir = scratch("redact");
    let Posted::Transient(why) = loopback(&url, dir.join("bodies")).post(&rules::body("x")) else {
        panic!("a refused connection is transient");
    };
    assert!(!why.contains("SECRET"), "{why}");
    assert_eq!(
        redact(&format!("curl: (7) Failed {url}\nmore"), &WebhookUrl(url)),
        "curl: (7) Failed <webhook>"
    );
}
