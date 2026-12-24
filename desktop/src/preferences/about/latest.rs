//! Whether there is a newer Ortak. Nothing is asked before the user wants to
//! know it, and Ortak downloads nothing by itself.
use crate::platform;
use huddlemux_core::{git, json, system};
use std::fmt;

/// The page of the project.
pub(super) const PROJECT: &str = "https://github.com/deadfellow34/huddlemux";
const NEWEST: &str = "https://api.github.com/repos/deadfellow34/huddlemux/releases/latest";
/// The answer also holds what is written about the release.
const MOST: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u64; 3]);
impl Version {
    /// The name of a release: "v0.9.4". Anything else is not one.
    fn read(tag: &str) -> Option<Self> {
        let mut parts = tag.strip_prefix('v')?.split('.');
        let mut next = || {
            let part = parts.next()?;
            let digits = part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse().ok())?
        };
        let version = Self([next()?, next()?, next()?]);
        parts.next().is_none().then_some(version)
    }
    /// Whether this Ortak is older.
    pub fn newer(self) -> bool {
        Self::read(concat!("v", env!("CARGO_PKG_VERSION"))).is_some_and(|own| own < self)
    }
    /// Where it can be downloaded. Only the number comes from the answer.
    pub fn page(self) -> String {
        format!("{PROJECT}/releases/tag/v{self}")
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}
/// Asks the project for its newest release. While its page is not open to
/// everyone, the login that Git has on this computer is good enough.
pub(super) fn ask() -> Result<Version, String> {
    let page = platform::fetch(NEWEST, MOST).ok();
    let told = page.and_then(|page| released(&page));
    told.or_else(tagged).ok_or_else(|| {
        "Son sürüm öğrenilemedi. Bağlantını kontrol et ya da Sürümler sayfasına bak.".into()
    })
}
fn released(page: &[u8]) -> Option<Version> {
    Version::read(json::parse(page)?["tag_name"].text())
}
fn tagged() -> Option<Version> {
    let tags = git::write::tags(PROJECT, &system::own().ok()?).ok()?;
    newest(&tags)
}
fn newest(tags: &[String]) -> Option<Version> {
    tags.iter().filter_map(|tag| Version::read(tag)).max()
}
#[cfg(any(test, feature = "visual-test"))]
impl Version {
    pub(crate) fn sample(major: u64) -> Self {
        Self([major, 0, 0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_of_a_release_is_a_version() {
        let read = |tag| Version::read(tag).map(|v| v.to_string());
        assert_eq!(read("v0.9.4").as_deref(), Some("0.9.4"));
        assert_eq!(read("v12.0.103").as_deref(), Some("12.0.103"));
        for tag in [
            "",
            "v",
            "0.9.4",
            "v0.9",
            "v0.9.4.1",
            "v0.9.4-rc1",
            "v0.+9.4",
            "v0..4",
            "v0.9.x",
            "v99999999999999999999.0.0",
        ] {
            assert_eq!(read(tag), None, "{tag}");
        }
    }
    #[test]
    fn versions_are_compared_by_their_numbers() {
        let tags = ["v0.9.9", "deneme", "v0.10.1", "v0.10.0-rc1", "v0.2.30"];
        let tags = tags.map(str::to_owned);
        let newest = newest(&tags).unwrap();
        assert_eq!(newest.to_string(), "0.10.1");
        let page = "https://github.com/deadfellow34/huddlemux/releases/tag/v0.10.1";
        assert_eq!(newest.page(), page);
        assert!(crate::platform::web_address(&newest.page()));
        // This very Ortak is not newer than itself.
        let own = Version::read(concat!("v", env!("CARGO_PKG_VERSION"))).unwrap();
        assert!(!own.newer() && !Version::sample(0).newer() && Version::sample(99).newer());
        assert_eq!(super::newest(&[]), None);
    }
    #[test]
    fn an_answer_gives_a_number_and_nothing_else() {
        let page = br#"{"tag_name":"v0.9.4","html_url":"https://example.test/x"}"#;
        assert_eq!(released(page).unwrap().to_string(), "0.9.4");
        // What GitHub says about a project that is not public, and nonsense.
        for page in [
            &br#"{"message":"Not Found","status":"404"}"#[..],
            b"<html>",
            b"",
        ] {
            assert_eq!(released(page), None);
        }
    }
}
