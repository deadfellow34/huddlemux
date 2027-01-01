//! What GitHub says about the files of one release. Only two of them are known here, by names
//! that this program makes itself. No address and no other name is taken from the answer.
use super::latest::Version;
use huddlemux_core::json;

/// The setup has both programs in it and is about 40 MB today.
pub(super) const MOST: u64 = 200 * 1024 * 1024;
pub(super) const SUMS: &str = "SHA256SUMS";
pub(super) const SUMS_MOST: u64 = 64 * 1024;
const ODD: &str = "Bu sürümün kurulum dosyası GitHub’da doğrulanamadı. Sürümler sayfasına bak.";

pub(super) type Digest = [u8; 32];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct File {
    pub size: u64,
    pub digest: Digest,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Files {
    pub setup: File,
    pub sums: File,
}
pub(super) fn setup_name(version: Version) -> String {
    format!("Huddlemux-Setup-{version}-x64.exe")
}
/// The two files of exactly this version. Each must be there once, whole and with its hash.
pub(super) fn files(page: &[u8], version: Version) -> Result<Files, String> {
    let read = || {
        let release = json::parse(page)?;
        let whole = !release["draft"].yes() && !release["prerelease"].yes();
        if !whole || release["tag_name"].text() != format!("v{version}") {
            return None;
        }
        let one = |name: &str, most| {
            let all = release["assets"].items().iter();
            let mut all = all.filter(|asset| asset["name"].text() == name);
            let (asset, more) = (all.next()?, all.next());
            let size = asset["size"].number::<u64>()?;
            let digest = digest(asset["digest"].text().strip_prefix("sha256:")?)?;
            let good = more.is_none() && asset["state"].text() == "uploaded";
            (good && (1..=most).contains(&size)).then_some(File { size, digest })
        };
        Some(Files {
            setup: one(&setup_name(version), MOST)?,
            sums: one(SUMS, SUMS_MOST)?,
        })
    };
    read().ok_or_else(|| ODD.into())
}
/// The hash that the list of the release has for a file. A list that names it twice says nothing.
pub(super) fn sum_of(sums: &[u8], name: &str) -> Result<Digest, String> {
    let read = || {
        let mut all = std::str::from_utf8(sums).ok()?.lines().filter_map(|line| {
            let (sum, file) = line.trim_end().split_once(' ')?;
            // Two spaces, or one and a star for a file that was read as bytes.
            let file = file.strip_prefix([' ', '*'])?;
            (file == name).then_some(sum)
        });
        let sum = digest(all.next()?)?;
        all.next().is_none().then_some(sum)
    };
    read().ok_or_else(|| ODD.into())
}
fn digest(hex: &str) -> Option<Digest> {
    let digit = |b: u8| char::from(b).to_digit(16);
    let mut out = [0; 32];
    if hex.len() != 64 {
        return None;
    }
    let (pairs, _) = hex.as_bytes().as_chunks::<2>();
    for (byte, &[high, low]) in out.iter_mut().zip(pairs) {
        *byte = (digit(high)? * 16 + digit(low)?) as u8;
    }
    Some(out)
}
