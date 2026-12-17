use super::*;
use serde_json::json;
use std::os::unix::process::ExitStatusExt;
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
    assert_eq!(ready["run"]["mode"], "interactive");
    assert_eq!(ready["run"]["ready_expected"], true);
    assert_eq!(ready["run"]["active"], true);
    assert_eq!(ready["run"]["last_ready"]["phase"], "websocket_ready");
    assert!(ready["run"]["last_ready"]["at"].is_u64());
    config.disconnected(
        diagnostics::DisconnectKind::Unknown,
        Duration::from_secs(900),
    );
    assert_eq!(read()["run"]["last_failure"]["phase"], "disconnected");
    let event = &read()["run"]["last_disconnect"];
    assert_eq!(event["kind"], "unknown");
    assert_eq!(event["duration_secs"], 900);
    assert_eq!(event["recovered_at"], Value::Null);
    assert_eq!(read()["run"]["phase"], "disconnected");
    assert_eq!(read()["run"]["last_ready"], ready["run"]["last_ready"]);
    config.observe(Phase::WebsocketReady);
    assert_eq!(read()["run"]["last_failure"], Value::Null);
    assert!(read()["run"]["last_disconnect"]["recovered_at"].is_u64());
    config.disconnected(
        diagnostics::DisconnectKind::PeerClose,
        Duration::from_secs(12),
    );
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
    fs::remove_dir_all(&dir).unwrap();
    assert!(run(&parse(&[]).unwrap(), &mut |_| panic!(
        "diagnostics attempted a command"
    ))
    .is_ok());
    assert!(!dir.exists());
}

#[test]
fn restart_appends_private_history_and_diagnosis_is_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let mut config = claim_fixture("daily-log");
    let dir = config.state.clone();
    config.start_diagnostics();
    config.disconnected(
        diagnostics::DisconnectKind::TransportError,
        Duration::from_secs(32),
    );
    config.start_diagnostics();
    let history = || {
        let mut logs: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl"))
            .collect();
        logs.sort();
        logs.iter()
            .map(|log| {
                assert_eq!(
                    fs::metadata(log).unwrap().permissions().mode() & 0o777,
                    0o600
                );
                fs::read_to_string(log).unwrap()
            })
            .collect::<String>()
    };
    let before = history();
    let rows: Vec<Value> = before
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["phase"], "starting");
    assert_eq!(
        rows[1],
        json!({"phase":"disconnected","at":rows[1]["at"],"kind":"transport_error","duration_secs":32})
    );
    assert_eq!(rows[2]["phase"], "starting");
    assert_eq!(diagnostics::report(&dir)["run"]["active"], true);
    assert_eq!(history(), before);
    drop(config);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn login_precedes_receipt_reads_and_any_network_subscription() {
    let cfg = claim_fixture("signed-out");
    let dir = &cfg.state;
    let saved = b"private existing journal";
    fs::write(dir.join("events.json"), saved).unwrap();
    let mut calls = 0;
    let error = run(&cfg, &mut |cmd| {
        calls += 1;
        assert_eq!(cmd.get_program(), "nyxid");
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["whoami", "--output", "json"]
        );
        Ok(Output {
            status: std::process::ExitStatus::from_raw(1 << 8),
            stdout: b"private user".to_vec(),
            stderr: b"private output".to_vec(),
        })
    })
    .unwrap_err()
    .to_string();
    assert_eq!(calls, 1);
    assert!(error.contains("nyxid login"));
    assert!(!error.contains("private"));
    assert!(!dir.join("coordinator.lock").exists());
    assert_eq!(fs::read(dir.join("events.json")).unwrap(), saved);
    assert!(run(&cfg, &mut |_| output(json!({"id":"other"})))
        .unwrap_err()
        .to_string()
        .contains("mismatch"));
    assert!(require_login(&cfg, &mut |_| output(json!({"id":"subject-1"}))).is_ok());
    for missing in [json!({}), json!({"id":" "})] {
        assert!(require_login(&cfg, &mut |_| output(missing.clone()))
            .unwrap_err()
            .to_string()
            .contains("nyxid login"));
    }
    fs::remove_file(dir.join("events.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn no_public_watcher_or_http_fallback_can_start() {
    let parse = |extra: &[&str]| {
        Config::parse(
            ["--state-dir", "/private/watch", "--task", "proof"]
                .into_iter()
                .chain(extra.iter().copied())
                .map(str::to_owned),
        )
    };
    for flags in [
        &[][..],
        &["--http"],
        &["--once"],
        &["--session", "--once"],
        &["--session", "--http"],
        &["--session", "--once", "--staging"],
    ] {
        let failure = parse(flags).err().unwrap().to_string();
        assert!(failure.contains("nyxid login"), "{failure}");
    }
}

#[test]
fn private_dispatch_requires_a_session_and_pinned_identity() {
    let parse = |args: &[&str]| {
        Config::parse(
            [
                "--state-dir",
                "/private/watch",
                "--interactive",
                "--family",
                "gpt",
            ]
            .into_iter()
            .chain(args.iter().copied())
            .map(str::to_owned),
        )
    };
    assert!(parse(&[]).is_err());
    for options in [
        &["--session"][..],
        &["--session", "--nyxid-subject", "alice"],
        &["--session", "--nyxid-service", "svc"],
        &[
            "--session",
            "--nyxid-service",
            "svc",
            "--nyxid-subject",
            " ",
        ],
    ] {
        let config = parse(options).unwrap();
        let err = require_login(&config, &mut |_| output(json!({"id":"alice"})))
            .unwrap_err()
            .to_string();
        assert!(err.contains("nyxid service list"));
    }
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

fn catalog_args(extra: &[&str], key: Option<&str>) -> Result<Config> {
    Config::parse_with(
        ["--state-dir", "/private/watch", "--catalog-key"]
            .into_iter()
            .chain(extra.iter().copied())
            .map(str::to_owned),
        |name| {
            assert_eq!(name, "NYXID_API_KEY");
            key.map(str::to_owned)
        },
    )
}

const CATALOG: [&str; 7] = [
    "--session",
    "--nyxid-subject",
    "subject-1",
    "--nyxid-slug",
    "official",
    "--family",
    "claude",
];

#[test]
fn both_routes_require_one_disclosed_family_before_opening_a_session() {
    for route in [
        &["--nyxid-service", "svc"][..],
        &["--catalog-key", "--nyxid-slug", "official"],
    ] {
        let parse = |extra: &[&str]| {
            Config::parse_with(
                [
                    "--session",
                    "--state-dir",
                    "/private/watch",
                    "--nyxid-subject",
                    "alice",
                ]
                .into_iter()
                .chain(route.iter().chain(extra).copied())
                .map(str::to_owned),
                |_| Some("fixture-key".into()),
            )
        };
        for args in [
            &[][..],
            &["--family"],
            &["--family", ""],
            &["--family", "undisclosed"],
            &["--family", "  "],
            &["--family", " UNDISCLOSED "],
            &["--family", "other"],
            &["--family", "Unknown"],
            &["--family", "gpt", "--family", "claude"],
            &["--staging"],
        ] {
            let err = parse(args)
                .err()
                .expect("missing or invalid family accepted");
            assert!(err.to_string().contains("--family"), "{err}");
        }
        for family in ["gpt", "Qwen", "New Family", "新模型"] {
            let cfg = parse(&["--family", family]).unwrap();
            assert_eq!(cfg.family.as_deref(), Some(family));
        }
    }
}

#[test]
fn catalog_key_requires_an_explicit_exclusive_session_route() {
    let valid = CATALOG;
    let config = catalog_args(&valid, Some("fixture-key")).unwrap();
    assert!(config.service.is_none());
    assert_eq!(config.slug.as_deref(), Some("official"));
    for key in [None, Some(""), Some(" \t")] {
        let error = catalog_args(&valid, key).err().unwrap().to_string();
        assert!(error.contains("NYXID_API_KEY") && !error.contains("nyxid login"));
    }
    for flags in [
        &valid[1..],
        &valid[..3],
        &["--session", "--nyxid-slug", "official"],
        &[
            "--session",
            "--nyxid-slug",
            "official",
            "--nyxid-subject",
            " ",
        ],
        &[&valid[..], &["--nyxid-service", "service-1"]].concat(),
        &[&valid[..], &["--http"]].concat(),
        &["--ack", "event"],
    ] {
        let error = catalog_args(flags, Some("fixture-key"))
            .err()
            .unwrap()
            .to_string();
        assert!(!error.contains("nyxid login"), "{flags:?}");
    }
    let mut personal = review_watch();
    personal.session = true;
    personal.service = Some("catalog:official:canonical".into());
    assert!(require_login(&personal, &mut |_| output(json!({"id":"subject-1"}))).is_err());
}

pub(super) fn output(data: Value) -> io::Result<Output> {
    Ok(Output {
        status: std::process::ExitStatus::from_raw(0),
        stdout: serde_json::to_vec(&data).unwrap(),
        stderr: Vec::new(),
    })
}

pub(super) fn denied(code: u16) -> io::Result<Output> {
    Ok(Output {
        status: std::process::ExitStatus::from_raw(1 << 8),
        stdout: b"fixture-key".to_vec(),
        stderr: format!("{code} credential_type_unsupported").into_bytes(),
    })
}

#[test]
fn catalog_failures_stop_before_locking_or_reading_pending_work() {
    let mut cfg = catalog_args(&CATALOG, Some("fixture-key")).unwrap();
    cfg.state = claim_fixture("denied").state;
    cfg.staging = true;
    let journal = cfg.state.join("events.json");
    let pending = b"unread pending receipt";
    fs::write(&journal, pending).unwrap();
    let app = json!({"agentService":{"id":"canonical","catalogSlug":"official"}});
    for (site, identity, calls_expected) in [
        (output(json!({})), None, 1),
        (
            output(json!({"agentService":{"catalogSlug":"official"}})),
            None,
            1,
        ),
        (
            output(json!({"agentService":{"id":"bad:id","catalogSlug":"official"}})),
            None,
            1,
        ),
        (
            output(json!({"agentService":{"id":"canonical","catalogSlug":"other"}})),
            None,
            1,
        ),
        (denied(403), None, 1),
        (output(app.clone()), Some(denied(401)), 2),
        (output(app.clone()), Some(denied(403)), 2),
        (
            output(app.clone()),
            Some(output(json!({"subject":"other","serviceId":"canonical"}))),
            2,
        ),
        (
            output(app.clone()),
            Some(output(json!({"subject":"subject-1","serviceId":"other"}))),
            2,
        ),
        (output(app), Some(output(json!({}))), 2),
    ] {
        let mut calls = 0;
        let mut site = Some(site);
        let mut identity = identity;
        let error = run(&cfg, &mut |cmd| {
            calls += 1;
            if calls == 1 {
                assert_eq!(cmd.get_program(), "curl");
                assert_eq!(
                    cmd.get_args().last().unwrap(),
                    "https://just-for-staging.lean4human.org/api/app"
                );
                site.take().unwrap()
            } else {
                assert_eq!(cmd.get_program(), "nyxid");
                assert_eq!(cmd.get_args().nth(5).unwrap(), "api/v1/me");
                identity.take().unwrap()
            }
        })
        .unwrap_err()
        .to_string();
        assert_eq!(calls, calls_expected);
        assert!(!error.contains("nyxid login") && !error.contains("fixture-key"));
        assert!(!cfg.state.join("coordinator.lock").exists());
        assert_eq!(fs::read(&journal).unwrap(), pending);
    }
    fs::remove_file(journal).unwrap();
    fs::remove_dir(cfg.state).unwrap();
}

fn review_watch() -> Config {
    Config {
        tasks: BTreeSet::from([Task::Review]),
        service: Some("service-1".into()),
        signed_service: Some("service-1".into()),
        subject: Some("subject-1".into()),
        ..Config::default()
    }
}

#[test]
fn signed_catalog_identity_is_distinct_from_the_personal_route() {
    verify_catalog_proxy("lean4human");
    verify_catalog_proxy("lean4human-2");
}

fn verify_catalog_proxy(route_slug: &str) {
    let mut config = review_watch();
    config.slug = Some(route_slug.to_owned());
    config.session = true;
    let mut calls = 0;
    let mut read = |cmd: &mut Command| {
        calls += 1;
        let args = cmd.get_args().collect::<Vec<_>>();
        if calls == 3 {
            assert_eq!(cmd.get_program(), "curl");
            assert_eq!(
                args,
                [
                    "--disable",
                    "--fail",
                    "--silent",
                    "--max-time",
                    "20",
                    "https://lean4human.org/api/app"
                ]
            );
            return output(json!({"agentService":{"id":"canonical","catalogSlug":"lean4human"}}));
        }
        assert_eq!(cmd.get_program(), "nyxid");
        match calls {
            1 => {
                assert_eq!(args, ["service", "show", "service-1", "--output", "json"]);
                output(
                    json!({"id":"service-1","slug":route_slug,"connected":true,"is_active":true,
                    "source":"catalog","catalog_service_id":"canonical","catalog_service_slug":"lean4human"}),
                )
            }
            2 => {
                assert_eq!(args, ["catalog", "show", "lean4human", "--output", "json"]);
                output(json!({"slug":"lean4human","base_url":"https://lean4human.org"}))
            }
            4..=6 => {
                assert_eq!(
                    args,
                    [
                        "proxy",
                        "request",
                        route_slug,
                        if calls == 6 {
                            "api/v1/account/agent-activity"
                        } else {
                            "api/v1/me"
                        },
                        "--method",
                        "GET",
                        "--via-service",
                        "service-1",
                        "--output",
                        "json"
                    ]
                );
                output(if calls == 6 {
                    json!({"papers":[]})
                } else {
                    json!({"subject":"subject-1","serviceId":"canonical"})
                })
            }
            _ => panic!("unexpected request"),
        }
    };
    verify_connection(&mut config, &mut read).unwrap();
    assert!(personal_activity(&config, &mut read).unwrap().is_empty());
    assert_eq!(calls, 6);
    assert!(personal_activity(&config, &mut |_| output(
        json!({"subject":"subject-1","serviceId":"service-1"})
    ))
    .is_err());
}

#[test]
fn catalog_requires_site_and_account_evidence_before_personal_requests() {
    let mut config = review_watch();
    config.staging = true;
    config.slug = Some("research-staging".into());
    let responses = [
        json!({"id":"service-1","slug":"research-staging","source":"catalog","is_active":true,"connected":true,
             "catalog_service_id":"official","catalog_service_slug":"research-staging"}),
        json!({"slug":"research-staging","base_url":"https://just-for-staging.lean4human.org/"}),
        json!({"agentService":{"id":"official","catalogSlug":"research-staging"}}),
        json!({"subject":"subject-1","serviceId":"official"}),
    ];
    let attempt = |steps: [Value; 4], expected: usize| {
        let mut index = 0;
        let result = verify_connection(&mut config.clone(), &mut |cmd| {
            if index == 2 {
                assert_eq!(
                    cmd.get_args().last().unwrap(),
                    "https://just-for-staging.lean4human.org/api/app"
                );
            }
            index += 1;
            output(steps[index - 1].clone())
        });
        assert_eq!(index, expected);
        result
    };
    attempt(responses.clone(), 4).unwrap();
    for (index, key, value, calls) in [
        (0, "connected", json!(false), 1),
        (0, "is_active", json!(false), 1),
        (0, "id", json!("other"), 1),
        (0, "slug", json!("other"), 1),
        (0, "catalog_service_id", Value::Null, 1),
        (0, "catalog_service_slug", Value::Null, 1),
        (0, "catalog_service_slug", json!("--invalid"), 1),
        (0, "catalog_service_slug", json!("different"), 2),
        (0, "catalog_service_id", json!("different"), 3),
        (1, "base_url", json!("https://lean4human.org"), 2),
        (1, "slug", json!("lean4human"), 2),
        (2, "agentService", json!({"id":"official"}), 3),
        (
            2,
            "agentService",
            json!({"id":"official","catalogSlug":"other"}),
            3,
        ),
        (
            2,
            "agentService",
            json!({"id":"other","catalogSlug":"research-staging"}),
            3,
        ),
        (3, "subject", json!("other"), 4),
        (3, "serviceId", json!("service-1"), 4),
    ] {
        let mut bad = responses.clone();
        bad[index][key] = value;
        assert!(attempt(bad, calls).is_err(), "{index} {key}");
    }
}

#[test]
fn pinned_custom_route_does_not_consult_or_switch_to_catalog() {
    for (staging, endpoint, ok) in [
        (false, "https://lean4human.org", true),
        (
            true,
            "https://lean4human-lean4human-staging.apps.nyxid.ai",
            true,
        ),
        (false, "https://lean4human-lean4human.apps.nyxid.ai", true),
        (true, "https://lean4human.org", false),
        (false, "https://just-for-staging.lean4human.org", false),
    ] {
        let mut cfg = review_watch();
        cfg.staging = staging;
        cfg.slug = Some("explicit".into());
        let mut calls = 0;
        let result = verify_connection(&mut cfg, &mut |cmd| {
            calls += 1;
            match calls {
                1 => output(
                    json!({"id":"service-1","source":"custom","is_active":true,"connected":true,
                    "slug":"explicit","endpoint_url":endpoint}),
                ),
                2 => {
                    assert_eq!(cmd.get_args().nth(2).unwrap(), "explicit");
                    output(json!({"subject":"subject-1","serviceId":"service-1"}))
                }
                _ => panic!("unexpected request"),
            }
        });
        assert_eq!(result.is_ok(), ok);
        assert_eq!(calls, if ok { 2 } else { 1 });
    }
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
    assert_eq!(rows.len(), 1);
    let error = papers(|_| Ok(json!({"papers": [], "nextCursor": "again"}))).unwrap_err();
    assert!(error.to_string().contains("repeated"));
}

#[test]
fn private_activity_verifies_route_and_protects_error_output() {
    let config = review_watch();
    for field in ["subject", "serviceId"] {
        let mut identity = json!({"subject":"subject-1","serviceId":"service-1"});
        identity[field] = json!("wrong");
        let result = personal_activity(&config, &mut |cmd| {
            assert_eq!(cmd.get_args().nth(3).unwrap(), "api/v1/me");
            output(identity.clone())
        });
        assert!(result.is_err());
    }
    let err = personal_activity(&config, &mut |_| {
        Ok(Output {
            status: std::process::ExitStatus::from_raw(28 << 8),
            stdout: b"secret".to_vec(),
            stderr: b"sensitive".to_vec(),
        })
    })
    .unwrap_err()
    .to_string();
    assert!(err.contains("28"));
    assert!(!err.contains("secret") && !err.contains("sensitive"));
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
    let ack = Config::parse(
        [
            "--state-dir",
            dir.to_str().unwrap(),
            "--ack",
            &event.event_id,
        ]
        .map(str::to_string),
    )
    .unwrap();
    run(&ack, &mut |_| {
        panic!("offline acknowledgement contacted service")
    })
    .unwrap();
    assert!(read().pending.is_none());
    assert_eq!(read().last, Some(Task::Review));
    for path in ["events.json", "coordinator.lock"] {
        fs::remove_file(dir.join(path)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

pub(super) fn write_disclosure(dir: &Path) {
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
