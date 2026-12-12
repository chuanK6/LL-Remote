use semver::Version;
use serde::Deserialize;
use std::{cmp::Ordering, time::Duration};

const RELEASE_API: &str = "https://api.github.com/repos/chuanK6/LL-Remote/releases/latest";
pub const RELEASE_PAGE: &str = "https://github.com/chuanK6/LL-Remote/releases/latest";

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

impl GithubRelease {
    fn newer_than(&self, current: &Version) -> Option<String> {
        if self.draft || self.prerelease {
            return None;
        }
        let tag = self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name);
        let latest = Version::parse(tag).ok()?;
        (latest.pre.is_empty() && latest.cmp_precedence(current) == Ordering::Greater)
            .then(|| latest.to_string())
    }
}

pub async fn check_for_update() -> Option<String> {
    match latest_release().await {
        Ok(release) => release.newer_than(&Version::parse(env!("CARGO_PKG_VERSION")).ok()?),
        Err(error) => {
            tracing::debug!(%error, "Could not check the latest GitHub release");
            None
        }
    }
}

async fn latest_release() -> reqwest::Result<GithubRelease> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .user_agent(concat!("LLRemote/", env!("CARGO_PKG_VERSION")))
        .build()?
        .get(RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_only_a_newer_stable_release() {
        let current = Version::parse("0.1.9").unwrap();
        let mut release = GithubRelease {
            tag_name: "v0.1.10".into(),
            prerelease: false,
            draft: false,
        };
        assert_eq!(release.newer_than(&current).as_deref(), Some("0.1.10"));
        release.draft = true;
        assert_eq!(release.newer_than(&current), None);
        release.draft = false;
        release.prerelease = true;
        assert_eq!(release.newer_than(&current), None);
        release.prerelease = false;
        for tag in ["v0.1.8", "v0.1.9", "v0.1.9+build.2", "v0.2.0-rc.1", "latest"] {
            release.tag_name = tag.into();
            assert_eq!(release.newer_than(&current), None, "{tag}");
        }
    }
}
