//! Account-bound task notifications. Formal review claims still go through claim.rs.
use super::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::os::{
    fd::{AsFd, AsRawFd},
    unix::net::UnixDatagram,
};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Journal {
    subject: String,
    service: String,
    host: String,
    current: Option<Delivery>,
    // At most one task state transition is in flight. A reconnect starts from
    // the server's current delivery before deciding whether it can be retried.
    unresolved: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Delivery {
    delivery_id: String,
    state: String,
    expires_at: u64,
    candidate: Candidate,
}

fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.as_bytes()[14] == b'4'
        && matches!(s.as_bytes()[19], b'8' | b'9' | b'a' | b'b')
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

fn request_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn ticket(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<String> {
    let data = personal_json(config, "api/v1/research/access", execute)?;
    if data["subject"].as_str() != config.subject.as_deref()
        || data["serviceId"].as_str() != config.service.as_deref()
        || data["version"] != 1
        || data["expiresIn"] != 30
    {
        return Err("dispatch identity or protocol mismatch".into());
    }
    let ticket = data["ticket"]
        .as_str()
        .filter(|s| uuid(s))
        .ok_or("invalid dispatch credential")?;
    Ok(ticket.to_owned())
}

fn bind(config: &Config, history: &mut History, host: &str) -> Result<()> {
    if history.dispatch.is_none() {
        if *history != History::default() {
            return Err("use an empty state directory for interactive sessions".into());
        }
        history.dispatch = Some(Journal {
            subject: config.subject.clone().ok_or("missing subject")?,
            service: config.service.clone().ok_or("missing service")?,
            host: host.into(),
            current: None,
            unresolved: None,
        });
        save(&config.state, history)?;
    }
    let j = history.dispatch.as_ref().unwrap();
    if Some(&j.service) != config.service.as_ref()
        || Some(&j.subject) != config.subject.as_ref()
        || j.host != host
    {
        return Err("dispatch state belongs to another account, service or site".into());
    }
    Ok(())
}

fn subscribe(config: &Config, id: &str, request: &str, tasks: &BTreeSet<Task>) -> Value {
    json!({"type":"subscribe","requestId":request,"version":1,"session":id,"family":config.family.as_deref().unwrap_or("undisclosed"),"tasks":tasks})
}

fn error(id: Option<&str>, code: &str) -> Value {
    json!({"type":"error","requestId":id,"code":code})
}

struct Client<'a> {
    config: &'a Config,
    history: History,
    session: String,
    tasks: BTreeSet<Task>,
    subscribing: Option<(String, BTreeSet<Task>)>,
    ready: bool,
    pending_line: Vec<u8>,
    queries: BTreeMap<String, String>,
}

impl<'a> Client<'a> {
    fn journal(&self) -> &Journal {
        self.history.dispatch.as_ref().unwrap()
    }
    fn remember(&mut self, request: Option<Value>) -> Result<()> {
        self.history.dispatch.as_mut().unwrap().unresolved = request;
        save(&self.config.state, &self.history)
    }
    fn hello(&mut self) -> Result<Value> {
        self.ready = false;
        self.queries.clear();
        let id = session::session_id()?;
        self.subscribing = Some((id.clone(), self.tasks.clone()));
        Ok(subscribe(self.config, &self.session, &id, &self.tasks))
    }

    fn control(
        &mut self,
        line: &str,
        out: &mut impl Write,
        execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<Option<Value>> {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        let id = fields.get(1).copied().filter(|v| request_id(v));
        let invalid = |code| Ok::<_, Box<dyn Error>>(Some(error(id, code)));
        let Some(id) = id else {
            return invalid("invalid_request");
        };
        if !self.ready {
            return invalid("not_ready");
        }
        if self.queries.contains_key(id)
            || self.subscribing.as_ref().is_some_and(|(rid, _)| id == rid)
            || self
                .journal()
                .unresolved
                .as_ref()
                .is_some_and(|r| r["requestId"] == id)
        {
            return invalid("busy");
        }
        let request = match fields.as_slice() {
            [action @ ("next" | "status"), _] => {
                if self.queries.len() >= 16 {
                    return invalid("busy");
                }
                self.queries.insert(id.into(), action.to_string());
                json!({"type":action,"requestId":id})
            }
            ["subscribe", _, list] => {
                if self.subscribing.is_some() || self.journal().unresolved.is_some() {
                    return invalid("busy");
                }
                let mut tasks = BTreeSet::new();
                for name in list.split(',') {
                    let Ok(task) = serde_json::from_value::<Task>(json!(name)) else {
                        return invalid("invalid_request");
                    };
                    if !tasks.insert(task) {
                        return invalid("invalid_request");
                    }
                }
                let msg = subscribe(self.config, &self.session, id, &tasks);
                self.subscribing = Some((id.into(), tasks));
                msg
            }
            [action @ ("accept" | "skip" | "complete"), _, delivery] => {
                if self.journal().unresolved.is_some() || self.subscribing.is_some() {
                    return invalid("busy");
                }
                let current = self.journal().current.as_ref();
                let state = current.map(|d| d.state.as_str());
                let allowed = matches!(
                    (*action, state),
                    ("accept", Some("received"))
                        | ("skip", Some("received" | "accepted"))
                        | ("complete", Some("accepted"))
                );
                if !policy::may_transition(
                    current.is_some_and(|d| d.delivery_id == *delivery),
                    self.history.claim.is_some(),
                    allowed,
                ) {
                    return invalid("invalid_state");
                }
                let request = json!({"type":action,"requestId":id,"deliveryId":delivery});
                self.remember(Some(request.clone()))?;
                request
            }
            ["claim", _] if valid_id(id) => {
                if !self
                    .journal()
                    .current
                    .as_ref()
                    .is_some_and(|d| d.candidate.task == Task::Review && d.state == "accepted")
                    || self.journal().unresolved.is_some()
                    || !self.tasks.contains(&Task::Review)
                {
                    return invalid("invalid_state");
                }
                let mut config = self.config.clone();
                config.tasks = self.tasks.clone();
                let status = claim::request(&config, &mut self.history, true, id, execute)?;
                emit(
                    &json!({"type":"claim","request_id":id,"status":status}),
                    out,
                )?;
                return Ok(None);
            }
            [action @ ("recorded" | "reconciled"), _] => {
                let mut config = self.config.clone();
                config.tasks.insert(Task::Review);
                if claim::finish(&config, &mut self.history, id, *action == "reconciled").is_err() {
                    return invalid("invalid_state");
                }
                emit(
                    &json!({"type":"claim","request_id":id,"status":action}),
                    out,
                )?;
                return Ok(None);
            }
            _ => return invalid("invalid_request"),
        };
        Ok(Some(request))
    }

    fn frame(&mut self, msg: Value, out: &mut impl Write) -> Result<Option<Value>> {
        let kind = msg["type"].as_str().ok_or("missing message type")?;
        let id = msg["requestId"].as_str().filter(|s| request_id(s));
        let outstanding = self.journal().unresolved.clone();
        let matches = outstanding
            .as_ref()
            .is_some_and(|r| r["requestId"].as_str() == id && id.is_some());
        let mut reply = None;
        let public = match kind {
            "ready" => {
                let (rid, tasks) = self.subscribing.take().ok_or("unexpected ready")?;
                if msg["version"] != 1
                    || id != Some(rid.as_str())
                    || serde_json::from_value::<BTreeSet<Task>>(msg["tasks"].clone())? != tasks
                {
                    return Err("invalid subscription receipt".into());
                }
                self.ready = true;
                self.tasks = tasks;
                json!({"type":"ready","requestId":rid,"version":1,"tasks":self.tasks})
            }
            "error" => {
                let code = msg["code"]
                    .as_str()
                    .filter(|code| request_id(code))
                    .ok_or("invalid error code")?;
                let value = error(id, code);
                if let Some(id) = id {
                    self.queries.remove(id);
                }
                if !self.ready || matches!(code, "superseded" | "unsupported_version") {
                    emit(&value, out)?;
                    return Err("private subscription unavailable".into());
                }
                if self
                    .subscribing
                    .as_ref()
                    .is_some_and(|(rid, _)| Some(rid.as_str()) == id)
                {
                    self.subscribing = None;
                }
                if matches && code != "unavailable" {
                    self.remember(None)?;
                    if matches!(code, "expired" | "unknown_delivery") {
                        let id = session::session_id()?;
                        self.queries.insert(id.clone(), "status".into());
                        reply = Some(json!({"type":"status","requestId":id}));
                    }
                }
                if matches && code == "unavailable" {
                    emit(&value, out)?;
                    return Err("dispatch outcome pending, reconnect to reconcile".into());
                }
                value
            }
            "idle" | "offer" | "receipt" if self.ready => {
                let action = msg["action"].as_str().unwrap_or("");
                if kind == "receipt"
                    && (id.is_none()
                        || !matches!(
                            action,
                            "status" | "next" | "received" | "accept" | "skip" | "complete"
                        ))
                {
                    return Err("invalid receipt".into());
                }
                let delivery: Option<Delivery> = serde_json::from_value(msg["delivery"].clone())?;
                if kind == "offer" && delivery.is_none() {
                    return Err("missing offer".into());
                }
                if let Some(d) = &delivery {
                    if !uuid(&d.delivery_id)
                        || !valid_id(&d.candidate.id)
                        || d.candidate.event_id.len() > 200
                        || !d
                            .candidate
                            .event_id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
                        || !self.tasks.contains(&d.candidate.task)
                        || !matches!(
                            d.state.as_str(),
                            "offered" | "received" | "accepted" | "skipped" | "completed"
                        )
                    {
                        return Err("invalid delivery".into());
                    }
                }
                if kind == "receipt"
                    && !matches
                    && self.queries.remove(id.unwrap()).as_deref() != Some(action)
                {
                    emit(&error(id, "stale_receipt"), out)?;
                    return Ok(None);
                }
                if matches
                    && (outstanding.as_ref().unwrap()["type"] != action
                        || delivery.as_ref().map(|d| d.delivery_id.as_str())
                            != outstanding.as_ref().unwrap()["deliveryId"].as_str())
                {
                    return Err("wrong delivery receipt".into());
                }
                let current = delivery
                    .clone()
                    .filter(|d| !matches!(d.state.as_str(), "skipped" | "completed"));
                let prior = self.journal().current.as_ref();
                // A deduplicated write can return an earlier version of the same
                // delivery after reconnect. It may clear the operation, not rewind it.
                let stale = matches
                    && prior.zip(delivery.as_ref()).is_none_or(|(a, b)| {
                        a.delivery_id != b.delivery_id
                            || a.state == "accepted" && b.state == "received"
                    });
                if !stale {
                    self.history.pending = current.as_ref().map(|d| d.candidate.clone());
                    self.history.dispatch.as_mut().unwrap().current = current.clone();
                }
                if matches {
                    self.history.dispatch.as_mut().unwrap().unresolved = None;
                } else if kind != "receipt" {
                    // A completed delivery can disappear from the current view
                    // before the response arrives. Request its exact receipt.
                    reply = outstanding;
                }
                if let Some(d) = self
                    .journal()
                    .current
                    .as_ref()
                    .filter(|d| d.state == "offered" && self.journal().unresolved.is_none())
                {
                    let received = json!({"type":"received","deliveryId":d.delivery_id,"requestId":session::session_id()?});
                    self.remember(Some(received.clone()))?;
                    reply = Some(received);
                } else {
                    save(&self.config.state, &self.history)?;
                }
                match kind {
                    "receipt" => {
                        json!({"type":"receipt","action":action,"requestId":id,"delivery":delivery})
                    }
                    "offer" => json!({"type":"offer","delivery":delivery}),
                    _ => json!({"type":"idle"}),
                }
            }
            _ => return Err("unexpected dispatch message".into()),
        };
        emit(&public, out)?;
        Ok(reply)
    }

    fn converse(
        &mut self,
        channel: &UnixDatagram,
        input: &mut File,
        output: &mut impl Write,
        updates: &mut Option<updates::Updates>,
    ) -> Result<bool> {
        let send = |msg: &Value| -> Result<()> {
            channel.send(&serde_json::to_vec(msg)?)?;
            Ok(())
        };
        send(&self.hello()?)?;
        loop {
            let mut deadline = Instant::now() + IDLE_TIMEOUT;
            if let Some(u) = updates {
                u.check(Instant::now(), &mut *output, &mut Command::output)?;
                deadline = deadline.min(u.deadline());
            }
            if session::input_ready(input.as_raw_fd(), channel.as_raw_fd(), deadline)? {
                let mut buf = [0; 512];
                let n = input.read(&mut buf)?;
                if n == 0 {
                    return Ok(true);
                }
                for &byte in &buf[..n] {
                    if byte == b'\n' {
                        let bytes = std::mem::take(&mut self.pending_line);
                        let line = if bytes.len() > 512 {
                            ""
                        } else {
                            std::str::from_utf8(&bytes).unwrap_or("").trim()
                        };
                        if line == "stop" {
                            return Ok(true);
                        }
                        if let Some(msg) = self.control(line, output, &mut Command::output)? {
                            if msg["type"] == "error" {
                                emit(&msg, &mut *output)?;
                            } else {
                                send(&msg)?;
                            }
                        }
                    } else if self.pending_line.len() <= 512 {
                        self.pending_line.push(byte)
                    }
                }
            } else {
                let mut buf = [0; 1024];
                let n = match channel.recv(&mut buf) {
                    Ok(0) => return Ok(false),
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                    Err(e) => return Err(e.into()),
                };
                let frame =
                    serde_json::from_slice(&buf[..n]).map_err(|_| "invalid dispatch frame")?;
                if let Some(msg) = self.frame(frame, output)? {
                    send(&msg)?;
                }
            }
        }
    }
}

// Keep the WebSocket and heartbeat independent of slow checks and explicit NyxID claims.
// One local datagram carries exactly one bounded text frame. Empty signals shutdown.
fn pump<S: Read + Write>(mut ws: WebSocket<S>, fd: i32, channel: &UnixDatagram) {
    let mut deadline = Instant::now() + IDLE_TIMEOUT;
    loop {
        match ws.read() {
            Ok(Message::Text(text)) => {
                if channel.send(text.as_bytes()).is_err() {
                    break;
                }
                deadline = Instant::now() + IDLE_TIMEOUT;
            }
            Ok(Message::Ping(_) | Message::Pong(_)) => {
                if ws.flush().is_err() {
                    break;
                }
                deadline = Instant::now() + IDLE_TIMEOUT;
            }
            Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    break;
                }
                match session::input_ready(channel.as_raw_fd(), fd, deadline) {
                    Ok(true) => {
                        let mut bytes = [0; 1024];
                        let Ok(n) = channel.recv(&mut bytes) else {
                            break;
                        };
                        if n == 0 {
                            break;
                        }
                        let Ok(msg) = std::str::from_utf8(&bytes[..n]) else {
                            break;
                        };
                        if ws.send(Message::text(msg.to_owned())).is_err() {
                            break;
                        }
                    }
                    Ok(false) => continue,
                    Err(_) => break,
                }
            }
            _ => break,
        }
    }
    let _ = channel.send(&[]);
    let _ = ws.close(None);
}

pub(super) fn run(config: &Config, mut history: History) -> Result<()> {
    let host = if config.staging { STAGING } else { HOST };
    bind(config, &mut history, host)?;
    let mut client = Client {
        config,
        history,
        session: session::session_id()?,
        tasks: config.tasks.clone(),
        subscribing: None,
        ready: false,
        pending_line: Vec::new(),
        queries: BTreeMap::new(),
    };
    let mut input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let mut out = io::stdout().lock();
    let mut updates = if config.staging {
        None
    } else {
        Some(updates::Updates::new(
            Instant::now(),
            config.skills_version.as_deref().unwrap_or("2.9.0"),
            config
                .release_repo
                .as_deref()
                .unwrap_or("the-omega-institute/lean4human-agent-skills"),
        )?)
    };
    let mut delay = Duration::from_secs(2);
    loop {
        let token = match ticket(config, &mut Command::output) {
            Ok(token) => token,
            Err(_) => {
                emit(&error(None, "identity_unavailable"), &mut out)?;
                return Err("private dispatch authorization failed".into());
            }
        };
        let opened = open_socket(host, Some(&token));
        drop(token);
        let started = Instant::now();
        match opened {
            Ok(socket) => {
                let MaybeTlsStream::Rustls(stream) = socket.get_ref() else {
                    unreachable!()
                };
                let tcp = stream.get_ref();
                let fd = tcp.as_raw_fd();
                tcp.set_nonblocking(true)?;
                let (local, remote) = UnixDatagram::pair()?;
                local.set_nonblocking(true)?;
                remote.set_write_timeout(Some(Duration::from_secs(5)))?;
                let stop = thread::scope(|scope| {
                    scope.spawn(move || pump(socket, fd, &remote));
                    let result = client.converse(&local, &mut input, &mut out, &mut updates);
                    let _ = local.send(&[]);
                    result
                })?;
                if stop {
                    return Ok(());
                }
                if started.elapsed() >= IDLE_TIMEOUT {
                    delay = Duration::from_secs(2)
                }
            }
            Err(_) if !client.ready => {
                emit(&error(None, "upgrade_failed"), &mut out)?;
                return Err("private dispatch upgrade failed".into());
            }
            Err(_) => {}
        }
        emit(
            &error(
                client
                    .journal()
                    .unresolved
                    .as_ref()
                    .and_then(|v| v["requestId"].as_str()),
                "disconnected",
            ),
            &mut out,
        )?;
        if session::input_ready(input.as_raw_fd(), -1, Instant::now() + delay)? {
            let mut buf = [0; 512];
            let n = input.read(&mut buf)?;
            if n == 0 || buf[..n].split(|b| *b == b'\n').any(|l| l == b"stop") {
                return Ok(());
            }
            emit(&error(None, "not_ready"), &mut out)?;
        }
        delay = (delay * 2).min(IDLE_TIMEOUT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    const ID: &str = "19aace74-e34c-417e-905b-f3c480778d58";
    fn fixture() -> Config {
        let mut config = Config {
            interactive: true,
            session: true,
            subject: Some("alice".into()),
            service: Some("service".into()),
            tasks: BTreeSet::from([Task::Discovery]),
            ..Default::default()
        };
        config.state = env::temp_dir().join(session::session_id().unwrap());
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&config.state)
            .unwrap();
        config
    }
    fn cleanup(cfg: &Config) {
        if cfg.state.join("events.json").exists() {
            fs::remove_file(cfg.state.join("events.json")).unwrap();
        }
        fs::remove_dir(&cfg.state).unwrap();
    }
    fn load(cfg: &Config) -> History {
        serde_json::from_reader(File::open(cfg.state.join("events.json")).unwrap()).unwrap()
    }
    fn start(cfg: &Config, mut history: History) -> Client<'_> {
        bind(cfg, &mut history, HOST).unwrap();
        let mut c = Client {
            config: cfg,
            history,
            session: session::session_id().unwrap(),
            tasks: cfg.tasks.clone(),
            subscribing: None,
            ready: false,
            pending_line: Vec::new(),
            queries: BTreeMap::new(),
        };
        let h = c.hello().unwrap();
        c.frame(
            json!({"type":"ready","requestId":h["requestId"],"version":1,"tasks":["discovery"]}),
            &mut vec![],
        )
        .unwrap();
        c
    }
    fn delivery(state: &str) -> Value {
        json!({"deliveryId":ID,"state":state,"expiresAt":1797165900u64,"candidate":{"task":"discovery","id":"20800","event_id":"discovery:20800"}})
    }
    fn offer(state: &str) -> Value {
        json!({"type":"offer","delivery":delivery(state)})
    }
    fn reply(req: &Value, state: &str) -> Value {
        json!({"type":"receipt","requestId":req["requestId"],"action":req["type"],"delivery":delivery(state)})
    }
    fn command(c: &mut Client<'_>, line: &str) -> Value {
        c.control(line, &mut vec![], &mut |_| {
            panic!("no implicit business operation")
        })
        .unwrap()
        .unwrap()
    }

    #[test]
    fn validates_ticket_and_pins_state_before_recovery() {
        let config = fixture();
        let access =
            json!({"version":1,"subject":"alice","serviceId":"service","expiresIn":30,"ticket":ID});
        let get = |payload: Value| {
            ticket(&config, &mut |cmd| {
                assert_eq!(cmd.get_program(), "nyxid");
                assert_eq!(
                    cmd.get_args().collect::<Vec<_>>(),
                    [
                        "proxy",
                        "request",
                        "lean4human",
                        "api/v1/research/access",
                        "--method",
                        "GET",
                        "--via-service",
                        "service",
                        "--output",
                        "json"
                    ]
                );
                Ok(Output {
                    status: std::process::ExitStatus::from_raw(0),
                    stdout: serde_json::to_vec(&payload).unwrap(),
                    stderr: vec![],
                })
            })
        };
        assert_eq!(get(access.clone()).unwrap(), ID);
        for (k, v) in [
            ("subject", json!("bob")),
            ("serviceId", json!("other")),
            ("ticket", json!("untrusted")),
            ("version", json!(2)),
            ("expiresIn", json!(0)),
        ] {
            let mut bad = access.clone();
            bad[k] = v;
            assert!(get(bad).is_err());
        }
        let mut c = start(&config, History::default());
        assert!(!serde_json::to_string(&load(&config)).unwrap().contains(ID));
        assert!(bind(&config, &mut c.history, STAGING).is_err());
        let other = Config {
            subject: Some("bob".into()),
            ..config.clone()
        };
        assert!(bind(&other, &mut c.history, HOST).is_err());
        cleanup(&config);
    }

    #[test]
    fn persists_before_received_and_reconciles_lost_and_late_receipts() {
        let config = fixture();
        let mut out = vec![];
        let mut c = start(&config, History::default());
        let seen = c.frame(offer("offered"), &mut out).unwrap().unwrap();
        assert_eq!(seen["type"], "received");
        assert_eq!(
            load(&config).dispatch.unwrap().unresolved,
            Some(seen.clone())
        );
        let mut c = start(&config, load(&config));
        assert_eq!(
            c.frame(offer("received"), &mut out).unwrap(),
            Some(seen.clone())
        );
        c.frame(reply(&seen, "received"), &mut out).unwrap();
        let accept = command(&mut c, &format!("accept work-1 {ID}"));
        assert_eq!(accept["type"], "accept");
        assert_eq!(
            command(&mut c, &format!("skip work-2 {ID}"))["code"],
            "busy"
        );
        let mut c = start(&config, load(&config));
        assert_eq!(
            c.frame(offer("accepted"), &mut out).unwrap(),
            Some(accept.clone())
        );
        c.frame(reply(&accept, "accepted"), &mut out).unwrap();
        c.frame(reply(&seen, "received"), &mut out).unwrap();
        assert_eq!(c.journal().current.as_ref().unwrap().state, "accepted");
        let complete = command(&mut c, &format!("complete finished {ID}"));
        c.frame(reply(&complete, "completed"), &mut out).unwrap();
        assert!(load(&config).pending.is_none());
        assert!(String::from_utf8(out).unwrap().contains("stale_receipt"));
        cleanup(&config);
    }

    #[test]
    fn handles_commands_and_rejects_unsolicited_messages() {
        let cfg = fixture();
        let mut c = start(&cfg, History::default());
        let mut out = vec![];
        for bad in [
            "subscribe x ",
            "subscribe x proof,proof",
            "foo unknown",
            "status x$\"",
            "skip x bogus",
            "claim c1",
        ] {
            assert_eq!(command(&mut c, bad)["type"], "error");
        }
        let req = command(&mut c, "subscribe s2 discovery,proof");
        assert_eq!(req["tasks"], json!(["discovery", "proof"]));
        c.frame(
            json!({"type":"ready","version":1,"requestId":"s2","tasks":["discovery","proof"]}),
            &mut out,
        )
        .unwrap();
        let status = command(&mut c, "status check");
        c.frame(reply(&status, "received"), &mut out).unwrap();
        let req = command(&mut c, &format!("skip delivered {ID}"));
        assert_eq!(req["type"], "skip");
        c.frame(reply(&req, "skipped"), &mut out).unwrap();
        c.frame(json!({"type":"idle"}), &mut out).unwrap();
        assert_eq!(command(&mut c, "next more")["type"], "next");
        let mut bad = offer("offered");
        bad["delivery"]["candidate"]["id"] = json!("run command");
        assert!(c.frame(bad, &mut out).is_err());
        assert!(c
            .frame(json!({"type":"execute","command":"something"}), &mut out)
            .is_err());
        assert!(c.frame(error(None, "superseded"), &mut out).is_err());
        assert!(c.journal().current.is_none());
        cleanup(&cfg);
    }

    #[test]
    fn completion_replay_does_not_replace_a_new_delivery() {
        let cfg = fixture();
        let mut c = start(&cfg, History::default());
        let mut out = vec![];
        c.frame(offer("accepted"), &mut out).unwrap();
        let req = command(&mut c, &format!("complete success {ID}"));
        let mut c = start(&cfg, load(&cfg));
        let mut next = offer("offered");
        let next_id = session::session_id().unwrap();
        next["delivery"]["deliveryId"] = json!(next_id);
        assert_eq!(c.frame(next, &mut out).unwrap(), Some(req.clone()));
        let ack = c
            .frame(reply(&req, "completed"), &mut out)
            .unwrap()
            .unwrap();
        assert_eq!(ack["deliveryId"], next_id);
        assert_eq!(ack["type"], "received");
        assert_eq!(
            load(&cfg).dispatch.unwrap().current.unwrap().delivery_id,
            next_id
        );
        cleanup(&cfg);
    }

    #[test]
    fn heartbeat_continues_while_the_agent_is_busy() {
        use std::os::unix::net::UnixStream;
        use tungstenite::protocol::Role;
        let (local, remote) = UnixDatagram::pair().unwrap();
        let (a, b) = UnixStream::pair().unwrap();
        a.set_nonblocking(true).unwrap();
        let fd = a.as_raw_fd();
        let timeout = Some(Duration::from_secs(3));
        b.set_read_timeout(timeout).unwrap();
        local.set_read_timeout(timeout).unwrap();
        let ws = WebSocket::from_raw_socket(a, Role::Client, None);
        let mut peer = WebSocket::from_raw_socket(b, Role::Server, None);
        thread::scope(|scope| {
            scope.spawn(move || pump(ws, fd, &remote));
            local.send(b"request").unwrap();
            assert_eq!(peer.read().unwrap(), Message::text("request"));
            peer.send(Message::text("reply")).unwrap();
            peer.send(Message::Ping(vec![7].into())).unwrap();
            assert_eq!(peer.read().unwrap(), Message::Pong(vec![7].into()));
            let mut buf = [0; 1024];
            let n = local.recv(&mut buf).unwrap();
            assert_eq!(&buf[..n], b"reply");
            local.send(&[]).unwrap();
        });
    }

    #[test]
    fn persistence_failure_cannot_emit_a_received_ack() {
        let cfg = fixture();
        let mut c = start(&cfg, History::default());
        fs::create_dir(cfg.state.join("events.json.next")).unwrap();
        let mut out = vec![];
        assert!(c.frame(offer("offered"), &mut out).is_err());
        assert!(out.is_empty());
        assert!(load(&cfg).pending.is_none());
        fs::remove_dir(cfg.state.join("events.json.next")).unwrap();
        cleanup(&cfg);
    }
}
