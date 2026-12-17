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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Summary {
    outcome: Outcome,
    round: Option<String>,
    resolution: Resolution,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Empty,
    Assigned,
    Uncertain,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Resolution {
    Pending,
    Recorded,
    Reconciled,
}

// verus-boundary f5d78e10ff3bcec958daff805c28db02db6763ec12c7f8737fa779717d2dde91 Decode only the formal result and returned round from the private receipt.
fn summary(claim: &Claim, resolution: Resolution) -> Summary {
    let response = claim.response.as_ref().unwrap_or(&Value::Null);
    let (outcome, round) = match outcome(response) {
        "assigned" => (
            Outcome::Assigned,
            response["paper"]["id"].as_str().map(str::to_owned),
        ),
        "empty" => (Outcome::Empty, None),
        _ => (Outcome::Uncertain, None),
    };
    Summary {
        outcome,
        round,
        resolution,
    }
}

// verus-boundary fd9563a412962267a69b6c1c29e0f286f1fb21cbb33986e2ed94827fdcacc228 Read the pending or most recently closed claim from this coordinator's local journal.
pub(super) fn report(history: &History) -> Option<Summary> {
    let mut item = match &history.claim {
        Some(claim) => summary(claim, Resolution::Pending),
        None => history.last_claim.clone()?,
    };
    item.round = item
        .round
        .filter(|r| valid_id(r) && item.outcome == Outcome::Assigned);
    Some(item)
}

// verus-boundary ad6c53f5d30fbe46e6052ae2487ce259a751321b40e726c0f11370a2277263ed Read the private claim file and decode its agent disclosure schema.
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

// verus-boundary 66dee15ba8683b11dc7229749e299196562f177d8b5a780716d33c4feac300fb Decode JSON response fields and map the verified outcome to the coordinator protocol.
fn outcome(response: &Value) -> &'static str {
    match policy::claim_outcome(
        response.get("paper") == Some(&Value::Null),
        response.get("assignmentId").is_none(),
        response["paper"]["id"].as_str().is_some_and(valid_id),
        response["assignmentId"].as_str().is_some_and(valid_id),
    ) {
        policy::ClaimOutcome::Empty => "empty",
        policy::ClaimOutcome::Assigned => "assigned",
        policy::ClaimOutcome::Uncertain => "uncertain",
    }
}

// verus-boundary a0bb75ec6b631d5851a8e9b2737f65173088f35d85aacf29790b9b5f3e60a343 Persist the pending claim before invoking the personal review service and recording its response.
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

// verus-boundary 168b848fd8c8553c6ce4318942a00560e98ab7bb5da7bb0ac05f557f11081e62 Validate the resolution against the persisted claim and commit its receipt to disk.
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
    if !policy::may_finish_claim(
        id == claim.request_id,
        Some(&claim.subject) == config.subject.as_ref(),
        Some(&claim.service) == config.service.as_ref(),
        config.tasks.contains(&Task::Review),
        uncertain,
        reconciled,
    ) {
        return Err("claim ID, account or resolution does not match the pending claim".into());
    }
    save_resolution(
        config,
        history,
        if reconciled {
            Resolution::Reconciled
        } else {
            Resolution::Recorded
        },
    )
}

// verus-boundary bce7508ea5898f7daa91b03785e327bc26ca9d569fb3aaabff656e2d96251eb8 Verify the account and read all pages of its live assignments before releasing a known claim.
pub(super) fn release(
    config: &Config,
    history: &mut History,
    id: &str,
    execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<()> {
    let claim = history.claim.as_ref().ok_or("no pending claim")?;
    if claim.request_id != id
        || Some(&claim.subject) != config.subject.as_ref()
        || Some(&claim.service) != config.service.as_ref()
        || !claim
            .response
            .as_ref()
            .is_some_and(|response| outcome(response) == "assigned")
    {
        return Err("no matching assigned claim".into());
    }
    if personal_activity(config, execute)?
        .iter()
        .any(|paper| paper.assignment.is_some())
    {
        return Err("account still has an active review assignment".into());
    }
    save_resolution(config, history, Resolution::Reconciled)
}

// verus-boundary da4690151c6eb68d124191564720a9ba60082e751293da2b2bf214a37eab21f2 Persist the claim resolution and restore the in-memory claim on a failed journal save.
fn save_resolution(config: &Config, history: &mut History, resolution: Resolution) -> Result<()> {
    let claim = history.claim.take().ok_or("no pending claim")?;
    let seen = format!("claim:{}", claim.request_id);
    let inserted = history.seen.insert(seen.clone());
    let previous = history.last_claim.replace(summary(&claim, resolution));
    if let Err(error) = save(&config.state, history) {
        history.claim = Some(claim);
        history.last_claim = previous;
        if inserted {
            history.seen.remove(&seen);
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_explicit_empty_or_complete_claims_are_certain() {
        assert_eq!(outcome(&json!({"paper": null})), "empty");
        assert_eq!(
            outcome(&json!({"paper": {"id": "p"}, "assignmentId": "a"})),
            "assigned"
        );
        for response in [
            json!({}),
            json!({"paper": null, "assignmentId": null}),
            json!({"paper": {"id": "p"}}),
            json!({"paper": {"id": "p"}, "assignmentId": "a/b"}),
        ] {
            assert_eq!(outcome(&response), "uncertain");
        }
    }
}
