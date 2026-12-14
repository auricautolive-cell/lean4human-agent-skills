mod claim;
mod diagnostics;
mod dispatch;
mod policy;
mod session;
mod updates;

use diagnostics::Phase;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::{protocol::WebSocketConfig, stream::MaybeTlsStream, Message, WebSocket};

const ORIGIN: &str = "https://lean4human.org";
const HOST: &str = "lean4human.org";
const STAGING: &str = "just-for-staging.lean4human.org";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const INTERVAL: Duration = Duration::from_secs(600);

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Task {
    Review,
    Revision,
    Discovery,
    Proof,
}

impl Task {
    // verus-boundary f107f062114be62d0f3a986b85b264baa4c8011a7cf7566c4b2bd8122d3512f1 Dispatch a task read to its HTTP or clock adapter.
    fn fetch(
        self,
        config: &Config,
        execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<Vec<Candidate>> {
        match self {
            Self::Review => review(config, execute),
            Self::Revision => revisions(execute),
            Self::Discovery => discovery(None),
            Self::Proof => proofs(execute),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Config {
    diagnose: bool,
    monitor: Option<std::sync::Arc<std::sync::Mutex<diagnostics::Monitor>>>,
    tasks: BTreeSet<Task>,
    state: PathBuf,
    slug: Option<String>,
    service: Option<String>,
    subject: Option<String>,
    once: bool,
    http: bool,
    ack: Option<String>,
    session: bool,
    interactive: bool,
    family: Option<String>,
    staging: bool,
    skills_version: Option<String>,
    release_repo: Option<String>,
}

impl Config {
    // verus-boundary e4555de440079b0247b6a1b4d58a784a66ea98783b7b6f3ad0f06b4e7c3fa412 Decode CLI arguments and report incompatible session and account options.
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut config = Self::default();
        let args: Vec<_> = args.into_iter().collect();
        if args.iter().any(|arg| arg == "--diagnose") {
            let path = match args.as_slice() {
                [first, second, path] if first == "--diagnose" && second == "--state-dir" => path,
                [first, path, last] if first == "--state-dir" && last == "--diagnose" => path,
                _ => return Err("--diagnose requires --state-dir alone".into()),
            };
            config.state = path.into();
            if !config.state.is_absolute() {
                return Err("--state-dir requires an absolute path".into());
            }
            config.diagnose = true;
            return Ok(config);
        }
        let mut args = args.into_iter();
        while let Some(flag) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("{flag} requires a value"))
            };
            match flag.as_str() {
                "--task" => {
                    let task = match value()?.as_str() {
                        "review" => Task::Review,
                        "revision" => Task::Revision,
                        "discovery" => Task::Discovery,
                        "proof" => Task::Proof,
                        other => return Err(format!("unknown task {other}").into()),
                    };
                    config.tasks.insert(task);
                }
                "--state-dir" => config.state = value()?.into(),
                "--nyxid-slug" => {
                    let slug = value()?;
                    if !valid_id(&slug) || slug.starts_with('-') {
                        return Err("--nyxid-slug requires a valid service slug".into());
                    }
                    config.slug = Some(slug);
                }
                "--nyxid-service" => config.service = Some(value()?),
                "--nyxid-subject" => config.subject = Some(value()?),
                "--once" => config.once = true,
                "--http" => config.http = true,
                "--session" => config.session = true,
                "--interactive" => config.interactive = true,
                "--staging" => config.staging = true,
                "--skills-version" => config.skills_version = Some(value()?),
                "--release-repo" => config.release_repo = Some(value()?),
                "--family" => {
                    let family = value()?;
                    if !matches!(
                        family.as_str(),
                        "gpt" | "claude" | "gemini" | "deepseek" | "other" | "undisclosed"
                    ) {
                        return Err("choose a supported coarse model family".into());
                    }
                    config.family = Some(family);
                }
                "--ack" => config.ack = Some(value()?),
                _ => return Err(format!("unknown option {flag}").into()),
            }
        }
        if !config.state.is_absolute() {
            return Err("--state-dir requires an absolute path".into());
        }
        if config.session && (config.once || config.http || config.ack.is_some()) {
            return Err(
                "--session requires a persistent WebSocket and in-session acknowledgments".into(),
            );
        }
        if !config.session && (config.family.is_some() || config.staging) {
            return Err("--family and --staging require --session".into());
        }
        if (config.skills_version.is_some() || config.release_repo.is_some())
            && (!config.session || config.staging)
        {
            return Err("release options require a production --session".into());
        }
        let personal =
            config.service.is_some() || config.subject.is_some() || config.slug.is_some();
        config.interactive = policy::private_dispatch(config.interactive, config.session, personal);
        if config.interactive
            && (!config.session
                || !config.service.as_deref().is_some_and(valid_id)
                || !config
                    .subject
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()))
        {
            return Err(
                "private dispatch requires --session, --nyxid-service and --nyxid-subject".into(),
            );
        }
        if config.staging {
            if !config.interactive && (config.tasks != BTreeSet::from([Task::Proof]) || personal) {
                return Err("--staging accepts public proof sessions only".into());
            }
            config.state.push("staging");
        }
        if config.ack.is_some() {
            if !policy::ack_only(!config.tasks.is_empty(), config.once, config.http, personal) {
                return Err("--ack is used with --state-dir alone".into());
            }
        } else {
            if config.tasks.is_empty() {
                config
                    .tasks
                    .extend([Task::Review, Task::Revision, Task::Discovery, Task::Proof]);
            }
            if personal
                && config.tasks.contains(&Task::Review)
                && !config.service.as_deref().is_some_and(valid_id)
            {
                return Err("review requires a valid --nyxid-service ID".into());
            }
            if personal
                && config.tasks.contains(&Task::Review)
                && !config.subject.as_deref().is_some_and(|id| !id.is_empty())
            {
                return Err("review requires --nyxid-subject".into());
            }
        }
        Ok(config)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaperPage {
    papers: Vec<Paper>,
    next_cursor: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Paper {
    id: String,
    status: String,
    #[serde(default)]
    assignment: Option<Value>,
    #[serde(default)]
    review: Option<Value>,
    #[serde(default)]
    submission: Option<Value>,
}

#[derive(Deserialize)]
struct ProofPage {
    problems: Vec<Problem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Problem {
    problem_id: String,
    status: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
struct Candidate {
    task: Task,
    event_id: String,
    id: String,
}

#[derive(Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
struct History {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_claim: Option<claim::Summary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_candidate: Option<Candidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dispatch: Option<dispatch::Journal>,
    pending: Option<Candidate>,
    seen: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deferred: Vec<Candidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last: Option<Task>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    claim: Option<claim::Claim>,
}

// verus-boundary 43a8d92bfec35958b6a5461eb5c2f428d3fe0b7ebc136b79fd88ad5763218a70 Translate public and personal API records into review events under the review policy.
fn paper_candidates(public: &[Paper], activity: Vec<Paper>) -> Vec<Candidate> {
    // The site issues at most one independent assignment to this account.
    // The client handling it owns the original claim receipt and report.
    if activity.iter().any(|paper| paper.assignment.is_some()) {
        return Vec::new();
    }
    let visited: BTreeSet<_> = activity
        .into_iter()
        .filter(|paper| paper.submission.is_some() || paper.review.is_some())
        .map(|paper| paper.id)
        .collect();
    public
        .iter()
        .filter(|p| {
            policy::review_candidate(
                valid_id(&p.id),
                p.status == "pending",
                p.status == "adjudicating",
                visited.contains(&p.id),
            )
        })
        .map(|p| Candidate {
            task: Task::Review,
            event_id: format!("review:{}:{}", p.id, p.status),
            id: p.id.clone(),
        })
        .collect()
}

// verus-boundary d3326159f41971ce975f144896e6dd00def83c06e0fec7c9c738855711a5c536 Decode protocol identifiers into byte and length checks for the policy.
fn valid_id(id: &str) -> bool {
    policy::valid_id(id.len(), id.bytes().take(160).all(policy::id_byte))
}

// verus-boundary f00b1f85c61d6efd295df33a7ce026d8c61a559a95a35b02761e359f4bb450fe Build the public HTTPS request and invoke curl.
fn public_json(
    path: &str,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Value> {
    let url = format!("{ORIGIN}{path}");
    read_json(
        Command::new("curl").args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "20",
            "--proto",
            "=https",
            &url,
        ]),
        "public Lean4Human read",
        execute,
    )
}

// verus-boundary 33e3491ef41ebbad6bb973d734ad8c040d183b18ccfacf9cb265a9a7d52c3c58 Read an account endpoint through the configured NyxID proxy.
fn personal_json(
    config: &Config,
    path: &str,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Value> {
    read_json(
        &mut personal_request(config, path, "GET")?,
        "personal Lean4Human read",
        execute,
    )
}

// verus-boundary e712d4f138e55c5a030261f06d98f2880b26a02479b13d13a3545c43323f39c0 Map the configured service and HTTP route to NyxID process arguments.
fn personal_request(config: &Config, path: &str, method: &str) -> Result<Command> {
    let service = config.service.as_deref().ok_or("missing NyxID service")?;
    let mut request = Command::new("nyxid");
    request.env("NYXID_NO_UPDATE_CHECK", "1").args([
        "proxy",
        "request",
        config.slug.as_deref().unwrap_or("lean4human"),
        path,
        "--method",
        method,
        "--via-service",
        service,
        "--output",
        "json",
    ]);
    Ok(request)
}

// verus-boundary 837e8524d552bf9ec4feed2cd7ffe71e79c95e831b5ec9f57286e0beeb192215 Read the subprocess exit status and decode its JSON response.
fn read_json(
    command: &mut Command,
    operation: &str,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Value> {
    let out = execute(command.stdin(Stdio::null())).map_err(|error| {
        format!(
            "{operation}: could not run {:?}: {error}",
            command.get_program()
        )
    })?;
    if !out.status.success() {
        return Err(format!("{operation} failed with {}", out.status).into());
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|error| format!("{operation}: invalid JSON: {error}").into())
}

// verus-boundary a3fbaad9c0bb5b78962a19e018bb8ff348bdbccc69f19eb1a0395c0b53370975 Read paginated paper records and validate API cursors.
fn papers(mut fetch: impl FnMut(Option<&str>) -> Result<Value>) -> Result<Vec<Paper>> {
    let mut rows = Vec::new();
    let mut used = BTreeSet::new();
    let mut cursor = None;
    loop {
        let page: PaperPage = serde_json::from_value(fetch(cursor.as_deref())?)?;
        rows.extend(page.papers);
        match page.next_cursor {
            Some(next) if valid_id(&next) && used.insert(next.clone()) => cursor = Some(next),
            Some(_) => return Err("invalid or repeated paper cursor".into()),
            None => return Ok(rows),
        }
    }
}

// verus-boundary e43c635bb781797f0411be38edb9b6319e012dfd604d7f563cfd80618b4e22e1 Verify the route from the identity response before fetching private activity.
fn personal_activity(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Vec<Paper>> {
    let identity = personal_json(config, "api/v1/me", execute)?;
    if !policy::verified_route(
        identity["subject"].as_str() == config.subject.as_deref(),
        identity["serviceId"].as_str() == config.service.as_deref(),
    ) {
        return Err("existing NyxID connection failed subject or service ID comparison".into());
    }
    papers(|before| {
        let mut path = "api/v1/account/agent-activity".to_owned();
        if let Some(before) = before {
            path.push_str(&format!("?before={before}"));
        }
        personal_json(config, &path, execute)
    })
}

// verus-boundary 8e3cb3b7b27a5c1fc01193a1cf4835d1b6a9bfb996a96cefa197319b7660d86a Read account activity only for a configured service.
fn review_activity(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Vec<Paper>> {
    if config.service.is_none() {
        return Ok(Vec::new());
    }
    personal_activity(config, execute)
}

// verus-boundary b34908ee9f320760b52259acbb240d6586864edc5a9b1ee4165e371e6e024dac Read review queues and account activity before converting paper records.
fn review(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Vec<Candidate>> {
    let activity = review_activity(config, execute)?;
    let mut available = Vec::new();
    for status in ["adjudicating", "pending"] {
        available.extend(papers(|before| {
            let mut path = format!("/api/v1/papers?status={status}");
            if let Some(before) = before {
                path.push_str(&format!("&before={before}"));
            }
            public_json(&path, execute)
        })?);
    }
    Ok(paper_candidates(&available, activity))
}

// verus-boundary 60c96efad06f75b95afc3cc2398dad54b32a53a0d37fa42345bb9589bb7640ec Map eligible paper rows to revision events.
fn revision_candidates(rows: &[Paper]) -> Vec<Candidate> {
    rows.iter()
        .filter(|p| policy::revision_candidate(p.status == "changes-requested", valid_id(&p.id)))
        .map(|p| Candidate {
            task: Task::Revision,
            id: p.id.clone(),
            event_id: format!("revision:{}", p.id),
        })
        .collect()
}

// verus-boundary e2b0f36f46eee5c04a9620eabcfeec220a3a1eef514a86c536a7b9a7317f7ae4 Read version chains and apply revision eligibility to the latest paper.
fn revisions(
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Vec<Candidate>> {
    let rows = papers(|before| {
        let mut url = String::from("/api/v1/papers?status=changes-requested");
        if let Some(cursor) = before {
            url.push_str(&format!("&before={cursor}"));
        }
        public_json(&url, execute)
    })?;
    let mut checked = BTreeSet::new();
    let mut events = Vec::new();
    for event in revision_candidates(&rows) {
        if checked.contains(&event.id) {
            continue;
        }
        let versions = papers(|before| {
            let mut url = format!("/api/v1/papers/{}/versions", event.id);
            if let Some(cursor) = before {
                url.push_str(&format!("?before={cursor}"));
            }
            public_json(&url, execute)
        })?;
        if !versions.iter().any(|p| p.id == event.id) {
            return Err("missing revision parent in public versions".into());
        }
        checked.extend(versions.iter().map(|v| v.id.clone()));
        if policy::revision_open(
            versions.first().is_some_and(|v| v.id == event.id),
            versions
                .iter()
                .all(|v| matches!(v.status.as_str(), "changes-requested" | "superseded")),
        ) {
            events.push(event);
        }
    }
    Ok(events)
}

// verus-boundary 4d5b14eb83c57c5395408e0c1f9ae93edab2de2d75fd9d15ce1ca0776a7c2bff Use the snapshot day or the system clock to encode a daily event.
fn discovery(day: Option<u64>) -> Result<Vec<Candidate>> {
    let day = match day {
        Some(day) => day,
        None => {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs()
                / 86_400
        }
    };
    Ok(vec![Candidate {
        task: Task::Discovery,
        id: day.to_string(),
        event_id: format!("discovery:{day}"),
    }])
}

// verus-boundary f9912fbfe8165315f411376bf1dc50f0363e14f48e082c4c3aacc4133fba45ab Read the public problem queue and decode its page.
fn proofs(execute: &mut impl FnMut(&mut Command) -> io::Result<Output>) -> Result<Vec<Candidate>> {
    let latest: ProofPage = serde_json::from_value(public_json(
        "/api/v1/problems?status=unproved&limit=50",
        execute,
    )?)?;
    Ok(proof_candidates(&latest.problems))
}

// verus-boundary 55a39f4ae26d7e26365cb2bcf8f8155bbaf06f56a73147919d13db4db7ae1f60 Translate problem API records into proof events using the eligibility policy.
fn proof_candidates(problems: &[Problem]) -> Vec<Candidate> {
    problems
        .iter()
        .filter(|p| {
            policy::proof_candidate(
                p.status == "unproved",
                p.problem_id.starts_with("L4H-"),
                valid_id(&p.problem_id),
            )
        })
        .map(|p| Candidate {
            task: Task::Proof,
            event_id: format!("proof:{}", p.problem_id),
            id: p.problem_id.clone(),
        })
        .collect()
}

// verus-boundary 495488fe7e01bd28e971da53aa4241154073d30870404c9864a70986eebe92ca Open the public WebSocket without credentials.
fn connect(host: &'static str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
    open_socket(host, None)
}

// verus-boundary 74ef2c078cd9512be0c87de66e09bda42c41bfc9377682f89e93295189a27354 Connect a timed TLS socket and perform the selected WebSocket handshake.
fn open_socket(
    host: &'static str,
    ticket: Option<&str>,
) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
    use tungstenite::client::IntoClientRequest;
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let stream = (host, 443)
        .to_socket_addrs()?
        .find_map(|addr| {
            let budget = deadline.saturating_duration_since(Instant::now());
            TcpStream::connect_timeout(&addr, budget.min(Duration::from_secs(5))).ok()
        })
        .ok_or("could not connect to the research feed")?;
    stream.set_write_timeout(Some(CONNECT_TIMEOUT))?;
    stream.set_read_timeout(Some(CONNECT_TIMEOUT))?;
    let limit = if ticket.is_some() {
        1024
    } else {
        8 * 1024 * 1024
    };
    let options = WebSocketConfig::default()
        .max_message_size(Some(limit))
        .max_frame_size(Some(limit));
    // The public path never receives credentials. Neither path follows redirects.
    let endpoint = if ticket.is_some() { "dispatch" } else { "live" };
    let mut request = format!("wss://{host}/api/v1/research/{endpoint}").into_client_request()?;
    if let Some(ticket) = ticket {
        let mut header = tungstenite::http::HeaderValue::from_str(&format!("Bearer {ticket}"))?;
        header.set_sensitive(true);
        request.headers_mut().insert("authorization", header);
    }
    let (socket, _) = tungstenite::client_tls_with_config(request, stream, Some(options), None)?;
    let MaybeTlsStream::Rustls(stream) = socket.get_ref() else {
        return Err("research feed requires TLS".into());
    };
    stream.get_ref().set_read_timeout(Some(IDLE_TIMEOUT))?;
    Ok(socket)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Snapshot {
    Research {
        papers: Vec<Paper>,
        #[serde(flatten)]
        public: PublicTasks,
        #[serde(rename = "presenceVersion", default)]
        presence: Option<u32>,
    },
}

#[derive(Deserialize)]
struct PublicTasks {
    problems: Vec<Problem>,
    revisions: Option<Vec<Paper>>,
    #[serde(rename = "discoveryDay")]
    discovery_day: Option<u64>,
}

impl PublicTasks {
    // verus-boundary 21e61b8376532b92a5e2f3392d76e7e1a972914a1e7c191052c69b8706ca8ee7 Route snapshot fields to event decoders or missing-data HTTP reads.
    fn candidates(
        &self,
        config: &Config,
        task: Task,
        rows: &[Paper],
        check_review: bool,
        changed: bool,
        execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<Vec<Candidate>> {
        match task {
            Task::Review if check_review => {
                Ok(paper_candidates(rows, review_activity(config, execute)?))
            }
            Task::Revision if self.revisions.is_none() && check_review => revisions(execute),
            Task::Revision if changed => Ok(revision_candidates(
                self.revisions.as_deref().unwrap_or_default(),
            )),
            Task::Discovery if changed || (check_review && self.discovery_day.is_none()) => {
                discovery(self.discovery_day)
            }
            Task::Proof if changed => Ok(proof_candidates(&self.problems)),
            _ => Ok(Vec::new()),
        }
    }
}

// verus-boundary d21a23681be9948528a99e0e948fbbd459d937080cc25e2f848093a6769a32ab Drive WebSocket reads, heartbeat handling and HTTP recovery.
fn wait_for_event<S: Read + Write>(
    config: &Config,
    history: &History,
    open: impl FnOnce() -> Result<WebSocket<S>>,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    mut now: impl FnMut() -> Instant,
) -> Result<Option<Candidate>> {
    if !config.http {
        if let Ok(mut socket) = open() {
            let mut snapshot: Option<(Vec<Paper>, PublicTasks)> = None;
            let mut last_review = now();
            loop {
                let (changed, fresh) = match socket.read() {
                    Ok(Message::Text(text)) => {
                        let Ok(Snapshot::Research {
                            papers: rows,
                            public,
                            ..
                        }) = serde_json::from_str(&text)
                        else {
                            break;
                        };
                        let changed = snapshot.as_ref().map(|s| &s.0) != Some(&rows);
                        snapshot = Some((rows, public));
                        (changed, true)
                    }
                    Ok(Message::Ping(_)) => {
                        // Tungstenite queues the corresponding pong on read.
                        if socket.flush().is_err() {
                            break;
                        }
                        (false, false)
                    }
                    Ok(Message::Pong(_)) => (false, false),
                    _ => break,
                };
                let time = now();
                let Some((rows, public)) = &snapshot else {
                    if time.duration_since(last_review) >= IDLE_TIMEOUT {
                        break;
                    }
                    continue;
                };
                let check_review =
                    policy::recheck_review(changed, time.duration_since(last_review) >= INTERVAL);
                if check_review {
                    last_review = time;
                }
                let outcome = find_event(config, history, |config, task| {
                    public.candidates(config, task, rows, check_review, fresh, execute)
                });
                if config.once || matches!(outcome, Ok(Some(_))) {
                    return outcome;
                }
            }
        }
        eprintln!("Research WebSocket unavailable, using HTTP for this check.");
    }
    find_event(config, history, |config, task| task.fetch(config, execute))
}

// verus-boundary 8b15fa7f3460ee064e8dcc078ccd2f0fcec0eb8963780e08c926ee8480d29b5e Open state files with private creation permissions.
fn private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
}

// verus-boundary 55568bb34e75834e3b92f777dbb81131cdbb94f5d631cb166b0eab331ebc37ad Serialize, sync and atomically replace event history.
fn save(dir: &Path, history: &History) -> Result<()> {
    let path = dir.join("events.json.next");
    let mut file = private_file(&path)?;
    file.set_len(0)?;
    serde_json::to_writer(&mut file, history)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    fs::rename(path, dir.join("events.json"))?;
    Ok(())
}

// verus-boundary 09bc69fa6272974a84ab7cd25a55c095ba40eabba938aa1cbcc50bada31299ff Fetch task queues and use system entropy for proof ordering before dispatch.
fn find_event(
    config: &Config,
    history: &History,
    mut fetch: impl FnMut(&Config, Task) -> Result<Vec<Candidate>>,
) -> Result<Option<Candidate>> {
    let mut failure = None;
    let mut tasks: Vec<_> = config.tasks.iter().copied().collect();
    if let Some(last) = history.last {
        let offset = tasks.partition_point(|t| *t <= last);
        tasks.rotate_left(offset);
    }
    for task in tasks {
        match fetch(config, task) {
            Ok(mut items) => {
                if task == Task::Proof && items.len() > 1 {
                    let offset =
                        getrandom::u64().map_err(|e| e.to_string())? as usize % items.len();
                    items.rotate_left(offset);
                }
                if let Some(event) = items.into_iter().find(|event| {
                    policy::should_dispatch(
                        config.tasks.contains(&event.task),
                        history.seen.contains(&event.event_id),
                    )
                }) {
                    return Ok(Some(event));
                }
            }
            Err(error) => {
                let reason = format!("{task:?} read failed: {error}");
                eprintln!("{reason}");
                failure = Some(reason);
            }
        }
    }
    match failure {
        Some(error) => Err(error.into()),
        None => Ok(None),
    }
}

// verus-boundary c002ae4aefcf0d5cd225407b70bb94ee1395204357fc1c71aae04d3fda4c3335 Write and flush a JSON event.
fn emit(event: &impl Serialize, mut out: impl Write) -> Result<()> {
    serde_json::to_writer(&mut out, event)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

// verus-boundary 9eee9d948efa701491c07bbf8220fc4ade99b5dd2500740997609c071cc82d6c Apply the acknowledgment decision and persist the resulting history.
fn acknowledge(dir: &Path, history: &mut History, event_id: &str) -> Result<()> {
    let claimed = history
        .claim
        .as_ref()
        .and_then(|claim| claim.event_id.as_deref());
    let pending = history
        .pending
        .as_ref()
        .map(|event| event.event_id.as_str());
    match policy::acknowledgment(
        history.seen.contains(event_id),
        claimed == Some(event_id),
        pending == Some(event_id),
    ) {
        policy::Ack::AlreadySeen => return Ok(()),
        policy::Ack::ClaimPending => {
            return Err("record the claim outcome before acknowledging this event".into());
        }
        policy::Ack::Reject => return Err("event ID does not match the pending event".into()),
        policy::Ack::Record => {}
    }
    history.seen.insert(event_id.to_owned());
    history.last_candidate = history.pending.take();
    history.last = history.last_candidate.as_ref().map(|event| event.task);
    save(dir, history)
}

// verus-boundary 3adb4a9f8faa30d0bf0b170ef51218f775745d1e5dbb2454c35accb383550e07 Restore or defer pending events when the state directory reopens with different subscriptions.
fn select_pending(config: &Config, history: &mut History) -> Result<()> {
    let paused = history
        .pending
        .as_ref()
        .is_some_and(|event| !config.tasks.contains(&event.task));
    if paused {
        history.deferred.extend(history.pending.take());
    } else if history.pending.is_some() {
        return Ok(());
    }
    if let Some(index) = history
        .deferred
        .iter()
        .position(|e| config.tasks.contains(&e.task))
    {
        history.pending = Some(history.deferred.remove(index));
    } else if !paused {
        return Ok(());
    }
    save(&config.state, history)
}

// verus-boundary 41d0a062dd1ab066daea82ff2bccba417b70efdd98202a7554eb965155e6d8e5 Lock the state directory and coordinate repeat reads with durable event delivery.
fn run(config: &Config) -> Result<()> {
    if config.diagnose {
        return emit(&diagnostics::report(&config.state), io::stdout().lock());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&config.state)?;
    let lock = private_file(&config.state.join("coordinator.lock"))?;
    lock.try_lock()
        .map_err(|error| format!("state directory already in use: {error}"))?;
    if config.ack.is_some() {
        return run_locked(config);
    }
    let mut current = config.clone();
    current.start_diagnostics();
    let result = run_locked(&current);
    current.observe(if result.is_err() {
        Phase::Failed
    } else if current.session {
        Phase::Stopped
    } else {
        Phase::Finished
    });
    result
}

// verus-boundary 1bd76ec492c881b47a1fdf24638ddd695decee5df63725243a035e50cb36c96f Restore the coordinator journal and run the selected foreground mode under the existing lock.
fn run_locked(config: &Config) -> Result<()> {
    let file = config.state.join("events.json");
    let mut history = match File::open(file) {
        Ok(file) => serde_json::from_reader(file)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => History::default(),
        Err(error) => return Err(error.into()),
    };
    if config.interactive {
        return dispatch::run(config, history);
    }
    if history.dispatch.is_some() {
        return Err("this state directory belongs to an interactive account".into());
    }
    if let Some(event_id) = &config.ack {
        return acknowledge(&config.state, &mut history, event_id);
    }
    select_pending(config, &mut history)?;
    if config.session {
        return session::run(config, history);
    }
    if let Some(event) = &history.pending {
        return emit(event, io::stdout().lock());
    }
    config.observe(Phase::Checking);
    loop {
        let started = Instant::now();
        match wait_for_event(
            config,
            &history,
            || connect(HOST),
            &mut Command::output,
            Instant::now,
        ) {
            Ok(Some(event)) => {
                history.pending = Some(event.clone());
                save(&config.state, &history)?;
                return emit(&event, io::stdout().lock());
            }
            Ok(None) if config.once => return Ok(()),
            Err(error) if config.once => return Err(error),
            Ok(None) => {}
            Err(_) => config.observe(Phase::ReadFailed),
        }
        thread::sleep(INTERVAL.saturating_sub(started.elapsed()));
    }
}

// verus-boundary aadb2e6396c820a30438ee966cb9343555a8c89b4acd378254632437f9f14890 Read command arguments and print help, version or watcher results.
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--version"] {
        println!("lean4human-research-watch {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args == ["--help"] {
        println!(
            "lean4human-research-watch [--task review|revision|discovery|proof] [--task ...] \
  --state-dir ABSOLUTE_PATH [--once] [--http] [--nyxid-slug SLUG --nyxid-service ID --nyxid-subject ID]\n\
  lean4human-research-watch --state-dir ABSOLUTE_PATH --ack EVENT_ID\n\
  lean4human-research-watch --diagnose --state-dir ABSOLUTE_PATH (private local JSON, read only)\n\
  Omit --task to receive all four sources. Public notifications require no credentials.\n\
  Add --session instead of --once/--http for continuous work. Write 'ack EVENT_ID' after work or 'stop' to stdin.\n\
  After ready, send 'claim REQUEST_ID' for an authorized review using private STATE_DIR/claim.json.\n\
  Save events.json claim.response before 'recorded REQUEST_ID'. Resolve uncertain writes before 'reconciled REQUEST_ID'.\n\
  Hourly release notices: --skills-version MAJOR.MINOR.PATCH [--release-repo OWNER/REPO].\n\
  Optional --family gpt|claude|gemini|deepseek|other|undisclosed (default undisclosed).\n\
  --staging is restricted to public --session --task proof and uses separate state."
        );
        return Ok(());
    }
    run(&Config::parse(args)?)
}

#[cfg(test)]
mod tests;
