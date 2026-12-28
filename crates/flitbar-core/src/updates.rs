//! Which release is newer, and which one someone wants.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::language::Language;

/// Everything Flitbar downloads comes from here.
pub const PROJECT: &str = "https://github.com/jx-grxf/flitbar";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    /// New things first. Also gets every stable version.
    Beta,
}

/// `1.2.3` or `1.2.3-beta.4`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    numbers: [u32; 3],
    beta: Option<u32>,
}

impl Version {
    pub fn is_beta(self) -> bool {
        self.beta.is_some()
    }

    /// The channel of someone who never chose one.
    pub fn channel(self) -> Channel {
        if self.is_beta() { Channel::Beta } else { Channel::Stable }
    }
}

impl FromStr for Version {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (numbers, beta) = match text.split_once("-beta.") {
            Some((numbers, beta)) => (numbers, Some(beta.parse().map_err(drop)?)),
            None => (text, None),
        };
        let numbers: Vec<u32> = numbers.split('.').map(str::parse).collect::<Result<_, _>>().map_err(drop)?;
        Ok(Self { numbers: numbers.try_into().map_err(drop)?, beta })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [major, minor, patch] = self.numbers;
        write!(f, "{major}.{minor}.{patch}")?;
        self.beta.map_or(Ok(()), |beta| write!(f, "-beta.{beta}"))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        // A version comes after all of its betas.
        let rank = |version: &Self| (version.numbers, version.beta.unwrap_or(u32::MAX));
        rank(self).cmp(&rank(other))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The address of the installer.
    pub installer: String,
    pub size: usize,
    pub sha256: String,
    /// What is new, as written on GitHub.
    pub notes: String,
}

/// What is known about updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Unknown,
    Checking,
    Newest,
    Ready(Release),
    /// So many percent are here.
    Loading(Release, usize),
    Failed(String),
}

#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
    browser_download_url: String,
}

/// The points of release notes as name and description. German ones are below `## Deutsch`.
pub fn highlights(notes: &str, language: Language) -> Vec<(String, String)> {
    let notes = notes.replace("\r\n", "\n");
    let (english, german) = notes.split_once("\n## Deutsch\n").unwrap_or((&notes, ""));
    let notes = if language == Language::German && !german.is_empty() { german } else { english };
    let plain = |text: &str| {
        let text = ["<kbd>", "</kbd>", "`", "**"].iter().fold(text.to_owned(), |text, mark| text.replace(mark, ""));
        text.trim_start_matches([':', '.', ',', ' ']).trim().to_owned()
    };
    let points = notes.lines().filter_map(|line| line.trim_start().strip_prefix("- "));
    let points = points.map(|point| match point.strip_prefix("**").and_then(|rest| rest.split_once("**")) {
        Some((name, about)) => (plain(name), plain(about)),
        None => (plain(point), String::new()),
    });
    points.take(20).collect()
}

/// The newest release for the channel that is newer than `current`, from the answer of GitHub.
pub fn newest(answer: &str, channel: Channel, current: Version) -> Result<Option<Release>, String> {
    let listed: Vec<Listed> = serde_json::from_str(answer).map_err(|_| "GitHub gave an answer Flitbar cannot read")?;
    let releases = listed.into_iter().filter(|release| !release.draft).filter_map(|release| {
        let version: Version = release.tag_name.strip_prefix('v')?.parse().ok()?;
        let beta = release.prerelease || version.is_beta();
        if version <= current || (beta && channel == Channel::Stable) {
            return None;
        }
        // One without an installer, or without a way to check it, is still being uploaded.
        let name = format!("flitbar-{version}-setup.exe");
        let asset = release.assets.into_iter().find(|asset| asset.name == name)?;
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_lowercase();
        let ours = asset.browser_download_url.starts_with(&format!("{PROJECT}/releases/download/"));
        (ours && sha256.len() == 64).then_some(Release {
            version,
            installer: asset.browser_download_url,
            size: asset.size,
            sha256,
            notes: release.body.unwrap_or_default(),
        })
    });
    Ok(releases.max_by_key(|release| release.version))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn versions_are_in_order() {
        let ordered = ["0.1.0-beta.1", "0.1.0-beta.2", "0.1.0-beta.10", "0.1.0", "0.1.1-beta.1", "0.2.0", "0.10.0"];
        assert!(ordered.windows(2).all(|pair| version(pair[0]) < version(pair[1])));
        assert!(ordered.iter().all(|text| version(text).to_string() == *text));
        assert!(["", "1.2", "1.2.3.4", "1.2.3-rc.1", "v1.2.3", "1.2.x"].iter().all(|t| t.parse::<Version>().is_err()));
    }

    fn answer(releases: &[(&str, bool)]) -> String {
        let digest = "A".repeat(64);
        let releases = releases.iter().map(|(name, draft)| {
            format!(
                r#"{{"tag_name":"v{name}","draft":{draft},"prerelease":{},"assets":[
                    {{"name":"flitbar-{name}-portable.zip","size":1,"digest":null,"browser_download_url":""}},
                    {{"name":"flitbar-{name}-setup.exe","size":9,"digest":"sha256:{digest}",
                      "browser_download_url":"{PROJECT}/releases/download/v{name}/flitbar-{name}-setup.exe"}}]}}"#,
                name.contains('-')
            )
        });
        format!("[{}]", releases.collect::<Vec<_>>().join(","))
    }

    #[test]
    fn everyone_gets_what_fits_their_channel() {
        let answer = answer(&[("0.3.0", true), ("0.2.0-beta.2", false), ("0.1.1", false), ("0.2.0-beta.1", false)]);
        let find = |channel, current| {
            newest(&answer, channel, version(current)).unwrap().map(|release| release.version.to_string())
        };
        assert_eq!(find(Channel::Stable, "0.1.0").as_deref(), Some("0.1.1"));
        assert_eq!(find(Channel::Beta, "0.1.0").as_deref(), Some("0.2.0-beta.2"));
        assert_eq!(find(Channel::Stable, "0.2.0-beta.1"), None);
        assert_eq!(find(Channel::Beta, "0.2.0"), None);
    }

    #[test]
    fn notes_become_short_points() {
        let notes = "Hello\r\n\r\n## New\r\n\r\n- **Preview**: <kbd>\u{2192}</kbd> shows `a`\r\n- Faster\r\n\r\n\
                     ## Deutsch\r\n\r\n- **Vorschau**: neu\r\n";
        let own = |name: &str, about: &str| (name.to_owned(), about.to_owned());
        assert_eq!(highlights(notes, Language::English), [own("Preview", "\u{2192} shows a"), own("Faster", "")]);
        assert_eq!(highlights(notes, Language::German), [own("Vorschau", "neu")]);
        assert_eq!(highlights("- **A**: b", Language::German), [own("A", "b")]);
        assert_eq!(highlights("", Language::German), []);
    }

    #[test]
    fn only_checked_files_from_the_project_count() {
        let good = answer(&[("0.2.0", false)]);
        let find = |answer: &str| newest(answer, Channel::Stable, version("0.1.0")).unwrap();
        assert_eq!(find(&good).unwrap().sha256, "a".repeat(64));
        assert_eq!(find(&good.replace("github.com/jx-grxf", "example.com/jx-grxf")), None);
        assert_eq!(find(&good.replace("sha256:", "md5:")), None);
        assert_eq!(find("[]"), None);
        assert!(newest("<html>", Channel::Stable, version("0.1.0")).is_err());
    }
}
