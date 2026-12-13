//! Hourly release notices share the session's output, never its task state.
use super::*;

const HOUR: Duration = Duration::from_secs(3600);
type Version = [u64; 3];

fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.');
    let mut result = [0; 3];
    for number in &mut result {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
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
    pub(super) fn new(now: Instant, skills_version: &str, repo: &str) -> Result<Self> {
        let (owner, name) = repo.split_once('/').ok_or("expected GitHub OWNER/REPO")?;
        if !valid_id(owner)
            || matches!(name, "" | "." | "..")
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        {
            return Err("invalid GitHub OWNER/REPO".into());
        }
        Ok(Self {
            next: now + HOUR,
            repo: repo.to_owned(),
            skills: version(skills_version).ok_or("expected skills version MAJOR.MINOR.PATCH")?,
            watcher: version(env!("CARGO_PKG_VERSION")).ok_or("invalid watcher version")?,
        })
    }

    pub(super) fn deadline(&self) -> Instant {
        self.next
    }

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
                .filter(|r| r["draft"] == false && r["prerelease"] == false)
                .filter_map(|r| version(r["tag_name"].as_str()?.strip_prefix(prefix)?))
                .max();
            if let Some(new) = latest.filter(|v| *v > *seen) {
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
