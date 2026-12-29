//! What somebody between here and GitHub, or somebody who can change one of its files, could try.
use super::*;
use huddlemux_core::digest::hex;

const V: &str = "99.0.0";
const STORE: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sig=a%2Fb";

/// What each address answers: the bytes, or where else they are.
struct Net(Vec<(String, Result<Vec<u8>, String>)>);
impl Net {
    fn get(&self, url: &str, receive: &mut dyn FnMut(&[u8]) -> bool) -> Result<Heard, String> {
        let (_, answer) = self
            .0
            .iter()
            .find(|row| row.0 == url)
            .ok_or_else(|| format!("nobody knows {url}"))?;
        match answer {
            Err(next) => Ok(Heard::Moved(next.clone())),
            Ok(bytes) => {
                for part in bytes.chunks(3) {
                    if !receive(part) {
                        return Err(STOPPED.into());
                    }
                }
                Ok(Heard::Whole)
            }
        }
    }
    fn put(&mut self, url: &str, answer: Result<Vec<u8>, String>) {
        self.0.retain(|row| row.0 != url);
        self.0.push((url.into(), answer))
    }
    fn load(&self) -> Result<(Vec<u8>, Digest), String> {
        let mut get = |url: &str, receive: &mut dyn FnMut(&[u8]) -> bool| self.get(url, receive);
        setup(&mut get, Version::sample(99), &mut |_, _| true)
    }
}
fn page(setup: &[u8], sums: &[u8]) -> Vec<u8> {
    let asset = |name: &str, bytes: &[u8]| {
        format!(
            r#"{{"name":"{name}","state":"uploaded","size":{},"digest":"sha256:{}","browser_download_url":"https://boese.example/{name}"}}"#,
            bytes.len(),
            hex(&sha256(bytes))
        )
    };
    let setup = asset(&format!("Huddlemux-Setup-{V}-x64.exe"), setup);
    let sums = asset(SUMS, sums);
    format!(r#"{{"tag_name":"v{V}","assets":[{setup},{sums}]}}"#).into_bytes()
}
fn list(setup: &[u8]) -> Vec<u8> {
    let other = hex(&sha256(b"other"));
    let sum = hex(&sha256(setup));
    format!("{other}  huddlemux.exe\n{sum}  Huddlemux-Setup-{V}-x64.exe\n").into_bytes()
}
fn api() -> String {
    format!("{API}/v{V}")
}
fn place(file: &str) -> String {
    format!("https://github.com/deadfellow34/huddlemux/releases/download/v{V}/{file}")
}
fn exe() -> String {
    place(&format!("Huddlemux-Setup-{V}-x64.exe"))
}
/// A release as it should be. The setup comes from the store of GitHub.
fn good() -> Net {
    let setup = b"MZ the setup".to_vec();
    let sums = list(&setup);
    Net(vec![
        (api(), Ok(page(&setup, &sums))),
        (place(SUMS), Ok(sums)),
        (exe(), Err(STORE.into())),
        (STORE.into(), Ok(setup)),
    ])
}

#[test]
fn the_setup_of_exactly_this_release_comes_whole() {
    let (bytes, digest) = good().load().unwrap();
    assert_eq!(bytes, b"MZ the setup");
    assert_eq!(digest, sha256(b"MZ the setup"));
    let mut told = Vec::new();
    let net = good();
    let mut get = |url: &str, receive: &mut dyn FnMut(&[u8]) -> bool| net.get(url, receive);
    setup(&mut get, Version::sample(99), &mut |got, of| {
        told.push((got, of));
        true
    })
    .unwrap();
    assert_eq!(told.last(), Some(&(12, 12)));
}
#[test]
fn nobody_leads_it_to_another_place() {
    for elsewhere in [
        "https://boese.example/setup.exe",
        "http://github.com/deadfellow34/huddlemux/setup.exe",
        "http://release-assets.githubusercontent.com/a",
        "https://github.com.boese.example/a",
        "https://github.com@boese.example/a",
        "https://github.com:444/a",
        "https://user:word@github.com/a",
        "https://github.com\\@boese.example/a",
        "https://GITHUB.com/a",
        "https://raw.githubusercontent.com/a/b/setup.exe",
        "//boese.example/a",
        "/setup.exe",
        "file:///C:/setup.exe",
        "https://github.com/a b",
        "https://github.com/a\r\nHost: boese.example",
        "",
    ] {
        assert!(!known(elsewhere), "{elsewhere}");
        let mut net = good();
        net.put(&exe(), Err(elsewhere.into()));
        net.put(elsewhere, Ok(b"MZ the setup".to_vec()));
        assert_eq!(net.load().unwrap_err(), ELSEWHERE, "{elsewhere}");
    }
    // A circle ends.
    let mut net = good();
    net.put(&exe(), Err(exe()));
    assert_eq!(net.load().unwrap_err(), ELSEWHERE);
}
#[test]
fn other_bytes_are_refused_wherever_they_were_changed() {
    let evil = b"MZ evil word".to_vec();
    // Only the file.
    let mut net = good();
    net.put(STORE, Ok(evil.clone()));
    assert_eq!(net.load().unwrap_err(), DIFFERS);
    // The file and the list of the release, but not what GitHub knows of both.
    net.put(&place(SUMS), Ok(list(&evil)));
    assert_eq!(net.load().unwrap_err(), DIFFERS);
    // The file and GitHub's answer, but not the list.
    let mut net = good();
    let sums = list(b"MZ the setup");
    net.put(STORE, Ok(evil.clone()));
    net.put(&api(), Ok(page(&evil, &sums)));
    assert_eq!(net.load().unwrap_err(), DIFFERS);
    // It ends too early, or goes on.
    for wrong in [&b"MZ the"[..], b""] {
        let mut net = good();
        net.put(STORE, Ok(wrong.to_vec()));
        assert_eq!(net.load().unwrap_err(), DIFFERS);
    }
    let mut net = good();
    net.put(STORE, Ok(b"MZ the setup and much more".to_vec()));
    assert_eq!(net.load().unwrap_err(), LARGER);
}
#[test]
fn a_release_that_is_not_whole_gives_nothing() {
    let (setup, sums) = (b"MZ the setup".to_vec(), list(b"MZ the setup"));
    let whole = String::from_utf8(page(&setup, &sums)).unwrap();
    let hash = hex(&sha256(&setup));
    for (from, to) in [
        // Another release than the one that was asked for, also an older one.
        ("\"v99.0.0\"", "\"v98.0.0\""),
        ("{\"tag_name\"", "{\"draft\":true,\"tag_name\""),
        ("{\"tag_name\"", "{\"prerelease\":true,\"tag_name\""),
        ("Setup-99.0.0", "Setup-98.0.0"),
        ("\"uploaded\"", "\"starter\""),
        ("\"size\":12,", "\"size\":0,"),
        ("\"size\":12,", "\"size\":999999999999,"),
        ("\"size\":12,", "\"size\":-1,"),
        ("sha256:", "md5:"),
        (hash.as_str(), "abc"),
        ("SHA256SUMS", "SHA256SUM"),
    ] {
        assert!(whole.contains(from), "{from}");
        let mut net = good();
        net.put(&api(), Ok(whole.replacen(from, to, 1).into_bytes()));
        assert!(net.load().is_err(), "{to}");
    }
    // The same name twice, in the answer and in the list.
    let mut net = good();
    let twice = whole.replacen(
        "\"assets\":[",
        &format!("\"assets\":[{{\"name\":\"{SUMS}\"}},"),
        1,
    );
    net.put(&api(), Ok(twice.into_bytes()));
    assert!(net.load().is_err());
    let twice = [sums.clone(), sums].concat();
    let mut net = good();
    net.put(&api(), Ok(page(&setup, &twice)));
    net.put(&place(SUMS), Ok(twice));
    assert!(net.load().is_err());
}
#[test]
fn it_ends_when_the_user_says_so() {
    let net = good();
    let mut get = |url: &str, receive: &mut dyn FnMut(&[u8]) -> bool| net.get(url, receive);
    let ended = setup(&mut get, Version::sample(99), &mut |got, _| got < 6);
    assert_eq!(ended.unwrap_err(), STOPPED);
}
