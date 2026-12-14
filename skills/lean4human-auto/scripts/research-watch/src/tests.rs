use super::*;
use serde_json::json;
use std::os::unix::process::ExitStatusExt;
use tungstenite::protocol::Role;

fn paper(value: Value) -> Paper {
    serde_json::from_value(value).unwrap()
}

fn candidate() -> Candidate {
    Candidate {
        task: Task::Review,
        event_id: "review:paper-1:pending".into(),
        id: "paper-1".into(),
    }
}

#[test]
fn identifier_alphabet_and_length_are_bounded() {
    for b in 0..=u8::MAX {
        assert_eq!(policy::id_byte(b), b.is_ascii_alphanumeric() || b == b'-');
    }
    assert!(valid_id(&"A-9z".repeat(40)));
    for bad in ["", "abc_", "../", "é", &"a".repeat(161)] {
        assert!(!valid_id(bad));
    }
}

#[test]
fn proof_candidates_require_an_open_problem_and_a_valid_prefixed_id() {
    let rows: ProofPage = serde_json::from_value(json!({"problems":[
        {"problemId":"L4H-a","status":"proved"},
        {"problemId":"L4H-b","status":"unproved"},
        {"problemId":"bad","status":"unproved"},
        {"problemId":"L4H-c/d","status":"unproved"}
    ]}))
    .unwrap();
    let events = proof_candidates(&rows.problems);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_id, "proof:L4H-b");
}

#[test]
fn acknowledged_events_are_idempotent_and_claims_block_new_acknowledgments() {
    use policy::{acknowledgment, Ack};
    assert!(matches!(
        acknowledgment(true, true, false),
        Ack::AlreadySeen
    ));
    assert!(matches!(
        acknowledgment(false, true, true),
        Ack::ClaimPending
    ));
    assert!(matches!(acknowledgment(false, false, false), Ack::Reject));
    assert!(matches!(acknowledgment(false, false, true), Ack::Record));
}

#[test]
fn diagnostics_are_strictly_read_only_even_during_an_active_session() {
    let mut config = claim_fixture("diagnostics");
    let dir = config.state.clone();
    let parse = |args: &[&str]| {
        Config::parse(
            ["--diagnose", "--state-dir", dir.to_str().unwrap()]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_owned),
        )
    };
    assert!(parse(&[]).unwrap().diagnose);
    for flag in ["--session", "--once", "--staging", "--http"] {
        assert!(parse(&[flag]).is_err());
    }
    assert!(parse(&["--ack", "secret"]).is_err());
    let read = || diagnostics::report(&dir);
    assert_eq!(read()["run"], Value::Null);
    assert_eq!(read()["work"], Value::Null);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let lock = private_file(&dir.join("coordinator.lock")).unwrap();
    lock.try_lock().unwrap();
    config.start_diagnostics();
    config.observe(Phase::WebsocketReady);
    let ready = read();
    assert_eq!(ready["run"]["mode"], "public");
    assert_eq!(ready["run"]["ready_expected"], true);
    assert_eq!(ready["run"]["active"], true);
    assert_eq!(ready["run"]["last_ready"]["phase"], "websocket_ready");
    assert!(ready["run"]["last_ready"]["at"].is_u64());
    config.observe(Phase::Disconnected);
    assert_eq!(read()["run"]["last_failure"]["phase"], "disconnected");
    assert_eq!(read()["run"]["phase"], "disconnected");
    assert_eq!(read()["run"]["last_ready"], ready["run"]["last_ready"]);
    drop(config);
    assert_eq!(read()["run"]["active"], false);
    assert_eq!(read()["run"]["phase"], "disconnected");
    fs::write(dir.join("run.json"), b"malformed: private").unwrap();
    fs::write(dir.join("events.json"), b"private").unwrap();
    assert_eq!(read(), json!({"run":null,"work":null}));
    assert_eq!(fs::read(dir.join("events.json")).unwrap(), b"private");
    drop(lock);
    for file in ["run.json", "events.json", "coordinator.lock"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::remove_dir(&dir).unwrap();
    assert!(run(&parse(&[]).unwrap()).is_ok());
    assert!(!dir.exists());
}

#[test]
fn local_single_check_finishes_without_readiness_or_diagnostic_side_effects() {
    let mut config = claim_fixture("single-check");
    config.session = false;
    config.once = true;
    config.http = true;
    config.tasks = BTreeSet::from([Task::Discovery]);
    run(&config).unwrap();
    let dir = &config.state;
    let report = diagnostics::report(dir);
    assert_eq!(report["run"]["mode"], "once");
    assert_eq!(report["run"]["phase"], "finished");
    assert_eq!(report["run"]["active"], false);
    assert_eq!(report["run"]["ready_expected"], false);
    assert!(report["run"]["last_ready"].is_null());
    assert_eq!(report["work"]["candidate"]["task"], "discovery");
    assert_eq!(report["work"]["candidate_pending"], true);
    let previous = fs::read(dir.join("run.json")).unwrap();
    config.ack = Some(
        read_history(dir)["pending"]["event_id"]
            .as_str()
            .unwrap()
            .to_owned(),
    );
    run(&config).unwrap();
    assert_eq!(fs::read(dir.join("run.json")).unwrap(), previous);
    assert_eq!(diagnostics::report(dir)["work"]["candidate_pending"], false);
    fs::remove_file(dir.join("run.json")).unwrap();
    std::os::unix::fs::symlink("events.json", dir.join("run.json")).unwrap();
    assert!(diagnostics::report(dir)["run"].is_null());
    for file in ["run.json", "events.json", "coordinator.lock"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn personal_sessions_default_to_private_and_never_fall_back_on_partial_identity() {
    let parse = |args: &[&str]| {
        Config::parse(
            [
                "--state-dir",
                "/private/watch",
                "--task",
                "proof",
                "--session",
            ]
            .into_iter()
            .chain(args.iter().copied())
            .map(str::to_owned),
        )
    };
    assert!(!parse(&[]).unwrap().interactive);
    let personal = ["--nyxid-service", "svc", "--nyxid-subject", "alice"];
    assert!(parse(&personal).unwrap().interactive);
    assert!(
        parse(&[&personal[..], &["--staging"]].concat())
            .unwrap()
            .interactive
    );
    for incomplete in [
        &personal[..2],
        &personal[2..],
        &["--nyxid-slug", "only-slug"],
        &["--nyxid-service", "svc", "--nyxid-subject", " "],
        &["--nyxid-service", "", "--nyxid-subject", "alice"],
    ] {
        assert!(parse(incomplete).is_err());
    }
}

#[test]
fn private_dispatch_requires_a_session_and_pinned_identity() {
    let parse = |args: &[&str]| {
        Config::parse(
            ["--state-dir", "/private/watch", "--interactive"]
                .into_iter()
                .chain(args.iter().copied())
                .map(str::to_owned),
        )
    };
    assert!(parse(&[]).is_err());
    assert!(parse(&["--session", "--nyxid-subject", "alice"]).is_err());
    let valid = [
        "--session",
        "--nyxid-service",
        "svc",
        "--nyxid-subject",
        "alice",
    ];
    assert!(parse(&valid).is_ok());
    for clash in ["--http", "--once"] {
        assert!(parse(&[&valid[..], &[clash]].concat()).is_err());
    }
    let staging = parse(&[&valid[..], &["--staging"]].concat()).unwrap();
    assert_eq!(staging.state, PathBuf::from("/private/watch/staging"));
}

#[test]
fn subscribed_sources_rotate_without_unselected_reads() {
    let parse = |extra: &[&str]| {
        Config::parse(
            ["--state-dir", "/private/watch", "--once"]
                .into_iter()
                .chain(extra.iter().copied())
                .map(str::to_owned),
        )
    };
    assert!(parse(&["--task", "bogus"]).is_err());
    assert!(parse(&["--task", ""]).is_err());
    assert!(parse(&["--nyxid-service", "incomplete"]).is_err());
    let all = parse(&[]).unwrap();
    assert_eq!(
        all.tasks,
        BTreeSet::from([Task::Review, Task::Revision, Task::Discovery, Task::Proof])
    );
    let public = wait_for_event(
        &all,
        &History::default(),
        || {
            Ok(feed([snapshot(
                json!([{"id":"public","status":"pending"}]),
                json!([]),
            )]))
        },
        &mut |_| panic!("public notification has no credentials"),
        Instant::now,
    )
    .unwrap()
    .unwrap();
    assert_eq!(public.event_id, "review:public:pending");
    let config = parse(&["--task", "revision", "--task", "discovery"]).unwrap();
    let mut history = History::default();
    let receive = |history: &History| {
        let frame = Message::text(json!({"type":"research",
            "papers":[{"id":"r","status":"pending"}],
            "revisions":[{"id":"a","status":"changes-requested"},{"id":"b","status":"changes-requested"}],
            "problems":[{"problemId":"L4H-X","status":"unproved"}],
            "discoveryDay":20800}).to_string());
        wait_for_event(
            &config,
            history,
            || Ok(feed([frame])),
            &mut |_| panic!("no external reads"),
            Instant::now,
        )
        .unwrap()
    };
    for expected in ["revision:a", "discovery:20800", "revision:b"] {
        let event = receive(&history).unwrap();
        assert_eq!(event.event_id, expected);
        history.last = Some(event.task);
        history.seen.insert(event.event_id);
    }
    assert!(receive(&history).is_none());
}

#[test]
fn revision_http_checks_public_successors_and_pagination() {
    let config = Config::parse(
        [
            "--state-dir",
            "/private/watch",
            "--task",
            "revision",
            "--once",
        ]
        .map(str::to_owned),
    )
    .unwrap();
    let mut urls = Vec::new();
    let mut execute = |cmd: &mut Command| {
        assert_eq!(cmd.get_program(), "curl");
        let url = cmd.get_args().last().unwrap().to_str().unwrap();
        urls.push(url.to_owned());
        let rows = match url.strip_prefix(ORIGIN).unwrap() {
            "/api/v1/papers?status=changes-requested" => json!({"papers":[
                {"id":"old","status":"changes-requested"},{"id":"busy","status":"changes-requested"}],"nextCursor":"c"}),
            "/api/v1/papers?status=changes-requested&before=c" => {
                json!({"papers":[{"id":"ok","status":"changes-requested"}]})
            }
            "/api/v1/papers/old/versions" => {
                json!({"papers":[{"id":"fresh","status":"changes-requested"},{"id":"old","status":"changes-requested"}]})
            }
            "/api/v1/papers/busy/versions" => {
                json!({"papers":[{"id":"busy","status":"changes-requested"}],"nextCursor":"next"})
            }
            "/api/v1/papers/busy/versions?before=next" => {
                json!({"papers":[{"id":"active","status":"pending"}]})
            }
            "/api/v1/papers/ok/versions" => {
                json!({"papers":[{"id":"ok","status":"changes-requested"}]})
            }
            _ => panic!("unexpected URL {url}"),
        };
        output(rows)
    };
    let event = wait_for_event(
        &config,
        &History::default(),
        || Ok(feed([snapshot(json!([]), json!([]))])),
        &mut execute,
        Instant::now,
    )
    .unwrap()
    .unwrap();
    assert_eq!(event.event_id, "revision:ok");
    assert_eq!(urls.len(), 6);
}

#[test]
fn http_is_opt_in_and_cannot_change_an_acknowledgement() {
    let watch = ["--state-dir", "/private/watch", "--task", "proof"];
    let parse = |args: &[&str]| Config::parse(args.iter().map(|arg| (*arg).to_owned()));
    assert!(parse(&[&watch[..], &["--http", "--once"]].concat()).is_ok());
    assert!(parse(&["--state-dir", "/private/watch", "--ack", "e", "--http"]).is_err());
}

#[test]
fn session_only_sends_an_optional_family_and_staging_is_public_proof_only() {
    let parse = |extra: &[&str]| {
        Config::parse(
            ["--state-dir", "/private/watch", "--task", "proof"]
                .into_iter()
                .chain(extra.iter().copied())
                .map(str::to_owned),
        )
    };
    assert!(parse(&["--session"]).is_ok());
    assert!(parse(&["--session", "--staging", "--family", "gpt"]).is_ok());
    for options in [
        vec!["--session", "--family", "private-model-id"],
        vec!["--session", "--once"],
        vec!["--session", "--http"],
        vec!["--session", "--staging", "--nyxid-subject", "private"],
        vec!["--session", "--staging", "--task", "review"],
        vec!["--family", "gpt"],
        vec!["--staging"],
    ] {
        assert!(parse(&options).is_err(), "{options:?}");
    }
}

fn feed(frames: impl IntoIterator<Item = Message>) -> WebSocket<io::Cursor<Vec<u8>>> {
    let mut server = WebSocket::from_raw_socket(io::Cursor::new(Vec::new()), Role::Server, None);
    for frame in frames {
        server.send(frame).unwrap();
    }
    let mut wire = server.into_inner();
    wire.set_position(0);
    WebSocket::from_raw_socket(wire, Role::Client, None)
}

fn snapshot(papers: Value, problems: Value) -> Message {
    Message::text(json!({"type":"research", "papers":papers, "problems":problems}).to_string())
}

fn proof_watch() -> Config {
    Config::parse(["--state-dir", "/private/watch", "--task", "proof"].map(str::to_owned)).unwrap()
}

fn output(data: Value) -> io::Result<Output> {
    Ok(Output {
        status: std::process::ExitStatus::from_raw(0),
        stdout: serde_json::to_vec(&data).unwrap(),
        stderr: Vec::new(),
    })
}

#[test]
fn waits_on_the_same_socket_for_an_unseen_proof_without_any_external_read() {
    let mut history = History::default();
    history.seen.insert("proof:L4H-1".into());
    let frame = |id| {
        snapshot(
            json!([{"id":"private-review-not-selected", "status":"pending"}]),
            json!([{"problemId":id,"status":"unproved"}]),
        )
    };
    let frames = [
        frame("L4H-1"),
        frame("L4H-1"),
        Message::Ping(vec![1].into()),
        frame("L4H-2"),
    ];
    let event = wait_for_event(
        &proof_watch(),
        &history,
        || Ok(feed(frames)),
        &mut |_| panic!("unexpected command"),
        Instant::now,
    )
    .unwrap()
    .unwrap();
    assert_eq!(event.event_id, "proof:L4H-2");
}

#[test]
fn once_uses_the_first_complete_snapshot_even_if_empty() {
    let config = Config {
        once: true,
        ..proof_watch()
    };
    let frames = [
        Message::Ping(Default::default()),
        snapshot(json!([]), json!([])),
    ];
    assert_eq!(
        wait_for_event(
            &config,
            &History::default(),
            || Ok(feed(frames)),
            &mut |_| panic!("unexpected command"),
            Instant::now
        )
        .unwrap(),
        None
    );
}

#[test]
fn default_recovers_from_transport_failures_and_http_skips_the_socket() {
    for (http, frames) in [
        (true, None),
        (false, None),
        (false, Some(vec![])),
        (false, Some(vec![Message::text("invalid")])),
        (
            false,
            Some(vec![Message::text(r#"{"type":"unavailable"}"#)]),
        ),
        (
            false,
            Some(vec![Message::text(r#"{"type":"research","papers":[]}"#)]),
        ),
        (
            false,
            Some(vec![snapshot(json!([]), json!([])), Message::Close(None)]),
        ),
    ] {
        let config = Config {
            http,
            ..proof_watch()
        };
        let mut calls = 0;
        let candidate = wait_for_event(
            &config,
            &History::default(),
            || {
                assert!(!http);
                Ok(feed(
                    frames
                        .ok_or(io::ErrorKind::TimedOut)
                        .map_err(io::Error::from)?,
                ))
            },
            &mut |command| {
                calls += 1;
                assert_eq!(command.get_program(), "curl");
                assert_eq!(
                    command.get_args().last().unwrap(),
                    "https://lean4human.org/api/v1/problems?status=unproved&limit=50"
                );
                output(json!({"problems":[{"problemId":"L4H-3", "status":"unproved"}]}))
            },
            Instant::now,
        )
        .unwrap()
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(candidate.event_id, "proof:L4H-3");
    }
}

fn review_watch() -> Config {
    Config {
        tasks: BTreeSet::from([Task::Review]),
        service: Some("service-1".into()),
        subject: Some("subject-1".into()),
        ..Config::default()
    }
}

#[test]
fn rechecks_personal_activity_on_heartbeat_without_a_public_change() {
    let public = snapshot(json!([{"id":"paper-1","status":"pending"}]), json!([]));
    let frames = [public.clone(), public, Message::Ping(Default::default())];
    let start = Instant::now();
    let mut ticks = [
        start,
        start,
        start + INTERVAL - Duration::from_secs(1),
        start + INTERVAL,
    ]
    .into_iter();
    let mut expected = [
        (
            "api/v1/me",
            json!({"serviceId":"service-1","subject":"subject-1"}),
        ),
        (
            "api/v1/account/agent-activity",
            json!({"papers":[{"id":"active","status":"pending","assignment":{}}]}),
        ),
        (
            "api/v1/me",
            json!({"serviceId":"service-1","subject":"subject-1"}),
        ),
        ("api/v1/account/agent-activity", json!({"papers":[]})),
    ]
    .into_iter();
    let event = wait_for_event(
        &review_watch(),
        &History::default(),
        || Ok(feed(frames)),
        &mut |command| {
            let (path, response) = expected.next().unwrap();
            assert_eq!(command.get_program(), "nyxid");
            assert_eq!(command.get_args().nth(3).unwrap(), path);
            output(response)
        },
        || ticks.next().unwrap(),
    )
    .unwrap();
    assert_eq!(event, Some(candidate()));
    assert!(expected.next().is_none());
}

#[test]
fn wrong_account_is_not_a_transport_failure() {
    let config = Config {
        once: true,
        ..review_watch()
    };
    let frame = snapshot(json!([{"id":"paper-1","status":"pending"}]), json!([]));
    let mut calls = 0;
    let error = wait_for_event(
        &config,
        &History::default(),
        || Ok(feed([frame])),
        &mut |command| {
            calls += 1;
            assert_eq!(command.get_program(), "nyxid");
            output(json!({"serviceId":"service-1", "subject":"other-user"}))
        },
        Instant::now,
    )
    .unwrap_err();
    assert_eq!(calls, 1);
    assert!(error.to_string().contains("comparison"));
}

#[test]
fn public_review_excludes_own_and_reviewed_versions() {
    let public = ["mine", "done", "new-paper", "invalid/id"]
        .into_iter()
        .map(|id| paper(json!({"id": id, "status": "pending"})))
        .collect::<Vec<_>>();
    let private = vec![
        paper(json!({"id": "mine", "status": "pending", "submission": {}})),
        paper(json!({"id": "done", "status": "pending", "review": {}})),
    ];
    let tasks = paper_candidates(&public, private);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, "new-paper");
}

#[test]
fn active_assignment_holds_review_dispatch() {
    let public = vec![paper(json!({"id": "new", "status": "pending"}))];
    let activity = vec![paper(
        json!({"id": "current", "status": "pending", "assignment": {}}),
    )];
    assert!(paper_candidates(&public, activity).is_empty());
}

#[test]
fn cursor_walk_preserves_empty_and_repeated_cursor_semantics() {
    let mut visited = Vec::new();
    let rows = papers(|cursor| {
        visited.push(cursor.map(str::to_owned));
        Ok(match cursor {
            None => json!({"papers": [], "nextCursor": "page-2"}),
            Some("page-2") => json!({"papers": [{"id": "new", "status": "pending"}]}),
            _ => unreachable!(),
        })
    })
    .unwrap();
    assert_eq!(visited, [None, Some("page-2".into())]);
    assert_eq!(rows[0].id, "new");
    let error = papers(|_| Ok(json!({"papers": [], "nextCursor": "again"}))).unwrap_err();
    assert!(error.to_string().contains("repeated"));
}

#[test]
fn production_review_reads_only_on_the_verified_route() {
    let config = Config::parse(
        [
            "--task",
            "review",
            "--state-dir",
            "/watch-state",
            "--nyxid-slug",
            "lean4human-personal-review",
            "--nyxid-service",
            "service-1",
            "--nyxid-subject",
            "subject-1",
        ]
        .map(str::to_owned),
    )
    .unwrap();
    let mut expected = [
        (
            "nyxid",
            "api/v1/me",
            json!({"serviceId": "service-1", "subject": "subject-1"}),
        ),
        (
            "nyxid",
            "api/v1/account/agent-activity",
            json!({"papers": []}),
        ),
        (
            "curl",
            "https://lean4human.org/api/v1/papers?status=adjudicating",
            json!({"papers": []}),
        ),
        (
            "curl",
            "https://lean4human.org/api/v1/papers?status=pending",
            json!({"papers": [{"id": "paper-1", "status": "pending"}]}),
        ),
    ]
    .into_iter();
    let events = review(&config, &mut |command| {
        let (program, path, response) = expected.next().unwrap();
        assert_eq!(command.get_program(), program);
        let args: Vec<_> = command.get_args().collect();
        if program == "nyxid" {
            assert_eq!(
                args,
                [
                    "proxy",
                    "request",
                    "lean4human-personal-review",
                    path,
                    "--method",
                    "GET",
                    "--via-service",
                    "service-1",
                    "--output",
                    "json"
                ],
            );
        } else {
            assert_eq!(
                args,
                [
                    "--disable",
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--max-time",
                    "20",
                    "--proto",
                    "=https",
                    path
                ],
            );
        }
        Ok(Output {
            status: std::process::ExitStatus::from_raw(0),
            stdout: serde_json::to_vec(&response).unwrap(),
            stderr: Vec::new(),
        })
    })
    .unwrap();
    assert!(expected.next().is_none());
    assert_eq!(events, [candidate()]);

    let mut calls = 0;
    let error = review(&config, &mut |_| {
        calls += 1;
        Ok(Output {
            status: std::process::ExitStatus::from_raw(0),
            stdout: br#"{"serviceId":"other","subject":"subject-1"}"#.to_vec(),
            stderr: Vec::new(),
        })
    })
    .unwrap_err();
    assert_eq!(calls, 1);
    assert!(error.to_string().contains("comparison"));
}

#[test]
fn a_failed_read_preserves_its_exit_and_keeps_response_bytes_private() {
    let error = proofs(&mut |_| {
        Ok(Output {
            status: std::process::ExitStatus::from_raw(28 << 8),
            stdout: br#"{"problems":[]}"#.to_vec(),
            stderr: b"private diagnostics".to_vec(),
        })
    })
    .unwrap_err()
    .to_string();
    assert!(error.contains("public Lean4Human read"));
    assert!(error.contains("28"));
    assert!(!error.contains("private diagnostics"));
}

#[test]
fn finds_only_new_events_of_the_requested_kind() {
    let cfg = Config {
        tasks: BTreeSet::from([Task::Review]),
        ..Config::default()
    };
    let event = candidate();
    let fetch = |_: &Config, task: Task| {
        assert_eq!(task, Task::Review);
        Ok(vec![event.clone()])
    };
    let mut history = History::default();
    assert_eq!(
        find_event(&cfg, &history, fetch).unwrap(),
        Some(event.clone())
    );
    history.seen.insert(event.event_id.clone());
    assert_eq!(find_event(&cfg, &history, fetch).unwrap(), None);
}

#[test]
fn persists_the_event_until_its_exact_acknowledgment() {
    let dir = env::temp_dir().join(format!("lean4human-watch-{}-ack", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let event = candidate();
    let mut history = History {
        pending: Some(event.clone()),
        claim: None,
        ..History::default()
    };
    save(&dir, &history).unwrap();
    let read = || {
        serde_json::from_reader::<_, History>(File::open(dir.join("events.json")).unwrap()).unwrap()
    };
    assert!(acknowledge(&dir, &mut history, "wrong").is_err());
    assert_eq!(read().pending, Some(event.clone()));
    let mut narrowed = proof_watch();
    narrowed.state = dir.clone();
    select_pending(&narrowed, &mut history).unwrap();
    assert_eq!(read().deferred, vec![event.clone()]);
    assert!(read().pending.is_none());
    history = read();
    let other = discovery(Some(20800)).unwrap().remove(0);
    history.pending = Some(other.clone());
    narrowed.tasks.insert(Task::Review);
    select_pending(&narrowed, &mut history).unwrap();
    assert_eq!(read().pending, Some(event.clone()));
    assert_eq!(read().deferred, vec![other.clone()]);
    acknowledge(&dir, &mut history, &event.event_id).unwrap();
    assert!(read().pending.is_none());
    assert_eq!(read().last, Some(Task::Review));
    narrowed.tasks.insert(Task::Discovery);
    select_pending(&narrowed, &mut history).unwrap();
    assert_eq!(read().pending, Some(other));
    assert!(read().deferred.is_empty());
    assert!(read().seen.contains(&event.event_id));
    acknowledge(&dir, &mut history, &event.event_id).unwrap();
    fs::remove_file(dir.join("events.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn session_socket() -> (
    WebSocket<std::os::unix::net::UnixStream>,
    WebSocket<std::os::unix::net::UnixStream>,
) {
    let (client, server) = std::os::unix::net::UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    (
        WebSocket::from_raw_socket(client, Role::Client, None),
        WebSocket::from_raw_socket(server, Role::Server, None),
    )
}

fn write_disclosure(dir: &Path) {
    let mut file = private_file(&dir.join("claim.json")).unwrap();
    writeln!(file,"{}",json!({"agentDisclosure":{"agents":[{"tool":"fixture","model":"fixture-v1","role":"review"}]}})).unwrap();
}

fn read_history(dir: &Path) -> Value {
    serde_json::from_reader(File::open(dir.join("events.json")).unwrap()).unwrap()
}

fn cleanup_claim_fixture(dir: &Path) {
    for file in ["claim.json", "events.json"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

fn claim_fixture(name: &str) -> Config {
    let dir = env::temp_dir().join(format!("research-{}-{name}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    Config {
        session: true,
        state: dir,
        slug: Some("personal".into()),
        ..review_watch()
    }
}

#[test]
fn review_gates_fail_before_posting() {
    let mut config = claim_fixture("reject");
    let mut history = History::default();
    let mut no_call =
        |_: &mut Command| -> io::Result<Output> { panic!("unexpected external call") };
    assert_eq!(
        claim::request(&config, &mut history, true, "c", &mut no_call).unwrap(),
        "blocked"
    );
    write_disclosure(&config.state);
    assert_eq!(
        claim::request(&config, &mut history, false, "c", &mut no_call).unwrap(),
        "blocked"
    );
    config.tasks = BTreeSet::from([Task::Proof]);
    assert_eq!(
        claim::request(&config, &mut history, true, "c", &mut no_call).unwrap(),
        "blocked"
    );
    config.tasks = BTreeSet::from([Task::Review]);
    for subject in ["other", "subject-1"] {
        let mut reads = 0;
        let status = claim::request(&config, &mut history, true, "c", &mut |cmd| {
            assert_eq!(cmd.get_args().nth(5).unwrap(), "GET");
            reads += 1;
            match reads {
                1 => output(json!({"subject":subject,"serviceId":"service-1"})),
                2 => output(json!({"papers":[],"nextCursor":"next-page"})),
                3 => output(json!({"papers":[{"id":"p","status":"pending","assignment":{}}]})),
                _ => panic!("unexpected read"),
            }
        })
        .unwrap();
        assert_eq!(reads, if subject == "other" { 1 } else { 3 });
        assert_eq!(status, "blocked");
    }
    assert!(history.claim.is_none());
    assert!(!config.state.join("events.json").exists());
    fs::remove_file(config.state.join("claim.json")).unwrap();
    fs::remove_dir(config.state).unwrap();
}

#[test]
fn assignment_and_lost_response_survive_restart_without_replaying_the_post() {
    for (name, reply, expected) in [
        (
            "assigned",
            Some(json!({"paper":{"id":"another-paper"},"assignmentId":"a-2",
           "reviewProtocol":"findings-v1","pendingFindings":[{"id":"private"}]})),
            "assigned",
        ),
        ("invalid", Some(json!({"unexpected":true})), "uncertain"),
        ("lost", None, "uncertain"),
    ] {
        let config = claim_fixture(name);
        write_disclosure(&config.state);
        let mut history = History {
            pending: Some(candidate()),
            ..History::default()
        };
        let mut calls = 0;
        let status = claim::request(&config, &mut history, true, "token", &mut |cmd| {
            calls += 1;
            assert_eq!(cmd.get_program(), "nyxid");
            let args: Vec<_> = cmd.get_args().collect();
            assert_eq!(args[2], "personal");
            match calls {
                1 => output(json!({"subject":"subject-1","serviceId":"service-1"})),
                2 => output(json!({"papers":[]})),
                3 => {
                    let file = format!("@{}", config.state.join("claim.json").display());
                    assert_eq!(
                        args,
                        [
                            "proxy",
                            "request",
                            "personal",
                            "api/v1/papers/review-task",
                            "--method",
                            "POST",
                            "--via-service",
                            "service-1",
                            "--output",
                            "json",
                            "--header",
                            "Content-Type: application/json",
                            "--data",
                            &file
                        ]
                    );
                    let saved = read_history(&config.state);
                    assert_eq!(saved["claim"]["request_id"], "token");
                    assert!(saved["claim"]["response"].is_null());
                    match reply.clone() {
                        Some(value) => output(value),
                        None => Err(io::ErrorKind::TimedOut.into()),
                    }
                }
                _ => panic!("duplicate request"),
            }
        })
        .unwrap();
        assert_eq!(calls, 3);
        assert_eq!(status, expected);
        let saved = read_history(&config.state);
        assert_eq!(saved["claim"]["response"], reply.unwrap_or(Value::Null));
        let report = diagnostics::report(&config.state);
        let work = &report["work"];
        assert_eq!(work["candidate"]["id"], "paper-1");
        assert_eq!(work["claim"]["outcome"], expected);
        assert_eq!(work["claim"]["resolution"], "pending");
        if expected == "assigned" {
            assert_eq!(work["claim"]["round"], "another-paper");
        } else {
            assert!(work["claim"]["round"].is_null());
        }
        for secret in ["subject-1", "service-1", "a-2", "private", "token"] {
            assert!(!report.to_string().contains(secret));
        }
        let mut restored: History = serde_json::from_value(saved).unwrap();
        let mut no_call =
            |_: &mut Command| -> io::Result<Output> { panic!("unexpected external call") };
        assert_eq!(
            claim::request(&config, &mut restored, true, "other", &mut no_call).unwrap(),
            "blocked"
        );
        assert!(acknowledge(&config.state, &mut restored, &candidate().event_id).is_err());
        let uncertain = expected == "uncertain";
        assert!(claim::finish(&config, &mut restored, "wrong", uncertain).is_err());
        assert!(claim::finish(&config, &mut restored, "token", !uncertain).is_err());
        claim::finish(&config, &mut restored, "token", uncertain).unwrap();
        acknowledge(&config.state, &mut restored, &candidate().event_id).unwrap();
        let archived = diagnostics::report(&config.state);
        assert_eq!(archived["work"]["claim"]["outcome"], expected);
        assert_eq!(
            archived["work"]["claim"]["resolution"],
            if uncertain { "reconciled" } else { "recorded" }
        );
        assert_eq!(
            claim::request(&config, &mut restored, true, "token", &mut no_call).unwrap(),
            "blocked"
        );
        cleanup_claim_fixture(&config.state);
    }
}

#[test]
fn empty_claim_then_busy_revision_keeps_the_original_session_receiving_candidates() {
    use std::io::BufRead;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    let dir = env::temp_dir().join(format!("research-{}-startup", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let config = Config {
        session: true,
        state: dir.clone(),
        ..review_watch()
    };
    write_disclosure(&dir);
    let (input, control) = UnixStream::pair().unwrap();
    let (out, reader) = UnixStream::pair().unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut lines = io::BufReader::new(reader).lines();
    let mut next = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
    let (socket, mut server) = session_socket();
    let mut posts = 0;
    thread::scope(|scope| {
        let mut control = control;
        let worker = scope.spawn(|| {
            let mut session =
                session::Session::new(&config, History::default(), input, out).unwrap();
            let fd = socket.get_ref().as_raw_fd();
            assert!(session
                .connected(socket, fd, &mut |cmd| {
                    match cmd.get_args().nth(3).unwrap().to_str().unwrap() {
                        "api/v1/me" => {
                            output(json!({"subject":"subject-1","serviceId":"service-1"}))
                        }
                        "api/v1/account/agent-activity" => output(json!({"papers":[]})),
                        "api/v1/papers/review-task" => {
                            posts += 1;
                            output(json!({"paper":null}))
                        }
                        other => panic!("unexpected request {other}"),
                    }
                })
                .unwrap());
        });
        server.send(snapshot(json!([]), json!([]))).unwrap();
        assert_eq!(next(), json!({"type":"ready","transport":"websocket"}));
        control.write_all(b"claim first\n").unwrap();
        assert_eq!(
            next(),
            json!({"type":"claim","request_id":"first","status":"empty"})
        );
        assert_eq!(
            read_history(&dir)["claim"]["response"],
            json!({"paper":null})
        );
        let report = diagnostics::report(&dir);
        assert!(report["work"]["candidate"].is_null());
        assert_eq!(report["work"]["claim"]["outcome"], "empty");
        control.write_all(b"recorded first\n").unwrap();
        // While a revision is running a new paper appears. No second claim until requested.
        server
            .send(snapshot(
                json!([{"id":"paper-1","status":"pending"}]),
                json!([]),
            ))
            .unwrap();
        assert_eq!(next(), json!(candidate()));
        server.send(Message::Ping(vec![7].into())).unwrap();
        assert_eq!(server.read().unwrap(), Message::Pong(vec![7].into()));
        assert_eq!(read_history(&dir)["pending"], json!(candidate()));
        control
            .write_all(b"ack review:paper-1:pending\nstop\n")
            .unwrap();
        worker.join().unwrap();
    });
    assert_eq!(posts, 1);
    assert!(read_history(&dir)["seen"]
        .as_array()
        .unwrap()
        .contains(&json!(candidate().event_id)));
    cleanup_claim_fixture(&dir);
}

#[test]
fn session_keeps_work_alive_across_reconnect_and_acknowledges_the_exact_event() {
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    let dir = env::temp_dir().join(format!(
        "lean4human-watch-{}-continuous",
        std::process::id()
    ));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let config = Config {
        session: true,
        state: dir.clone(),
        family: Some("claude".to_owned()),
        ..proof_watch()
    };
    let (input, mut control) = UnixStream::pair().unwrap();
    let (one, mut first) = session_socket();
    let (two, mut second) = session_socket();
    let frame = |id| {
        Message::text(
            json!({
                "type":"research", "presenceVersion":1, "papers":[],
                "problems":[{"problemId":id,"status":"unproved"}]
            })
            .to_string(),
        )
    };
    let read = |server: &mut WebSocket<UnixStream>| -> Value {
        serde_json::from_str(server.read().unwrap().to_text().unwrap()).unwrap()
    };
    let snapshot = || -> History {
        serde_json::from_reader(File::open(dir.join("events.json")).unwrap()).unwrap()
    };
    let mut out = Vec::new();
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let mut session =
                session::Session::new(&config, History::default(), input, &mut out).unwrap();
            for (socket, stopped) in [(one, false), (two, true)] {
                let fd = socket.get_ref().as_raw_fd();
                assert_eq!(
                    session
                        .connected(socket, fd, &mut |_| panic!("external call"))
                        .unwrap(),
                    stopped
                );
            }
        });
        first.send(frame("L4H-1")).unwrap();
        let mut report = read(&mut first);
        let id = report["session"].as_str().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert_eq!(
            report,
            json!({"type":"presence", "state":"waiting","family":"claude","session":id})
        );
        report["state"] = json!("working");
        assert_eq!(read(&mut first), report);
        assert_eq!(snapshot().pending.unwrap().id, "L4H-1");
        first.send(Message::Ping(vec![3].into())).unwrap();
        assert_eq!(first.read().unwrap(), Message::Pong(vec![3].into()));
        first.close(None).unwrap();
        second.send(frame("L4H-2")).unwrap();
        assert_eq!(read(&mut second), report);
        control.write_all(b"ack proof:L4H-1\n").unwrap();
        report["state"] = json!("waiting");
        assert_eq!(read(&mut second), report);
        report["state"] = json!("working");
        assert_eq!(read(&mut second), report);
        control.write_all(b"ack proof:L4H-1\nstop\n").unwrap();
        assert!(matches!(second.read().unwrap(), Message::Close(_)));
        worker.join().unwrap();
    });
    let persisted = snapshot();
    assert!(persisted.seen.contains("proof:L4H-1"));
    assert_eq!(persisted.pending.as_ref().unwrap().id, "L4H-2");
    let events = String::from_utf8(out).unwrap();
    let mut lines = events.lines();
    let mut replay = Vec::new();
    session::Session::new(&config, persisted, io::stdin(), &mut replay).unwrap();
    assert!(lines.next().unwrap().contains("proof:L4H-1"));
    assert_eq!(
        serde_json::from_str::<Value>(lines.next().unwrap()).unwrap(),
        json!({"type":"ready","transport":"websocket"})
    );
    assert_eq!(
        lines.next().unwrap(),
        String::from_utf8(replay).unwrap().trim()
    );
    assert_eq!(lines.next(), None);
    fs::remove_file(dir.join("events.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn legacy_snapshots_receive_no_presence_and_eof_releases_the_socket() {
    use std::os::fd::AsRawFd;
    let config = proof_watch();
    let (input, control) = std::os::unix::net::UnixStream::pair().unwrap();
    drop(control);
    let mut session =
        session::Session::new(&config, History::default(), input, Vec::new()).unwrap();
    let (socket, mut server) = session_socket();
    server.send(snapshot(json!([]), json!([]))).unwrap();
    let fd = socket.get_ref().as_raw_fd();
    assert!(session
        .connected(socket, fd, &mut |_| panic!("external call"))
        .unwrap());
    assert!(matches!(server.read().unwrap(), Message::Close(_)));
}

fn mock_github_token(cmd: &mut Command) -> io::Result<Output> {
    assert_eq!(cmd.get_program(), "gh");
    assert_eq!(
        cmd.get_args().collect::<Vec<_>>(),
        ["auth", "token", "--hostname", "github.com"],
    );
    assert!(cmd
        .get_envs()
        .any(|(key, val)| key == "GH_PROMPT_DISABLED" && val.is_some()));
    assert!(cmd
        .get_envs()
        .any(|(key, val)| key == "GH_NO_UPDATE_NOTIFIER" && val.is_some()));
    Ok(Output {
        status: std::process::ExitStatus::from_raw(0),
        stdout: b"fixture-github-token\n".to_vec(),
        stderr: vec![],
    })
}

#[test]
fn pending_review_survives_a_release_notice_at_the_session_deadline() {
    let config = claim_fixture("upgrade");
    write_disclosure(&config.state);
    let pending = History {
        pending: Some(candidate()),
        ..History::default()
    };
    save(&config.state, &pending).unwrap();
    let mut out = Vec::new();
    {
        let mut session = session::Session::new(&config, pending, io::stdin(), &mut out).unwrap();
        let now = Instant::now();
        let end = now + Duration::from_secs(7200);
        let due = session
            .deadline(now, end, &mut |_, _| panic!("early read"))
            .unwrap();
        assert!(due < end);
        assert!(
            session
                .deadline(due, end, &mut |cmd, _| {
                    if cmd.get_args().next().unwrap() == "auth" {
                        return mock_github_token(cmd);
                    }
                    output(json!([{"tag_name":"v99.0.0","draft":false,"prerelease":false}]))
                })
                .unwrap()
                > due
        );
    }
    use std::io::BufRead;
    let events: Vec<Value> = io::BufReader::new(out.as_slice())
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert_eq!(events[0], json!(candidate()));
    assert_eq!(events[1]["action"], "reload_skills");
    assert_eq!(read_history(&config.state)["pending"], events[0]);
    cleanup_claim_fixture(&config.state);
}

#[test]
fn updates_compare_both_release_families_hourly_and_emit_each_new_version_once() {
    let start = Instant::now();
    let hour = Duration::from_secs(3600);
    let mut updates = updates::Updates::new(start, "2.9.0", "my-org/skills").unwrap();
    let mut notices = Vec::new();
    assert_eq!(updates.deadline(), start + hour);
    updates
        .check(
            start + hour - Duration::from_millis(1),
            &mut notices,
            &mut |_, _| panic!("early release check"),
        )
        .unwrap();
    let mut calls = 0;
    let mut auth_deadline = None;
    let mut releases = |cmd: &mut Command, deadline| {
        if cmd.get_args().next().unwrap() == "auth" {
            auth_deadline = Some(deadline);
            return mock_github_token(cmd);
        }
        assert_eq!(Some(deadline), auth_deadline.take());
        assert_eq!(cmd.get_program(), "gh");
        assert!(cmd
            .get_envs()
            .any(|(key, val)| key == "GH_NO_UPDATE_NOTIFIER" && val.is_some()));
        assert!(cmd.get_envs().any(|(key, val)| key == "GH_TOKEN"
            && val.is_some_and(|token| token == "fixture-github-token")));
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "api",
                "--hostname",
                "github.com",
                "repos/my-org/skills/releases?per_page=100",
                "--jq",
                "[.[] | {tag_name, draft, prerelease}]",
            ]
        );
        calls += 1;
        output(json!([
            {"tag_name":"v2.9.1","draft":false,"prerelease":false},
            {"tag_name":"v2.10.0","draft":false,"prerelease":false,"html_url":"untrusted"},
            {"tag_name":"research-watch-v99.0.0","draft":false,"prerelease":false},
            {"tag_name":"v3.0.0","draft":true,"prerelease":false},
            {"tag_name":"v4.0.0","draft":false,"prerelease":true},
            {"tag_name":"v5.0.0-beta","draft":false,"prerelease":false},
            {"tag_name":"v6.0.0.0","draft":false,"prerelease":false},
            {"tag_name":"v7.0.0"}
        ]))
    };
    for offset in [1, 1, 2] {
        updates
            .check(start + hour * offset, &mut notices, &mut releases)
            .unwrap();
    }
    assert_eq!(calls, 2);
    let lines: Vec<Value> = String::from_utf8(notices)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        lines,
        [
            json!({"type":"update","component":"skills","version":"2.10.0",
            "action":"reload_skills","url":"https://github.com/my-org/skills/releases/tag/v2.10.0"}),
            json!({"type":"update","component":"research-watch","version":"99.0.0",
            "action":"upgrade_watcher","url":"https://github.com/my-org/skills/releases/tag/research-watch-v99.0.0"})
        ]
    );
}

#[test]
fn release_check_recovers_next_hour_without_a_retry_or_repeating_current_versions() {
    let start = Instant::now();
    for repo in ["invalid", "org/..", "org/a/b", "org/a?x=y"] {
        assert!(updates::Updates::new(start, "2.6.0", repo).is_err());
    }
    assert!(updates::Updates::new(start, "2.6", "org/repo").is_err());
    let mut updates = updates::Updates::new(start, "2.6.0", "org/repo").unwrap();
    let mut notices = Vec::new();
    let due = updates.deadline();
    updates
        .check(due, &mut notices, &mut |cmd, _| {
            assert_eq!(
                cmd.get_args().next().unwrap(),
                "auth",
                "no API call without authentication"
            );
            Ok(Output {
                status: std::process::ExitStatus::from_raw(1 << 8),
                stdout: vec![],
                stderr: b"not logged in".to_vec(),
            })
        })
        .unwrap();
    assert_eq!(updates.deadline(), due + Duration::from_secs(3600));
    updates
        .check(due, &mut notices, &mut |_, _| panic!("immediate retry"))
        .unwrap();
    updates
        .check(updates.deadline(), &mut notices, &mut |cmd, _| {
            if cmd.get_args().next().unwrap() == "auth" {
                return mock_github_token(cmd);
            }
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "release request timed out",
            ))
        })
        .unwrap();
    updates.check(updates.deadline(), &mut notices, &mut |cmd, _| {
        if cmd.get_args().next().unwrap() == "auth" {
            return mock_github_token(cmd);
        }
        output(json!([
            {"tag_name":concat!("research-watch-v",env!("CARGO_PKG_VERSION")),"draft":false,"prerelease":false},
            {"tag_name":"v2.6.0","draft":false,"prerelease":false}
        ]))
    }).unwrap();
    assert!(notices.is_empty());
    updates
        .check(updates.deadline(), &mut notices, &mut |cmd, _| {
            if cmd.get_args().next().unwrap() == "auth" {
                return mock_github_token(cmd);
            }
            output(json!([{"tag_name":"v2.6.1","draft":false,"prerelease":false}]))
        })
        .unwrap();
    let notice: Value = serde_json::from_slice(&notices).unwrap();
    assert_eq!(notice["version"], "2.6.1");
}
