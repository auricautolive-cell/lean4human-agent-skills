//! Hourly release notices share the session's output, never its task state.
use super::*;

const HOUR: Duration = Duration::from_secs(3600);
type Version = [u64; 3];

// verus-boundary c8177a0dd07d3739154e5c9bf09dcc0947ff0531147bc69118360fe6e2df2849 Decode a GitHub release tag or package version into three decimal fields.
fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.');
    let mut result = [0; 3];
    for number in &mut result {
        let part = parts.next()?;
        if !policy::valid_version_part(
            part.len(),
            part.bytes().all(|b| b.is_ascii_digit()),
            part.starts_with('0'),
        ) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

pub(super) struct Updates {
    next: Instant,
    repo: String,
    skills: Version,
    watcher: Version,
}

impl Updates {
    // verus-boundary f764a9ec3e209dc3dfff9122d2b899f67acbb30a11c9b3655eef3c6418cd13ce Decode the GitHub repository and package versions and arm the first release timer.
    pub(super) fn new(now: Instant, skills_version: &str, repo: &str) -> Result<Self> {
        let (owner, name) = repo.split_once('/').ok_or("expected GitHub OWNER/REPO")?;
        if !policy::valid_release_repo(
            valid_id(owner),
            matches!(name, "" | "." | ".."),
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)),
        ) {
            return Err("invalid GitHub OWNER/REPO".into());
        }
        Ok(Self {
            next: now + HOUR,
            repo: repo.to_owned(),
            skills: version(skills_version).ok_or("expected skills version MAJOR.MINOR.PATCH")?,
            watcher: version(env!("CARGO_PKG_VERSION")).ok_or("invalid watcher version")?,
        })
    }

    // verus-boundary 06d2769d876e146fa5e8a22771208a25cabe8c1d5c0eadffbb85b75352379ae2 Forward the release timer to the session polling loop.
    pub(super) fn deadline(&self) -> Instant {
        self.next
    }

    // verus-boundary 60f296e9dd5f0ce88ff6abb418b85d75b17d83689fe637a9381ba7078b466883 Query GitHub releases and flush update notices to the controlling stream.
    pub(super) fn check(
        &mut self,
        now: Instant,
        out: &mut impl Write,
        execute: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<()> {
        if now < self.next {
            return Ok(());
        }
        self.next = now + HOUR;
        // Both tag families use the same feed. GitHub's latest endpoint excludes watcher releases.
        let url = format!(
            "https://api.github.com/repos/{}/releases?per_page=100",
            self.repo
        );
        let Ok(Value::Array(releases)) = read_json(
            Command::new("curl").args([
                "--disable",
                "--fail",
                "--silent",
                "--max-time",
                "5",
                "--proto",
                "=https",
                &url,
            ]),
            "GitHub releases",
            execute,
        ) else {
            return Ok(());
        };
        for (prefix, component, action, seen) in [
            ("v", "skills", "reload_skills", &mut self.skills),
            (
                "research-watch-v",
                "research-watch",
                "upgrade_watcher",
                &mut self.watcher,
            ),
        ] {
            let latest = releases
                .iter()
                .filter(|r| policy::eligible_release(r["draft"] == false, r["prerelease"] == false))
                .filter_map(|r| version(r["tag_name"].as_str()?.strip_prefix(prefix)?))
                .max();
            if let Some(new) = latest.filter(|v| policy::newer_release(*v, *seen)) {
                let [major, minor, patch] = new;
                let number = format!("{major}.{minor}.{patch}");
                let notice = serde_json::json!({
                    "type": "update", "component": component, "version": number, "action": action,
                    "url": format!("https://github.com/{}/releases/tag/{prefix}{number}", self.repo),
                });
                writeln!(out, "{notice}")?;
                out.flush()?;
                *seen = new;
            }
        }
        Ok(())
    }
}
