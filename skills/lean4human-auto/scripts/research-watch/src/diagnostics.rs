//! Private snapshot and bounded lifecycle history. Only the business journal drives recovery.
use super::*;
use serde_json::json;
use std::fs::TryLockError;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DisconnectKind {
    PeerClose,
    IdleTimeout,
    TransportError,
    Unknown,
}

#[derive(Debug, Serialize, Deserialize)]
struct Disconnect {
    at: u64,
    kind: DisconnectKind,
    duration_secs: u64,
    recovered_at: Option<u64>,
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
    last_disconnect: Option<Disconnect>,
}

#[derive(Debug)]
pub(super) struct Monitor {
    run: Run,
    snapshot: Option<File>,
    log_day: Option<u64>,
}

impl Monitor {
    // verus-boundary c028b6068e4e6c82af9c1c45d3c93f2f91d47d5dd4bb0892111668e68eb58091 Rotate private UTC log files and append one allowlisted lifecycle record.
    fn append(
        &mut self,
        dir: &Path,
        at: u64,
        phase: Phase,
        disconnect: Option<(DisconnectKind, u64)>,
    ) -> io::Result<()> {
        let day = at / 86_400;
        if self.log_day != Some(day) {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(old) = name
                    .to_str()
                    .and_then(|n| n.strip_prefix("watch-"))
                    .and_then(|n| n.strip_suffix(".jsonl"))
                    .and_then(|n| n.parse::<u64>().ok())
                else {
                    continue;
                };
                if policy::expired_log(old, day)
                    && name == format!("watch-{old}.jsonl").as_str()
                    && entry.file_type()?.is_file()
                {
                    fs::remove_file(entry.path())?;
                }
            }
            self.log_day = Some(day);
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join(format!("watch-{day}.jsonl")))?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.permissions().mode() & 0o777 != 0o600 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut row = json!({"at":at, "phase":phase});
        if let Some((kind, duration)) = disconnect {
            row["kind"] = json!(kind);
            row["duration_secs"] = json!(duration);
        }
        let mut bytes = serde_json::to_vec(&row)?;
        bytes.push(b'\n');
        file.write_all(&bytes)
    }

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
    // verus-boundary cf7ab81585be4190d52daa45af970e4df04b2853375e66bd74f41fdca446616f Capture initial invocation settings after the coordinator has acquired its lock.
    pub(super) fn start_diagnostics(&mut self) {
        self.monitor = Some(Arc::new(Mutex::new(Monitor {
            run: Run {
                mode: Mode::Interactive,
                staging: self.staging,
                tasks: self.tasks.clone(),
                ready_expected: self.session,
                phase: Phase::Starting,
                at: 0,
                started_at: 0,
                last_ready: None,
                last_failure: None,
                last_disconnect: None,
            },
            snapshot: None,
            log_day: None,
        })));
        self.observe(Phase::Starting);
    }

    // verus-boundary c595724002676aac4e4e24b96972d6e62cdbb1752b78d3d68541d8a35ae085b7 Forward a watcher lifecycle transition to the local recorder.
    pub(super) fn observe(&self, phase: Phase) {
        self.observe_tasks(phase, None)
    }

    // verus-boundary 10db1725cc16a817fd5bbcaa1c0a74c7b1b8124aad4db1badcbce0efef2e0139 Forward the active subscription to the local lifecycle recorder.
    pub(super) fn observe_tasks(&self, phase: Phase, tasks: Option<&BTreeSet<Task>>) {
        self.record(phase, tasks, None)
    }

    // verus-boundary c5b01f398025f9730561683adfb18e3e44338b17efa1eb19e13ee1a4f7989bf6 Pass the socket worker result and measured lifetime to the recorder.
    pub(super) fn disconnected(&self, kind: DisconnectKind, duration: Duration) {
        self.record(Phase::Disconnected, None, Some((kind, duration.as_secs())))
    }

    // verus-boundary 9061aa3a9648c7465a6b673880812561c65970dc6baab96c406d6a0f87296fe2 Timestamp observed state transitions and write the local snapshot and history.
    fn record(
        &self,
        phase: Phase,
        tasks: Option<&BTreeSet<Task>>,
        disconnect: Option<(DisconnectKind, u64)>,
    ) {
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
                run.last_ready = Some(Observation { phase, at });
                run.last_failure = None;
                if let Some(previous) = &mut run.last_disconnect {
                    previous.recovered_at.get_or_insert(at);
                }
            }
            Phase::Disconnected
            | Phase::IdentityUnavailable
            | Phase::UpgradeFailed
            | Phase::SubscriptionFailed
            | Phase::ReadFailed
            | Phase::Superseded => {
                if let Some((kind, duration_secs)) = disconnect {
                    run.last_disconnect = Some(Disconnect {
                        at,
                        kind,
                        duration_secs,
                        recovered_at: None,
                    });
                }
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
        if monitor.append(&self.state, at, phase, disconnect).is_err() {
            eprintln!("Local lifecycle log unavailable");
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn rotate_at_utc_midnight_and_expire_after_a_gap() {
        assert!(!policy::expired_log(0, 0));
        assert!(!policy::expired_log(0, 1));
        assert!(policy::expired_log(0, 2));
        assert!(!policy::expired_log(u64::MAX, 0));
        let dir = env::temp_dir().join(session::session_id().unwrap());
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut config = Config {
            state: dir.clone(),
            ..Default::default()
        };
        config.start_diagnostics();
        let mut monitor = config.monitor.as_ref().unwrap().lock().unwrap();
        let file = |day| dir.join(format!("watch-{day}.jsonl"));
        fs::write(dir.join("watch-01.jsonl"), "keep").unwrap();
        symlink("watch-01.jsonl", file(0)).unwrap();
        for at in [86_400, 172_799, 172_800] {
            monitor.append(&dir, at, Phase::Starting, None).unwrap();
        }
        assert_eq!(fs::read_to_string(file(1)).unwrap().lines().count(), 2);
        assert!(file(2).is_file());
        monitor
            .append(&dir, 3 * 86_400, Phase::Connecting, None)
            .unwrap();
        assert!(!file(1).exists());
        assert!(file(2).is_file() && file(3).is_file());
        monitor
            .append(&dir, 8 * 86_400, Phase::Stopped, None)
            .unwrap();
        assert!(!file(2).exists() && !file(3).exists());
        assert!(file(8).is_file() && file(0).is_symlink());
        assert_eq!(
            fs::read_to_string(dir.join("watch-01.jsonl")).unwrap(),
            "keep"
        );
        drop(monitor);
        drop(config);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn log_failure_leaves_the_snapshot_and_journal_intact() {
        let dir = env::temp_dir().join(session::session_id().unwrap());
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut config = Config {
            state: dir.clone(),
            ..Default::default()
        };
        let journal = dir.join("events.json");
        fs::write(&journal, b"private").unwrap();
        let day = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 86_400;
        let logs = [day, day + 1].map(|n| dir.join(format!("watch-{n}.jsonl")));
        for log in &logs {
            symlink(&journal, log).unwrap();
        }
        config.start_diagnostics();
        config.observe(Phase::WebsocketReady);
        assert_eq!(report(&dir)["run"]["phase"], "websocket_ready");
        assert_eq!(fs::read(&journal).unwrap(), b"private");
        for log in &logs {
            fs::remove_file(log).unwrap();
        }
        config.observe(Phase::Stopped);
        let log = logs.iter().find(|p| p.exists()).unwrap();
        assert_eq!(fs::read_to_string(log).unwrap().lines().count(), 1);
        drop(config);
        fs::remove_dir_all(dir).unwrap();
    }
}
