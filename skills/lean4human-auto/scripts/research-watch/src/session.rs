//! One foreground process owns the connection, run lock, and durable pending event.
use super::*;
use std::os::fd::{AsFd, AsRawFd, RawFd};

// verus-boundary c1b1bd814f65456f86f6a21df5b8e4510299315052338016def754e89c84ed7a Read operating system entropy and encode the wire UUID.
pub(super) fn session_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

// Wait on input, network, or a deadline without a timer thread or a file watcher.
// verus-boundary 504b33a0619126acc402c08b2868b94c202c3035ad1f775952ef2c43568fe9b6 Poll the control and network file descriptors against the system clock.
pub(super) fn input_ready(input: RawFd, network: RawFd, deadline: Instant) -> io::Result<bool> {
    let mut fds = [input, network].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    loop {
        let ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis();
        // SAFETY: the array is writable for exactly two pollfd records. A negative
        // network descriptor disables that entry while waiting to reconnect.
        let count = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms.min(i32::MAX as u128) as i32) };
        if count >= 0 {
            return Ok(fds[0].revents != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) struct Session<'a, I, O> {
    config: &'a Config,
    history: History,
    id: String,
    input: I,
    partial: Vec<u8>,
    output: O,
    ready: bool,
    updates: Option<updates::Updates>,
}

impl<'a, I: Read + AsRawFd, O: Write> Session<'a, I, O> {
    // verus-boundary 2e93c1727381eaa271327afd27efd1887e217c85940245e376fc439b819fab7e Open the session streams and replay a persisted event to the output.
    pub(super) fn new(
        config: &'a Config,
        history: History,
        input: I,
        mut output: O,
    ) -> Result<Self> {
        let id = session_id()?;
        let updates = if config.staging {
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
        if let Some(event) = &history.pending {
            emit(event, &mut output)?;
        }
        Ok(Self {
            config,
            history,
            id,
            input,
            output,
            ready: false,
            updates,
            partial: Vec::new(),
        })
    }

    // verus-boundary 5970956e0a3a3b1d1ba934097986894409afd3b2473da44252fb150b20a226d2 Write the one-time transport readiness frame.
    fn ready(&mut self, transport: &str) -> Result<()> {
        if !self.ready {
            emit(
                &serde_json::json!({"type":"ready","transport":transport}),
                &mut self.output,
            )?;
            self.ready = true;
        }
        self.config.observe(if transport == "http" {
            Phase::HttpReady
        } else {
            Phase::WebsocketReady
        });
        Ok(())
    }

    // Keep release checks independent of pending events and transport reconnects.
    // verus-boundary 1b7e51c76c06120527d4dfb0a4334419ebce73be9b0268d76ab6f978b2abceaa Service the release feed and forward the next timer to the poll loop.
    pub(super) fn deadline(
        &mut self,
        now: Instant,
        until: Instant,
        execute: &mut impl FnMut(&mut Command, Instant) -> io::Result<Output>,
    ) -> Result<Instant> {
        if let Some(updates) = &mut self.updates {
            updates.check(now, &mut self.output, execute)?;
            return Ok(until.min(updates.deadline()));
        }
        Ok(until)
    }

    // verus-boundary 43632383915677873e9d55c0faf39d0b876547c24346c67a82286db37ab1151b Persist the pending event before writing it to the output stream.
    fn deliver(&mut self, event: Candidate) -> Result<()> {
        self.history.pending = Some(event.clone());
        save(&self.config.state, &self.history)?;
        emit(&event, &mut self.output)
    }

    // verus-boundary f5c1fb1a4431de55fc7abedf91bc8119f8a89c0da3303a02195594a052d7b457 Serialize the live session into a WebSocket presence frame.
    fn presence(&self) -> Message {
        Message::text(
            serde_json::json!({
                "type":"presence",
                "session":self.id,
                "family":self.config.family.as_deref().unwrap_or("undisclosed"),
                "state": if self.history.pending.is_some() {"working"} else {"waiting"}
            })
            .to_string(),
        )
    }

    // Return true on a deliberate stop or when the controlling pipe closes.
    // verus-boundary f0893728a0e4a87ac7fbab28740a6d7a66b46491efc030df606e4d19c92284df Decode control lines from the pipe and forward them to the state and claim handlers.
    fn control(
        &mut self,
        execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<bool> {
        let mut bytes = [0; 512];
        let len = self.input.read(&mut bytes)?;
        for &byte in &bytes[..len] {
            if byte == b'\n' {
                let line = std::str::from_utf8(&self.partial)?.trim_end();
                if line == "stop" {
                    return Ok(true);
                }
                match line.split_once(' ') {
                    Some(("ack", event)) => {
                        acknowledge(&self.config.state, &mut self.history, event)?;
                        if self.history.pending.is_none() {
                            select_pending(self.config, &mut self.history)?;
                            if let Some(next) = &self.history.pending {
                                emit(next, &mut self.output)?;
                            }
                        }
                    }
                    Some(("claim", id)) if valid_id(id) => {
                        let status = claim::request(
                            self.config,
                            &mut self.history,
                            self.ready,
                            id,
                            execute,
                        )?;
                        emit(
                            &serde_json::json!({"type":"claim","request_id":id,"status":status}),
                            &mut self.output,
                        )?;
                    }
                    Some((verb @ ("recorded" | "reconciled"), id)) => {
                        claim::finish(self.config, &mut self.history, id, verb == "reconciled")?
                    }
                    _ => return Err("invalid control command".into()),
                }
                self.partial.clear();
            } else if self.partial.len() >= 512 {
                return Err("control line too long".into());
            } else {
                self.partial.push(byte);
            }
        }
        Ok(len == 0)
    }

    // A local persistence or control error is terminal. A transport failure
    // leaves the current event intact and lets the same session reconnect.
    // verus-boundary 351b489ab9a884b6272bc14f0db4eb467052888b453db36dfe702f476eb9fdd4 Exchange WebSocket frames and route socket and pipe events to the session handlers.
    pub(super) fn connected<S: Read + Write>(
        &mut self,
        mut socket: WebSocket<S>,
        fd: RawFd,
        execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<bool> {
        let mut last_review = Instant::now();
        let mut expires = last_review + IDLE_TIMEOUT;
        let mut papers = None;
        let mut public = None;
        let mut report = false;
        loop {
            let deadline = self.deadline(Instant::now(), expires, &mut updates::github_output)?;
            let mut review_due = false;
            let mut proof_due = false;
            match socket.read() {
                Ok(Message::Text(text)) => {
                    let Ok(Snapshot::Research {
                        papers: rows,
                        public: latest,
                        presence,
                    }) = serde_json::from_str(&text)
                    else {
                        return Ok(false);
                    };
                    expires = Instant::now() + IDLE_TIMEOUT;
                    let supported = presence == Some(1);
                    if supported && !report && socket.send(self.presence()).is_err() {
                        return Ok(false);
                    }
                    report = supported;
                    review_due = papers.as_ref() != Some(&rows);
                    papers = Some(rows);
                    public = Some(latest);
                    proof_due = true;
                }
                Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => {
                    if socket.flush().is_err() {
                        return Ok(false);
                    }
                    if papers.is_some() {
                        expires = Instant::now() + IDLE_TIMEOUT;
                    }
                }
                Err(tungstenite::Error::Io(err)) if err.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= expires {
                        return Ok(false);
                    }
                    if !input_ready(self.input.as_raw_fd(), fd, deadline)? {
                        continue;
                    }
                    let active = self.history.pending.is_some();
                    if self.control(execute)? {
                        let _ = socket.close(None);
                        return Ok(true);
                    }
                    if !policy::resume_after_control(active, self.history.pending.is_some()) {
                        continue;
                    }
                    if report && socket.send(self.presence()).is_err() {
                        return Ok(false);
                    }
                    // The latest snapshot may have changed while the agent was working.
                    review_due = true;
                    proof_due = true;
                }
                _ => return Ok(false),
            }
            let (Some(rows), Some(sources)) = (&papers, &public) else {
                continue;
            };
            if self.history.pending.is_some() {
                self.ready("websocket")?;
                continue;
            }
            let check = policy::recheck_review(review_due, last_review.elapsed() >= INTERVAL);
            if check {
                last_review = Instant::now();
            }
            if let Ok(Some(event)) = find_event(self.config, &self.history, |config, task| {
                sources.candidates(config, task, rows, check, proof_due, execute)
            }) {
                self.deliver(event)?;
                if report && socket.send(self.presence()).is_err() {
                    return Ok(false);
                }
            }
            self.ready("websocket")?;
        }
    }
}

// verus-boundary 6cd377e0680b8176c983989fc07aae087b86b59ef8c95b876393d52dbda96e84 Own the TLS socket and service standard streams during reconnect and HTTP fallback.
pub(super) fn run(config: &Config, history: History) -> Result<()> {
    // Read from the unbuffered descriptor. A buffered stdin can retain a complete
    // control line after the operating system reports the descriptor as empty.
    let mut session = Session::new(
        config,
        history,
        File::from(io::stdin().as_fd().try_clone_to_owned()?),
        io::stdout().lock(),
    )?;
    let host = if config.staging { STAGING } else { HOST };
    let mut fallback = Instant::now();
    let mut delay = Duration::from_secs(2);
    loop {
        let started = Instant::now();
        config.observe(Phase::Connecting);
        match connect(host) {
            Ok(socket) => {
                let MaybeTlsStream::Rustls(stream) = socket.get_ref() else {
                    unreachable!()
                };
                let tcp = stream.get_ref();
                let fd = tcp.as_raw_fd();
                tcp.set_nonblocking(true)?;
                if session.connected(socket, fd, &mut Command::output)? {
                    return Ok(());
                }
                if started.elapsed() >= IDLE_TIMEOUT {
                    delay = Duration::from_secs(2);
                }
            }
            Err(error) => eprintln!("Research connection unavailable: {error}"),
        }
        config.observe(Phase::Disconnected);
        if policy::may_fetch_fallback(
            config.staging,
            session.history.pending.is_some(),
            Instant::now() >= fallback,
        ) {
            fallback = Instant::now() + INTERVAL;
            if let Ok(Some(event)) = find_event(config, &session.history, |cfg, task| {
                task.fetch(cfg, &mut Command::output)
            }) {
                session.deliver(event)?;
            }
        }
        if !config.staging {
            session.ready("http")?;
        }
        eprintln!(
            "Research connection lost. Reconnecting in {} seconds.",
            delay.as_secs()
        );
        let retry = Instant::now() + delay;
        while Instant::now() < retry {
            let deadline = session.deadline(Instant::now(), retry, &mut updates::github_output)?;
            if input_ready(session.input.as_raw_fd(), -1, deadline)?
                && session.control(&mut Command::output)?
            {
                return Ok(());
            }
        }
        delay = (delay * 2).min(IDLE_TIMEOUT);
    }
}
