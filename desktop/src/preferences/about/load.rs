//! Brings the setup of one release. It is used only when GitHub's own answer, the list of the
//! release and the bytes that came all name the same hash.
use super::{
    latest::Version,
    release::{self, Digest, SUMS, SUMS_MOST},
};
use huddlemux_core::digest::sha256;

/// Where a file of a release may come from: GitHub, and the two stores it leads to.
const HOSTS: [&str; 4] = [
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const API: &str = "https://api.github.com/repos/deadfellow34/huddlemux/releases/tags";
const HOPS: usize = 4;
const PAGE_MOST: u64 = 1024 * 1024;

pub(super) const STOPPED: &str = "Durduruldu.";
const ELSEWHERE: &str = "İndirme beklenmeyen bir adrese yönlendirildi. Hiçbir şey kurulmadı.";
const LARGER: &str = "İnen dosya yayımlanandan büyük. Hiçbir şey kurulmadı.";
const DIFFERS: &str = "İnen dosya yayımlanan SHA-256 özetiyle eşleşmiyor. Hiçbir şey kurulmadı.";

/// How a request ended.
#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) enum Heard {
    Whole,
    /// The file is somewhere else.
    Moved(String),
}
/// One request: the address, and who gets the bytes and says whether to go on.
pub(super) type Get<'a> =
    dyn FnMut(&str, &mut dyn FnMut(&[u8]) -> bool) -> Result<Heard, String> + 'a;

/// Encrypted, on a host that is known, and with no sign that another reader could take in
/// another way.
pub(super) fn known(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    HOSTS.contains(&host) && rest.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
}
/// Reads so many bytes at most, wherever GitHub leads to. `on` hears how many there are and
/// says whether to go on.
fn read(
    get: &mut Get<'_>,
    url: &str,
    most: u64,
    on: &mut dyn FnMut(u64) -> bool,
) -> Result<Vec<u8>, String> {
    let mut url = url.to_owned();
    for _ in 0..=HOPS {
        if !known(&url) {
            return Err(ELSEWHERE.into());
        }
        let (mut bytes, mut wrong) = (Vec::new(), None);
        let heard = get(&url, &mut |more| {
            if bytes.len() as u64 + more.len() as u64 > most {
                wrong = Some(LARGER);
                return false;
            }
            bytes.extend_from_slice(more);
            if !on(bytes.len() as u64) {
                wrong = Some(STOPPED);
            }
            wrong.is_none()
        });
        if let Some(wrong) = wrong {
            return Err(wrong.into());
        }
        match heard? {
            Heard::Whole => return Ok(bytes),
            Heard::Moved(next) => url = next,
        }
    }
    Err(ELSEWHERE.into())
}
/// The bytes of the setup and their hash. `on` hears how much of it is there, and of how much.
pub(super) fn setup(
    get: &mut Get<'_>,
    version: Version,
    on: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<(Vec<u8>, Digest), String> {
    let name = release::setup_name(version);
    let place = |file: &str| format!("{}/releases/download/v{version}/{file}", super::PROJECT);
    let page = read(get, &format!("{API}/v{version}"), PAGE_MOST, &mut |_| {
        on(0, 0)
    })?;
    let files = release::files(&page, version)?;
    let size = files.setup.size;
    let sums = read(get, &place(SUMS), SUMS_MOST, &mut |_| on(0, size))?;
    let listed = release::sum_of(&sums, &name)?;
    if sha256(&sums) != files.sums.digest || listed != files.setup.digest {
        return Err(DIFFERS.into());
    }
    let bytes = read(get, &place(&name), size, &mut |got| on(got, size))?;
    if bytes.len() as u64 != size || sha256(&bytes) != listed {
        return Err(DIFFERS.into());
    }
    Ok((bytes, listed))
}

/// Asks the network. A redirect is told and not followed: `read` looks at the address first.
#[cfg(windows)]
pub(super) fn net(url: &str, receive: &mut dyn FnMut(&[u8]) -> bool) -> Result<Heard, String> {
    use std::time::Duration;
    const LOST: &str = "GitHub’a ulaşılamadı. Bağlantını kontrol edip yeniden dene.";
    const SILENCE: Duration = Duration::from_secs(20);
    // Whoever stops it does not wait for the next byte.
    const LOOK: Duration = Duration::from_millis(60);
    let lost = |_| LOST.to_owned();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(SILENCE)
            .read_timeout(SILENCE)
            .build()
            .map_err(lost)?;
        let mut asked = Box::pin(client.get(url).header("User-Agent", "huddlemux").send());
        let mut answer = loop {
            if !receive(&[]) {
                return Err(STOPPED.into());
            }
            if let Ok(answer) = tokio::time::timeout(LOOK, &mut asked).await {
                break answer.map_err(lost)?;
            }
        };
        let status = answer.status();
        if status.is_redirection() {
            let next = answer.headers().get("location");
            let next = next.and_then(|next| next.to_str().ok());
            return next
                .map(|next| Heard::Moved(next.to_owned()))
                .ok_or_else(|| ELSEWHERE.into());
        }
        if !status.is_success() {
            return Err(huddlemux_core::http::status_message(status.as_u16()));
        }
        loop {
            let mut next = Box::pin(answer.chunk());
            let bytes = loop {
                if !receive(&[]) {
                    return Err(STOPPED.into());
                }
                if let Ok(bytes) = tokio::time::timeout(LOOK, &mut next).await {
                    break bytes.map_err(lost)?;
                }
            };
            match bytes {
                Some(bytes) if receive(&bytes) => {}
                Some(_) => return Err(STOPPED.into()),
                None => return Ok(Heard::Whole),
            }
        }
    })
}
/// Elsewhere the page of the release is opened instead.
#[cfg(not(windows))]
pub(super) fn net(_: &str, _: &mut dyn FnMut(&[u8]) -> bool) -> Result<Heard, String> {
    Err("Bu bilgisayarda Sürümler sayfasından indir.".into())
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod tests;
