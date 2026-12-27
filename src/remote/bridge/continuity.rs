//! Explicit, versioned hand-offs on the project host. No client path is accepted.
//! A save creates a new immutable version even if two devices save at once.
use super::{BAD, random_code};
use crate::{
    cache::hash,
    json::{self, Value, quote},
    system, time,
};
use std::{fs, path::Path};
pub const FEATURE: &str = "continuity-v1";
pub const LIMIT: usize = 568 * 1024;
const SIZE: &str = "Çalışma alanı çok büyük. Daha az sekme veya görsel seç.";
const FULL: &str = "Bu projede 12 kayıt var. Önce eski bir kaydı sil.";

pub fn handle(dir: &Path, v: &Value<'_>) -> Result<String, String> {
    request(&system::own()?, dir, v)
}
fn request(home: &Path, dir: &Path, v: &Value<'_>) -> Result<String, String> {
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    let project = dir.to_str().ok_or(BAD)?;
    let base = home.join("continuity-v1");
    let root = base.join(format!("{:016x}", hash(project)));
    for p in [&base, &root] {
        if p.is_symlink() {
            return Err(BAD.into());
        }
        system::private(p).map_err(|e| e.to_string())?;
    }
    let _lock = system::lock(&root.join("lock"), true)?;
    let valid = |id: &str| id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let read = |id: &str| -> Result<Vec<u8>, String> {
        if !valid(id) {
            return Err(BAD.into());
        }
        let path = root.join(id);
        let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > super::MAX_REQUEST as u64 {
            return Err(BAD.into());
        }
        let raw = fs::read(path).map_err(|e| e.to_string())?;
        if json::parse(&raw)
            .is_some_and(|row| !row["root"].text().is_empty() && row["root"].text() != project)
        {
            return Err(BAD.into());
        }
        Ok(raw)
    };
    let id = v["item_id"].text();
    match v["action"].text() {
        "get" => {
            let raw = read(id)?;
            let item = json::parse(&raw).ok_or(BAD)?;
            if item["root"].text() != project || !(1..=24).contains(&item["tabs"].items().len()) {
                return Err(BAD.into());
            }
            return Ok(format!(r#"{{"tabs":{}}}"#, item["tabs"].encode()));
        }
        "delete" if v["confirmed"].yes() => {
            read(id)?;
            fs::remove_file(root.join(id)).map_err(|e| e.to_string())?;
        }
        "list" | "save" => {}
        _ => return Err(BAD.into()),
    }
    let device = |row: &Value<'_>| {
        quote(
            &row["device"]
                .text()
                .chars()
                .filter(|c| !c.is_control())
                .take(48)
                .collect::<String>(),
        )
    };
    let mut rows = Vec::new();
    let mut damaged = Vec::new();
    for ent in fs::read_dir(&root).map_err(|e| e.to_string())? {
        let name = ent.map_err(|e| e.to_string())?.file_name();
        let Some(key) = name.to_str().filter(|s| valid(s)) else {
            continue;
        };
        let Ok(raw) = read(key) else { continue };
        let Some((row, at)) = json::parse(&raw).and_then(|row| {
            let at = row["at"].number::<i64>()?;
            (row["root"].text() == project && (1..=24).contains(&row["tabs"].items().len()))
                .then_some((row, at))
        }) else {
            if damaged.len() < 12 {
                damaged.push(format!(r#"{{"id":"{key}","damaged":true}}"#));
            }
            continue;
        };
        rows.push((at, device(&row), key.to_owned(), row["tabs"].encode()));
        if rows.len() > 12 {
            return Err(FULL.into());
        }
    }
    if v["action"].text() == "save" {
        if rows.len() >= 12 {
            return Err(FULL.into());
        }
        let tabs = v["tabs"].encode();
        if tabs.len() > LIMIT || !(1..=24).contains(&v["tabs"].items().len()) {
            return Err(SIZE.into());
        }
        let at = time::now();
        let key = random_code()?;
        let path = root.join(&key);
        if path.exists() {
            return Err(BAD.into());
        }
        let origin = device(v);
        let item = format!(
            r#"{{"device":{origin},"root":{},"at":{at},"tabs":{tabs}}}"#,
            quote(project)
        );
        if item.len() > super::MAX_REQUEST {
            return Err(SIZE.into());
        }
        system::atomic(&path, item.as_bytes()).map_err(|e| e.to_string())?;
        rows.push((at, origin, key, tabs));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let list=rows.into_iter().map(|(at,origin,key,data)|{
        let Some(v)=json::parse(data.as_bytes()) else {return String::new()};
        let count=|name:&str|v.items().iter().filter(|t|t[name].yes()).count();
        let drafts=v.items().iter().filter(|t|!t["text"].text().is_empty()||!t["images"].items().is_empty()).count();
        let photos:usize=v.items().iter().map(|t|t["images"].items().len()).sum();
        format!(r#"{{"device":{origin},"at":{at},"id":"{key}","tabs":{},"drafts":{drafts},"photos":{photos},"running":{},"pending":{}}}"#,v.items().len(),count("running"),count("pending"))
    }).chain(damaged).collect::<Vec<_>>().join(",");
    Ok(format!(r#"{{"versions":[{list}]}}"#))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_drafts_stay_separate_and_project_scoped() {
        let base = std::env::temp_dir().join(random_code().unwrap());
        fs::create_dir_all(base.join("a")).unwrap();
        fs::create_dir_all(base.join("b")).unwrap();
        let req = |dir: &str, r: &str| {
            request(&base, &base.join(dir), &json::parse(r.as_bytes()).unwrap())
        };
        for note in ["first", "second"] {
            req(
                "a",
                &format!(r#"{{"action":"save","tabs":[{{"text":"{note}"}}]}}"#),
            )
            .unwrap();
        }
        let data = req("a", r#"{"action":"list"}"#).unwrap();
        assert!(!data.contains("first"));
        let r = json::parse(data.as_bytes()).unwrap();
        assert_eq!(r["versions"].items().len(), 2);
        let id = r["versions"].items()[0]["id"].text();
        let ask = format!(r#"{{"action":"get","item_id":"{id}"}}"#);
        assert!(req("b", &ask).is_err());
        assert!(req("a", r#"{"action":"get","item_id":"../../outside"}"#).is_err());
        assert!(req("a", &ask).is_ok());
        assert!(req("a", &format!(r#"{{"action":"delete","item_id":"{id}"}}"#)).is_err());
        let root = base.join("continuity-v1").join(format!(
            "{:016x}",
            hash(base.join("a").canonicalize().unwrap().to_str().unwrap())
        ));
        fs::write(root.join(id), b"{").unwrap();
        assert!(req("a", &ask).is_err());
        let data = req("a", r#"{"action":"save","device":"Office","tabs":[{}]}"#).unwrap();
        assert!(data.contains("Office") && data.contains("damaged"));
        let data = req(
            "a",
            &format!(r#"{{"action":"delete","item_id":"{id}","confirmed":true}}"#),
        )
        .unwrap();
        assert!(!data.contains("damaged"));
        assert_eq!(
            json::parse(data.as_bytes()).unwrap()["versions"]
                .items()
                .len(),
            2
        );
        fs::remove_dir_all(base).unwrap();
    }
}
