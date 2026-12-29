//! What the assistant is shown for a pull request: everything that the commits of the branch
//! changed, by the same rules as for one commit.
use super::super::{
    NO_BRANCH, likely_secret,
    patch::since,
    run::{self, Place},
    status::{
        Change, Kind, head,
        lines::{Lines, numstat},
    },
    write::subjects,
};
use super::material::{Fate, Material, Source, gathered, read};
use super::{Path, Patience, Result};
use std::collections::HashMap;

pub(super) fn collect(dir: &Path, base: &str, patience: &Patience<'_>) -> Result<Material> {
    // It can come from another computer.
    super::super::log::known(base)?;
    let root = Place::find(dir)?.root;
    let range = format!("{base}..HEAD");
    let changes = changes(&root, &range)?;
    if changes.is_empty() {
        return Err(NO_BRANCH.into());
    }
    if changes.iter().any(|c| likely_secret(&c.path)) {
        return Err("Bir dosyanın adında anahtar ya da parola olabilir, bu yüzden hiçbir şey gönderilmedi. Metni kendin yaz.".into());
    }
    let source = Source {
        patch: &|change| since(&root, &range, change),
        advice: "Metni kendin yaz.",
    };
    let (files, lines) = read(&source, &changes.iter().collect::<Vec<_>>(), patience)?;
    if files.iter().all(|f| f.fate == Fate::Held) {
        return Err("Dalın değiştirdiği dosyalar gizli dosya ya da anahtar sayılıyor. İçerikleri gönderilmedi, metni kendin yaz.".into());
    }
    let head = head(&root)?.0;
    let subjects = subjects(&root, "HEAD", base)?.into_iter();
    Ok(Material {
        whole: true,
        ..gathered(head.branch(), subjects, &files, lines)
    })
}
fn changes(root: &Path, range: &str) -> Result<Vec<Change>> {
    let mut counts = HashMap::<String, Lines>::new();
    numstat(root, range, "--find-renames", &mut |_, path, lines| {
        counts.insert(path.to_owned(), lines);
    });
    let mut git = run::local(root);
    git.args(["diff", "--name-status", "-z", "--find-renames"])
        .args(["--no-ext-diff", range, "--"]);
    let (mut all, mut fields) = (Vec::new(), Vec::<String>::new());
    run::records(&mut git, &mut |field| {
        fields.push(String::from_utf8_lossy(field).into_owned());
        let moved = fields[0].starts_with(['R', 'C']);
        if fields.len() < if moved { 3 } else { 2 } {
            return true;
        }
        let path = fields.pop().unwrap_or_default();
        let (added, removed) = counts.get(&path).copied().unwrap_or_default();
        all.push(Change {
            from: if moved { fields.pop() } else { None }.unwrap_or_default(),
            kind: match fields[0].as_bytes().first() {
                Some(b'A') => Kind::Added,
                Some(b'D') => Kind::Deleted,
                Some(b'R') => Kind::Renamed,
                Some(b'T') => Kind::Type,
                _ => Kind::Modified,
            },
            path,
            staged: true,
            unstaged: false,
            added,
            removed,
            bulk: None,
            within: String::new(),
        });
        fields.clear();
        true
    })?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::super::super::fixture::Repo;
    use super::super::{Arc, TIME, prompt};
    use super::*;

    #[test]
    fn a_whole_branch_is_shown_and_nothing_that_is_not_committed() {
        let r = Repo::new();
        r.write("eski ad.txt", &"satır\n".repeat(30));
        r.commit("taban");
        let base = r.head();
        r.write("a.txt", "bir\niki buçuk\nüç\n");
        r.commit("İkiyi düzelt");
        r.git(&["mv", "eski ad.txt", "yeni ad.txt"]);
        r.remove("alt/b.txt");
        r.write("yeni.txt", "tek\n");
        r.write(".env", "PAROLA=çokgizli\n");
        r.commit("Yerini değiştir");
        r.write("a.txt", "bu commit edilmedi\n");
        let look = |base: &str| {
            let cancel = Arc::default();
            collect(&r.dir, base, &Patience::new(&cancel, TIME))
        };
        let m = look(&base).unwrap();
        assert_eq!(m.subjects, ["- Yerini değiştir", "- İkiyi düzelt"]);
        for row in [
            "A .env +1 -0 (content withheld)",
            "M a.txt +1 -1",
            "D alt/b.txt +0 -3",
            "R eski ad.txt -> yeni ad.txt +0 -0",
            "A yeni.txt +1 -0",
        ] {
            assert!(m.summary.contains(row), "{row}\n{}", m.summary);
        }
        assert!(m.patch.contains("+iki buçuk\n") && m.patch.contains("+tek\n"));
        assert!(!m.patch.contains("commit edilmedi") && !m.patch.contains("çokgizli"));
        let (question, _) = prompt::write(&m);
        assert!(question.starts_with("Write the title and the text of one pull request"));
        assert!(question.contains("Subjects of its commits, newest first:\n- Yerini"));
        assert_eq!(look(&r.head()).err().unwrap(), NO_BRANCH);
    }
}
