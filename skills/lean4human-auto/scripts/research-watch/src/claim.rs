//! A public candidate is a hint. Only a coordinator command can write to the review service.
use super::*;
use std::os::unix::fs::PermissionsExt;

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Claim {
    request_id: String,
    subject: String,
    service: String,
    pub(super) event_id: Option<String>,
    response: Option<Value>,
}

fn disclosure(path: &Path) -> Result<()> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 {
        return Err("expected a private claim.json".into());
    }
    let body: Value = serde_json::from_reader(file)?;
    let disclosure = &body["agentDisclosure"];
    let agents = disclosure["agents"].as_array().ok_or("missing agents")?;
    if !body.as_object().is_some_and(|o| o.len() == 1)
        || !disclosure.as_object().is_some_and(|o| o.len() == 1)
        || !(1..=32).contains(&agents.len())
        || !agents.iter().all(|a| {
            a.as_object().is_some_and(|o| o.len() == 3)
                && [("tool", 32), ("model", 64), ("role", 80)]
                    .iter()
                    .all(|(key, limit)| {
                        a[*key]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= *limit)
                    })
                && !a["model"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .eq_ignore_ascii_case("unknown")
        })
    {
        return Err("invalid agent disclosure".into());
    }
    Ok(())
}

fn outcome(response: &Value) -> &'static str {
    match response.get("paper") {
        Some(Value::Null) if response.get("assignmentId").is_none() => "empty",
        Some(paper)
            if paper["id"].as_str().is_some_and(valid_id)
                && response["assignmentId"].as_str().is_some_and(valid_id) =>
        {
            "assigned"
        }
        _ => "uncertain",
    }
}

pub(super) fn request(
    config: &Config,
    history: &mut History,
    ready: bool,
    id: &str,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<&'static str> {
    if !valid_id(id)
        || !policy::may_claim(
            ready,
            config.session
                && !config.staging
                && config.service.is_some()
                && config.tasks.contains(&Task::Review),
            history.claim.is_some(),
            history.seen.contains(&format!("claim:{id}")),
        )
    {
        return Ok("blocked");
    }
    let path = config.state.join("claim.json");
    if disclosure(&path).is_err() {
        eprintln!("Review blocked: check claim.json permissions and disclosure");
        return Ok("blocked");
    }
    match personal_activity(config, execute) {
        Ok(rows) if !rows.iter().any(|paper| paper.assignment.is_some()) => (),
        Ok(_) => {
            eprintln!("Review blocked: resume the existing assignment");
            return Ok("blocked");
        }
        Err(error) => {
            eprintln!("Review blocked: personal activity unavailable: {error}");
            return Ok("blocked");
        }
    }
    let mut cmd = personal_request(config, "api/v1/papers/review-task", "POST")?;
    let mut data = std::ffi::OsString::from("@");
    data.push(path);
    cmd.args(["--header", "Content-Type: application/json", "--data"])
        .arg(data);
    // Persist before handing off the write. An interrupted POST has an unknown outcome.
    history.claim = Some(Claim {
        request_id: id.to_owned(),
        subject: config.subject.clone().ok_or("missing subject")?,
        service: config.service.clone().ok_or("missing service")?,
        event_id: history
            .pending
            .as_ref()
            .filter(|p| p.task == Task::Review)
            .map(|p| p.event_id.clone()),
        response: None,
    });
    save(&config.state, history)?;
    match read_json(&mut cmd, "personal review claim", execute) {
        Ok(response) => {
            let status = outcome(&response);
            history.claim.as_mut().unwrap().response = Some(response);
            save(&config.state, history)?;
            Ok(status)
        }
        Err(error) => {
            eprintln!("Uncertain review claim: {error}");
            Ok("uncertain")
        }
    }
}

pub(super) fn finish(
    config: &Config,
    history: &mut History,
    id: &str,
    reconciled: bool,
) -> Result<()> {
    let claim = history.claim.as_ref().ok_or("no pending claim")?;
    let uncertain = claim
        .response
        .as_ref()
        .is_none_or(|r| outcome(r) == "uncertain");
    if id != claim.request_id
        || Some(&claim.subject) != config.subject.as_ref()
        || Some(&claim.service) != config.service.as_ref()
        || !config.tasks.contains(&Task::Review)
        || uncertain != reconciled
    {
        return Err("claim ID, account or resolution does not match the pending claim".into());
    }
    history.seen.insert(format!("claim:{id}"));
    history.claim = None;
    save(&config.state, history)
}
