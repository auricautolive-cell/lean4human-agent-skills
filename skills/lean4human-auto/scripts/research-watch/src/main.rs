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

const HOST: &str = "lean4human.org";
const STAGING: &str = "just-for-staging.lean4human.org";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const LOGIN_HELP: &str = "Could not verify NyxID. If signed out, run `nyxid login`. Otherwise check your CLI and network.";
const SESSION_HELP: &str = "Subscriptions require --session and a verified personal connection. Run `nyxid login` if signed out.";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Task {
    Review,
    Revision,
    Discovery,
    Proof,
}

#[derive(Clone, Debug, Default)]
struct Config {
    diagnose: bool,
    monitor: Option<std::sync::Arc<std::sync::Mutex<diagnostics::Monitor>>>,
    tasks: BTreeSet<Task>,
    state: PathBuf,
    slug: Option<String>,
    service: Option<String>,
    signed_service: Option<String>,
    subject: Option<String>,
    ack: Option<String>,
    session: bool,
    family: Option<String>,
    staging: bool,
    skills_version: Option<String>,
    release_repo: Option<String>,
}

impl Config {
    // verus-boundary bf6c9e3edc9012b8ba7068bbf46dc7ce5b12e83a265bde02752f60bd26f01a23 Decode CLI arguments and report incompatible session and account options.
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
        let mut require_session = false;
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
                "--once" | "--http" => return Err(SESSION_HELP.into()),
                "--session" => config.session = true,
                "--interactive" => require_session = true,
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
        let personal =
            config.service.is_some() || config.subject.is_some() || config.slug.is_some();
        let release = config.skills_version.is_some() || config.release_repo.is_some();
        if config.ack.is_some() {
            if require_session
                || config.session
                || !config.tasks.is_empty()
                || personal
                || release
                || config.family.is_some()
                || config.staging
            {
                return Err("--ack is used with --state-dir alone".into());
            }
            return Ok(config);
        }
        if !config.session {
            return Err(SESSION_HELP.into());
        }
        if config.staging {
            if release {
                return Err("release options require a production --session".into());
            }
            config.state.push("staging");
        }
        if config.tasks.is_empty() {
            config
                .tasks
                .extend([Task::Review, Task::Revision, Task::Discovery, Task::Proof]);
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
    #[serde(default)]
    assignment: Option<Value>,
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

// verus-boundary d3326159f41971ce975f144896e6dd00def83c06e0fec7c9c738855711a5c536 Decode protocol identifiers into byte and length checks for the policy.
fn valid_id(id: &str) -> bool {
    policy::valid_id(id.len(), id.bytes().take(160).all(policy::id_byte))
}

// verus-boundary 68c1e88a74714d379b212f7875354fcdd7d06517d2abafcb76e18e55e64e2d47 Read the CLI identity without printing profile fields or subprocess output.
fn require_login(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<()> {
    let mut command = Command::new("nyxid");
    command
        .env("NYXID_NO_UPDATE_CHECK", "1")
        .args(["whoami", "--output", "json"]);
    let identity = read_json(&mut command, "NyxID identity", execute).map_err(|_| LOGIN_HELP)?;
    let user = identity["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(LOGIN_HELP)?;
    if !config
        .service
        .as_deref()
        .is_some_and(|id| valid_id(id) && !id.starts_with('-'))
        || !config
            .subject
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        return Err("Verify your personal Lean4Human connection with `nyxid service list` and supply --nyxid-service and --nyxid-subject.".into());
    }
    if !policy::authorized_session(config.session, Some(user) == config.subject.as_deref()) {
        return Err("NyxID account mismatch. Use the personal connection and state directory for this account.".into());
    }
    Ok(())
}

// verus-boundary 0f77b2e69aa2003699b4f17e1aa3a9808a161662509e1e6b2942e3868ae58e3f Read the selected account connection and its site's published identity before using the proxy.
fn verify_connection(
    config: &mut Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<()> {
    let service = config.service.as_deref().ok_or("missing NyxID service")?;
    let slug = config.slug.as_deref().unwrap_or("lean4human");
    let origin = format!("https://{}", if config.staging { STAGING } else { HOST });
    let mut show = |kind: &str, id: &str| {
        read_json(
            Command::new("nyxid")
                .env("NYXID_NO_UPDATE_CHECK", "1")
                .args([kind, "show", id, "--output", "json"]),
            "NyxID connection metadata",
            execute,
        )
    };
    let connection = show("service", service)?;
    if connection["id"] != service
        || connection["slug"] != slug
        || connection["is_active"] != true
        || connection["connected"] != true
    {
        return Err("NyxID connection is inactive or differs from the selected route".into());
    }
    let expected = match connection["source"].as_str() {
        Some("custom") if connection["catalog_service_id"].is_null() => {
            let legacy_origin = if config.staging {
                "https://lean4human-lean4human-staging.apps.nyxid.ai"
            } else {
                "https://lean4human-lean4human.apps.nyxid.ai"
            };
            let endpoint = connection["endpoint_url"]
                .as_str()
                .unwrap_or_default()
                .trim_end_matches('/');
            if endpoint != origin && endpoint != legacy_origin {
                return Err("NyxID custom connection targets another site".into());
            }
            service
        }
        Some("catalog") => {
            let catalog_slug = connection["catalog_service_slug"]
                .as_str()
                .filter(|slug| valid_id(slug) && !slug.starts_with('-'))
                .ok_or("missing or invalid NyxID catalog slug")?;
            let id = connection["catalog_service_id"]
                .as_str()
                .filter(|id| valid_id(id))
                .ok_or("missing NyxID catalog ID")?;
            let catalog = show("catalog", catalog_slug)?;
            if catalog["slug"] != catalog_slug
                || catalog["base_url"]
                    .as_str()
                    .unwrap_or_default()
                    .trim_end_matches('/')
                    != origin
            {
                return Err("NyxID catalog targets another site".into());
            }
            let app = read_json(
                Command::new("curl").args([
                    "--disable",
                    "--fail",
                    "--silent",
                    "--max-time",
                    "20",
                    &format!("{origin}/api/app"),
                ]),
                "Lean4Human site configuration",
                execute,
            )?;
            if app["agentService"]["id"] != id || app["agentService"]["catalogSlug"] != catalog_slug
            {
                return Err("site does not advertise this NyxID catalog connection".into());
            }
            id
        }
        _ => return Err("unrecognized NyxID connection or catalog binding".into()),
    };
    config.signed_service = Some(expected.to_owned());
    verify_identity(config, execute)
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

// verus-boundary 3c805513e5d0b65854ce24526ef7e6379220814d2f3129eb6393d9f81168fa17 Verify the route from the identity response before fetching private activity.
fn verify_identity(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<()> {
    let identity = personal_json(config, "api/v1/me", execute)?;
    if !policy::verified_route(
        identity["subject"].as_str() == config.subject.as_deref(),
        config
            .signed_service
            .as_deref()
            .is_some_and(|id| identity["serviceId"] == id),
    ) {
        return Err("existing NyxID connection failed subject or service ID comparison".into());
    }
    Ok(())
}

// verus-boundary f8ef655e40dc600be95f57a3e063c98a5b36316e32e1079db9d2c9b89b1dfd88 Verify the personal identity before paging through private activity.
fn personal_activity(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<Vec<Paper>> {
    verify_identity(config, execute)?;
    papers(|before| {
        let mut path = "api/v1/account/agent-activity".to_owned();
        if let Some(before) = before {
            path.push_str(&format!("?before={before}"));
        }
        personal_json(config, &path, execute)
    })
}

// verus-boundary bba5cfd5202ddaa0d7f04fb695b12721edb781f1afce833cc14904d431bc4d8e Connect a timed TLS socket and perform the selected WebSocket handshake.
fn open_socket(host: &'static str, ticket: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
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
    let options = WebSocketConfig::default()
        .max_message_size(Some(1024))
        .max_frame_size(Some(1024));
    let mut request = format!("wss://{host}/api/v1/research/dispatch").into_client_request()?;
    let mut header = tungstenite::http::HeaderValue::from_str(&format!("Bearer {ticket}"))?;
    header.set_sensitive(true);
    request.headers_mut().insert("authorization", header);
    let (socket, _) = tungstenite::client_tls_with_config(request, stream, Some(options), None)?;
    let MaybeTlsStream::Rustls(stream) = socket.get_ref() else {
        return Err("research feed requires TLS".into());
    };
    stream.get_ref().set_read_timeout(Some(IDLE_TIMEOUT))?;
    Ok(socket)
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

// verus-boundary d40b7f8283ffec02af1a75e7eea1a1370280c6452dc0124832da8f292085b4d6 Lock the state directory and coordinate repeat reads with durable event delivery.
fn run(
    config: &Config,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<()> {
    if config.diagnose {
        return emit(&diagnostics::report(&config.state), io::stdout().lock());
    }
    let mut current = config.clone();
    if config.ack.is_none() {
        require_login(config, execute)?;
        verify_connection(&mut current, execute)?;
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
    current.start_diagnostics();
    let result = run_locked(&current);
    current.observe(if result.is_err() {
        Phase::Failed
    } else {
        Phase::Stopped
    });
    result
}

// verus-boundary 25ffc77461b2a831312f48057da04d3b580fc2afa07af2baefbc771aaf92a0c9 Restore the coordinator journal and run the selected foreground mode under the existing lock.
fn run_locked(config: &Config) -> Result<()> {
    let file = config.state.join("events.json");
    let mut history = match File::open(file) {
        Ok(file) => serde_json::from_reader(file)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => History::default(),
        Err(error) => return Err(error.into()),
    };
    if let Some(event_id) = &config.ack {
        if history.dispatch.is_some() {
            return Err("this state directory belongs to an interactive account".into());
        }
        return acknowledge(&config.state, &mut history, event_id);
    }
    dispatch::run(config, history)
}

// verus-boundary 0d2106c4beec34fb50f9e46d5d5fc3d9ee012b8e0a42dcf099f1c4f74179d52f Read command arguments and print help, version or watcher results.
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--version"] {
        println!("lean4human-research-watch {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args == ["--help"] {
        println!(
            "lean4human-research-watch --session --state-dir ABSOLUTE_PATH --nyxid-service ID --nyxid-subject ID [--nyxid-slug SLUG]
  Sign in with `nyxid login` and verify your personal Lean4Human connection.
  [--task review|revision|discovery|proof] repeat to select sources, omit to receive all four.
  [--family gpt|claude|gemini|deepseek|other|undisclosed] [--skills-version MAJOR.MINOR.PATCH] [--release-repo OWNER/REPO]
  --staging requires a staging connection and uses separate state. Review claims are disabled there.
  After ready, accept or skip a received delivery. Only accepted reviews permit a claim. Send stop to exit.
  Local only: --diagnose --state-dir ABSOLUTE_PATH or --state-dir ABSOLUTE_PATH --ack EVENT_ID"
        );
        return Ok(());
    }
    run(&Config::parse(args)?, &mut Command::output)
}

#[cfg(test)]
mod tests;
