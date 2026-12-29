//! What a sub-agent is called. Codex names one by its place in the tree, "/root/environment",
//! which says little to somebody who reads a list.
use super::{Agent, public};
use std::borrow::Cow;

/// So many letters of the task stand for the name.
const TASK: usize = 60;

impl Agent {
    /// The place in the tree of Codex, when that is all it was called by.
    pub fn path(&self) -> Option<&str> {
        let path = self.title.strip_prefix('/')?;
        let plain = |c: char| c.is_alphanumeric() || matches!(c, '/' | '_' | '-' | '.');
        (!path.is_empty() && path.chars().all(plain)).then_some(self.title.as_str())
    }
    /// Its title. In the place of a path the first words of its task, and when nobody knows
    /// those the last part of the path.
    pub fn name(&self) -> Cow<'_, str> {
        let Some(path) = self.path() else {
            return Cow::Borrowed(&self.title);
        };
        let task = self.assignment().map(task).filter(|task| !task.is_empty());
        if let Some(task) = task {
            return Cow::Owned(task);
        }
        let last = path.rsplit('/').find(|part| !part.is_empty());
        match last.unwrap_or(path).replace(['_', '-'], " ").trim() {
            "" => Cow::Borrowed(&self.title),
            name => Cow::Owned(name.to_owned()),
        }
    }
}
/// The first sentence, cut between two words.
fn task(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or_default().trim_start_matches(['#', '*', ' ']);
    let end = line.find(". ").unwrap_or(line.len());
    let line = line[..end].trim_end_matches(['.', ':', '*', ' ']);
    let short = match line.char_indices().nth(TASK) {
        None => line.to_owned(),
        Some((most, _)) => {
            let end = line[..most].rfind(' ').unwrap_or(most);
            format!("{}…", line[..end].trim_end_matches([',', ' ']))
        }
    };
    public(&short)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Assignment;

    fn agent(title: &str, assignment: Option<&str>) -> Agent {
        let mut a = Agent::new(1);
        a.title = title.into();
        a.assignment = assignment.map(|text| Assignment(text.into()));
        a
    }
    #[test]
    fn a_path_is_no_name() {
        let name = |title, task| agent(title, task).name().into_owned();
        assert_eq!(name("/root/environment", None), "environment");
        assert_eq!(name("/root/a/review_auth-flow", None), "review auth flow");
        let long = "Ortamı incele. Sonra yaz.\nve bitir";
        assert_eq!(name("/root/environment", Some(long)), "Ortamı incele");
        let long = "Projenin derleme ortamını baştan sona incele ve eksik olan her şeyi yaz";
        let short = name("/root/environment", Some(long));
        assert_eq!(
            short,
            "Projenin derleme ortamını baştan sona incele ve eksik olan…"
        );
        // What must not be shown in a list is not.
        assert_eq!(name("/root/env", Some("password: abc")), "env");
        assert_eq!(agent("/root/env", None).path(), Some("/root/env"));
    }
    #[test]
    fn a_title_stays_as_it_is() {
        for title in ["Kurie", "/ ile başlayan iş", "/", "src/app incele", ""] {
            let a = agent(title, Some("Başka bir iş"));
            assert_eq!((a.name().as_ref(), a.path()), (title, None));
        }
    }
}
