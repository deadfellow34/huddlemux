//! Makes a repository of a folder that is in none.
use super::run::{self, Limit, Place};
use super::status::NONE;
use super::{Path, Result};
use std::{sync::atomic::AtomicBool, time::Duration};

/// Templates of the user are copied, nothing else happens.
const TIME: Duration = Duration::from_secs(30);

/// Starts a repository in the folder, with the settings the user has for new ones. No file is
/// added to it.
pub fn start(dir: &Path) -> Result<String> {
    match Place::find(dir) {
        Ok(place) => {
            let root = crate::model::clean(&place.root.display().to_string());
            return Err(format!("Bu klasör zaten bir Git deposunun içinde: {root}"));
        }
        Err(e) if e == NONE => {}
        Err(e) => return Err(e),
    }
    if vast(dir) {
        return Err(
            "Burada depo başlatılmaz, çünkü bütün klasörlerin izlenirdi. Bir proje klasörü seç."
                .into(),
        );
    }
    let limit = Limit {
        time: TIME,
        cancel: &AtomicBool::new(false),
        hooks: false,
    };
    let mut git = run::user(dir);
    let answer = run::gather_within(
        run::english(&mut git).args(["init", "--quiet"]),
        vec![],
        limit,
    )?;
    if answer.code != Some(0) {
        return Err(run::explain(&answer.err));
    }
    Place::find(dir)?;
    Ok("Git deposu başlatıldı. İlk commit için dosyaları seç ve bir mesaj yaz.".into())
}

/// The folder of the user or a whole drive.
fn vast(dir: &Path) -> bool {
    let real = |dir: &Path| dir.canonicalize().ok();
    let here = real(dir);
    let home = crate::model::home().and_then(|home| real(Path::new(&home)));
    here.as_deref().is_none_or(|dir| dir.parent().is_none()) || here == home
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{Repo, plain, same};
    use super::super::status::{Head, status};
    use super::*;

    #[test]
    fn a_folder_becomes_a_repository_and_keeps_its_files() {
        let r = Repo::new();
        let dir = plain(&r);
        std::fs::write(dir.join("not.txt"), "bir\n").unwrap();
        assert_eq!(status(&dir), Err(NONE.into()));
        start(&dir).unwrap();
        let s = status(&dir).unwrap();
        assert!(same(&s.root, &dir));
        assert!(matches!(s.head, Head::Unborn(_)));
        assert_eq!(s.changes.len(), 1);
        assert!(!s.changes[0].staged, "nothing is added by itself");
    }

    #[test]
    fn a_repository_never_starts_inside_another_one_or_over_everything() {
        let r = Repo::new();
        let before = r.state();
        assert!(start(&r.dir).unwrap_err().contains("zaten"));
        assert!(start(&r.path("alt")).unwrap_err().contains("zaten"));
        assert!(!r.path("alt/.git").exists());
        assert_eq!(r.state(), before);
        assert!(start(&r.path("yok")).is_err());
        assert!(vast(Path::new("/")));
        assert!(vast(Path::new(&crate::model::home().unwrap())));
        assert!(!vast(&r.dir));
    }
}
