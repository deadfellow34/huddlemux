//! Tool identifiers, never commands, are stored in the per-project shortcuts.
use super::{Act, App, DialogKind, Msg, Task, Toast};
use huddlemux_core::system;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub struct Launcher {
    projects: HashMap<String, Choices>,
    pub manage: bool,
    pub(super) category: Category,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    #[default]
    All,
    Automation,
    Code,
    Workspace,
    Context,
}
#[derive(Default, Clone)]
pub(super) struct Choices {
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
    pub recent: Vec<String>,
}
#[derive(Clone, Debug)]
pub enum Change {
    Category(Category),
    Favorite(DialogKind),
    Hide(DialogKind),
    Recent(DialogKind),
    Manage,
}

impl Choices {
    fn read(v: &Value) -> Self {
        let list = |name: &str| {
            v[name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| DialogKind::named(s).is_some())
                .take(64)
                .map(str::to_owned)
                .collect()
        };
        Self {
            favorites: list("favorites"),
            hidden: list("hidden"),
            recent: list("recent"),
        }
    }
    pub fn nth(&self, i: usize) -> Option<DialogKind> {
        DialogKind::named(self.favorites.get(i.checked_sub(1)?)?)
    }
    fn change(&mut self, change: Change) {
        fn toggle(list: &mut Vec<String>, key: &str) {
            if list.iter().any(|s| s == key) {
                list.retain(|s| s != key)
            } else {
                list.push(key.into())
            }
        }
        match change {
            Change::Manage | Change::Category(_) => {}
            Change::Hide(k) => {
                let key = k.key();
                toggle(&mut self.hidden, key);
                self.favorites.retain(|s| s != key);
            }
            Change::Favorite(k) => {
                let key = k.key();
                toggle(&mut self.favorites, key);
                self.hidden.retain(|s| s != key);
            }
            Change::Recent(k) => {
                let key = k.key();
                self.recent.retain(|s| s != key);
                self.recent.insert(0, key.into());
                self.recent.truncate(4);
            }
        }
    }
}
impl Launcher {
    fn load(&mut self, key: &str) -> Result<(), String> {
        if self.projects.contains_key(key) {
            return Ok(());
        }
        #[cfg(test)]
        let row = Value::Null;
        #[cfg(not(test))]
        let row = {
            let path = system::own()?.join("tool-launcher.json");
            match std::fs::read(path) {
                Ok(data) => {
                    serde_json::from_slice::<Value>(&data).map_err(|e| e.to_string())?[key].take()
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
                Err(e) => return Err(e.to_string()),
            }
        };
        self.projects.insert(key.into(), Choices::read(&row));
        Ok(())
    }
    pub(super) fn apply(&mut self, key: &str, event: Change) -> Result<(), String> {
        if let Change::Category(category) = event {
            self.category = category;
            return Ok(());
        }
        if matches!(event, Change::Manage) {
            self.manage = !self.manage;
            return Ok(());
        }
        self.load(key)?;
        let c = self.projects.get_mut(key).unwrap();
        c.change(event);
        if !cfg!(test) {
            let root = system::own()?;
            system::private(&root).map_err(|e| e.to_string())?;
            let _lock =
                system::lock(&root.join("tool-launcher.lock"), false).map_err(|e| e.to_string())?;
            let path = root.join("tool-launcher.json");
            let mut doc: Value = match std::fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
                Err(e) => return Err(e.to_string()),
            };
            let map = doc.as_object_mut().ok_or("tool-launcher.json")?;
            map.insert(
                key.to_owned(),
                json!({"favorites":c.favorites,"recent":c.recent,"hidden":c.hidden}),
            );
            system::atomic(&path, doc.to_string().as_bytes()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
impl App {
    pub(crate) fn prime_tools(&mut self) {
        let key = self.profile_key();
        let _ = self.extra.suite.launcher.load(&key);
    }
    pub(super) fn launch_choices(&self) -> Choices {
        self.extra
            .suite
            .launcher
            .projects
            .get(&self.profile_key())
            .cloned()
            .unwrap_or_default()
    }
    pub(crate) fn launch_shortcut(&mut self, filter: &str) -> Task<Msg> {
        self.prime_tools();
        if let Ok(n) = filter.parse::<usize>() {
            return if let Some(kind) = self.launch_choices().nth(n) {
                self.suite_act(Act::Open(kind))
            } else {
                self.toast(Toast::error("Bu sırada sabitlenmiş araç yok."))
            };
        }
        self.extra.suite.hub_filter = filter.to_owned();
        self.extra.suite.launcher.category = Category::All;
        self.suite_act(Act::Open(DialogKind::Hub))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_named_tools_can_be_launched() {
        let mut c = Choices::read(&json!({"favorites":["!whoami","History"]}));
        assert_eq!(c.nth(0), None);
        assert_eq!(c.nth(1), Some(DialogKind::History));
        c.change(Change::Hide(DialogKind::History));
        assert_eq!(c.nth(1), None);
        c.change(Change::Favorite(DialogKind::History));
        assert!(c.hidden.is_empty());
    }
}
