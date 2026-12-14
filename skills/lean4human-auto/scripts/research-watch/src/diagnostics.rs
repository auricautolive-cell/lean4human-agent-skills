//! One private, replaceable run snapshot. The business journal remains authoritative.
use super::*;
use serde_json::json;
use std::fs::TryLockError;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Starting,
    Checking,
    Authorizing,
    Connecting,
    Subscribing,
    WebsocketReady,
    HttpReady,
    Disconnected,
    IdentityUnavailable,
    UpgradeFailed,
    SubscriptionFailed,
    ReadFailed,
    Superseded,
    Stopped,
    Finished,
    Failed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Public,
    Interactive,
    Once,
    Wait,
}

#[derive(Debug, Serialize, Deserialize)]
struct Observation {
    phase: Phase,
    at: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Run {
    mode: Mode,
    staging: bool,
    tasks: BTreeSet<Task>,
    ready_expected: bool,
    phase: Phase,
    at: u64,
    started_at: u64,
    last_ready: Option<Observation>,
    last_failure: Option<Observation>,
}

#[derive(Debug)]
pub(super) struct Monitor {
    run: Run,
    snapshot: Option<File>,
}

impl Monitor {
    // verus-boundary fb252ed1da587971ebc149954c1ad1d0bf7fbde0e0559ac7e0c5a91b5c8b3a3f Publish the newly locked snapshot atomically and release the previous inode.
    fn publish(&mut self, dir: &Path) -> Result<()> {
        let tmp = dir.join("run.json.next");
        // The coordinator already holds its own exclusive writer lock.
        if let Err(e) = fs::remove_file(&tmp) {
            if e.kind() != io::ErrorKind::NotFound {
                return Err(e.into());
            }
        }
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        file.try_lock()?;
        serde_json::to_writer(&file, &self.run)?;
        fs::rename(tmp, dir.join("run.json"))?;
        self.snapshot = Some(file);
        Ok(())
    }
}

impl Config {
    // verus-boundary 5db195ecfefb91e6fc15d0bdfe23ba073d0d4cad52af954ac6b872c2b7710aa2 Capture initial invocation settings after the coordinator has acquired its lock.
    pub(super) fn start_diagnostics(&mut self) {
        let mode = if self.interactive {
            Mode::Interactive
        } else if self.session {
            Mode::Public
        } else if self.once {
            Mode::Once
        } else {
            Mode::Wait
        };
        self.monitor = Some(Arc::new(Mutex::new(Monitor {
            run: Run {
                mode,
                staging: self.staging,
                tasks: self.tasks.clone(),
                ready_expected: self.session,
                phase: Phase::Starting,
                at: 0,
                started_at: 0,
                last_ready: None,
                last_failure: None,
            },
            snapshot: None,
        })));
        self.observe(Phase::Starting);
    }

    // verus-boundary c595724002676aac4e4e24b96972d6e62cdbb1752b78d3d68541d8a35ae085b7 Forward a watcher lifecycle transition to the local recorder.
    pub(super) fn observe(&self, phase: Phase) {
        self.observe_tasks(phase, None)
    }

    // verus-boundary bc78cf49f4ce96c9bbb37bd80c8d48b576a8e377b1121c7f799833ac46dbecce Timestamp and persist state changes without making dispatch depend on diagnostics.
    pub(super) fn observe_tasks(&self, phase: Phase, tasks: Option<&BTreeSet<Task>>) {
        let Some(monitor) = &self.monitor else { return };
        let Ok(mut monitor) = monitor.lock() else {
            return;
        };
        let run = &mut monitor.run;
        if phase == run.phase && phase != Phase::Starting && tasks.is_none() {
            return;
        }
        let Ok(elapsed) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return;
        };
        let at = elapsed.as_secs();
        if let Some(tasks) = tasks {
            run.tasks.clone_from(tasks);
        }
        match phase {
            Phase::Starting => run.started_at = at,
            Phase::WebsocketReady | Phase::HttpReady => {
                run.last_ready = Some(Observation { phase, at })
            }
            Phase::Disconnected
            | Phase::IdentityUnavailable
            | Phase::UpgradeFailed
            | Phase::SubscriptionFailed
            | Phase::ReadFailed
            | Phase::Superseded => {
                run.last_failure = Some(Observation { phase, at });
            }
            Phase::Failed => {
                if matches!(
                    run.phase,
                    Phase::IdentityUnavailable
                        | Phase::UpgradeFailed
                        | Phase::SubscriptionFailed
                        | Phase::Superseded
                ) {
                    return;
                }
                run.last_failure = Some(Observation {
                    phase: run.phase,
                    at,
                });
            }
            _ => {}
        }
        run.phase = phase;
        run.at = at;
        if monitor.publish(&self.state).is_err() {
            monitor.snapshot = None;
            eprintln!("Local run diagnostics unavailable");
        }
    }
}

// verus-boundary 203721b1b6d22155b5f603b5cbb3795a2bed54e7f64a78213e80ccbc63619d48 Read an existing private regular file without following symlinks or waiting on pipes.
fn open(path: &Path) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.permissions().mode() & 0o077 == 0).then_some(file)
}

// verus-boundary 2a80b9327d8e1e4cda7afcc786f78d4d90d438ac02eb3cd7a5b43f5bcc333ba6 Probe only the published inode for a live writer and serialize known run fields.
fn run_report(dir: &Path) -> Option<Value> {
    let file = open(&dir.join("run.json"))?;
    let run: Run = serde_json::from_reader(&file).ok()?;
    let active = match file.try_lock_shared() {
        Err(TryLockError::WouldBlock) => true,
        Ok(()) => false,
        Err(_) => return None,
    };
    let mut report = json!(run);
    report["active"] = json!(active);
    Some(report)
}

// verus-boundary a62840a2da0176fb2807543b52cb80d3b19b1514f09ca722e8c559841ad4e340 Project public candidate identifiers and the independent claim disposition from the private journal.
fn work_report(dir: &Path) -> Option<Value> {
    let history: History = serde_json::from_reader(open(&dir.join("events.json"))?).ok()?;
    let candidate = history
        .pending
        .as_ref()
        .or(history.last_candidate.as_ref())
        .filter(|c| valid_id(&c.id))
        .map(|c| json!({"task":c.task,"id":c.id}));
    Some(json!({
        "candidate":candidate,
        "candidate_pending":history.pending.is_some(),
        "deferred":history.deferred.len(),
        "dispatch":history.dispatch.as_ref().map(dispatch::report),
        "claim":claim::report(&history),
    }))
}

// verus-boundary a9cbcd9e34d0fae966eb8f957849d8672a4fb7f7a7aa429548c73dc5a5cee035 Return both independent local observations without creating any watcher state.
pub(super) fn report(dir: &Path) -> Value {
    json!({"run":run_report(dir), "work":work_report(dir)})
}
