//! Small lists that all windows share, each in a file of its own.
use crate::{
    app::{Msg, blocking},
    platform::keeps,
    shared,
};
use huddlemux_core::system;
use iced::Task;
use serde_json::{Value, json};
use std::path::Path;

/// The list as it is now, and what the change has taken out or hands on.
pub type Both = (Vec<Value>, Vec<Value>);

fn change_in(
    home: &Path,
    name: &str,
    change: impl FnOnce(&mut Vec<Value>) -> Vec<Value>,
) -> Result<Both, String> {
    let said = |e: std::io::Error| e.to_string();
    system::private(home).map_err(said)?;
    let _lock = shared::hold(home, name)?;
    let file = home.join(format!("{name}.json"));
    let old = match shared::text(&file).map_err(said)? {
        Some(text) => serde_json::from_slice::<Value>(&text)
            .ok()
            .and_then(|v| v["all"].as_array().cloned())
            .ok_or_else(|| format!("{} okunamadı.", file.display()))?,
        None => Vec::new(),
    };
    let mut all = old.clone();
    let out = change(&mut all);
    if all != old {
        let text = json!({"all":all}).to_string();
        system::atomic(&file, text.as_bytes()).map_err(said)?
    }
    Ok((all, out))
}
/// Changes the list in its file, whatever another window has made of it. A run that must
/// not write changes only what it has.
pub fn edit(
    name: &'static str,
    now: &[Value],
    change: impl FnOnce(&mut Vec<Value>) -> Vec<Value> + Send + 'static,
    done: impl Fn(Result<Both, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    if !keeps() {
        let mut all = now.to_vec();
        let out = change(&mut all);
        return Task::done(done(Ok((all, out))));
    }
    blocking(move || change_in(&system::own()?, name, change), done)
}
/// Takes the entry with this number out, and hands it on with its place for `put_back`.
pub fn take_out(all: &mut Vec<Value>, id: u64) -> Vec<Value> {
    let place = all.iter().position(|v| v["id"].as_u64() == Some(id));
    let gone = place.map(|i| json!({"place":i,"entry":all.remove(i)}));
    gone.into_iter().collect()
}
pub fn put_back(all: &mut Vec<Value>, gone: &Value) {
    let entry = &gone["entry"];
    if all.iter().all(|v| v["id"] != entry["id"]) {
        let place = gone["place"].as_u64().unwrap_or(0) as usize;
        all.insert(place.min(all.len()), entry.clone())
    }
}
/// A new number for an entry. Two windows may add one at the same time.
pub fn number(all: &[Value]) -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(1, |d| d.as_micros() as u64);
    let last = all.iter().filter_map(|v| v["id"].as_u64()).max();
    now.max(last.unwrap_or(0) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_shared_and_a_broken_file_is_left_alone() {
        let home = shared::tests::Home::new("stored");
        let add = |n: u64| move |all: &mut Vec<Value>| (all.push(json!({"id":n})), vec![]).1;
        change_in(&home.0, "desktop-x", add(1)).unwrap();
        let (all, _) = change_in(&home.0, "desktop-x", add(2)).unwrap();
        assert_eq!(all.len(), 2);
        std::fs::write(home.0.join("desktop-x.json"), "{").unwrap();
        assert!(change_in(&home.0, "desktop-x", add(3)).is_err());
        let text = std::fs::read_to_string(home.0.join("desktop-x.json"));
        assert_eq!(text.unwrap(), "{");
    }
}
