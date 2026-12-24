//! Pictures of lines that changed: in the colours of their language, with long
//! lines, with a selection, and with an end that never came.
use super::showcase::{Scene, scene};
use crate::{
    app::{App, Msg, Page},
    diff,
    work::{Git, ResultView},
    worker::Request,
};
use huddlemux_core::connection::Connection;
use iced::Task;
use std::path::PathBuf;

/// Four files in four languages.
const PATCH: &str = include_str!("diffs.patch");

/// The Git page of a new chat with this patch at its right side.
fn page(app: &mut App, patch: &str, file: &str, target: Option<usize>) -> Task<Msg> {
    let _ = app.update(Msg::Escape);
    let _ = app.update(Msg::New(Connection::Claude));
    (app.right, app.tasks) = (false, false);
    let home = PathBuf::from(huddlemux_core::model::home().unwrap());
    let t = app.tab();
    t.title = "Takip numarasını düzelt".into();
    t.chat.cwd = home.join("projeler").join("magaza");
    let git = Git {
        patch: patch.into(),
        file: file.into(),
        target,
        ..Git::default()
    };
    let id = t.id;
    let dir = app.git_folder().unwrap_or_default();
    app.git_answered(id, dir, Ok(Box::new(ResultView::Git(git))))
}
/// Words that are read from the right, and letters that are wider than others.
const LETTERS: &str = "--- a/web/diller.json
+++ b/web/diller.json
@@ -4,5 +4,7 @@
 {
-  \"مرحبا\": \"Merhaba\",
+  \"مرحبا بكم في المتجر\": \"Mağazaya hoş geldin\",
   \"שלום\": \"Selam\",
+  \"DŽ, NJ ve DZ harfleri\": \"ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ ǄǊǱ sonuna kadar okunur\",
+  \"发货通知\": \"Kargo 👍🏽 yola çıktı 🇹🇷\",
   \"数量\": \"Adet\"
 }
";
/// The patch of the first file alone.
fn first() -> &'static str {
    let next = PATCH[1..].find("diff --git").unwrap();
    &PATCH[..next + 1]
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-diff-code", |app| {
        page(app, first(), "src/takip.rs", None)
    }),
    scene("show-diff-selected", |_| {
        diff::choose("Numaraya göre arar,", "kayıt.durum ==")
    }),
    scene("show-diff-sideways", |app| {
        let t = app.tab();
        t.wrap = false;
        t.git.target = Some(45);
        app.reveal_report()
    }),
    scene("show-diff-line", |app| {
        app.tab().wrap = true;
        page(app, first(), "src/takip.rs", Some(45))
    }),
    scene("show-diff-files", |app| {
        page(app, &PATCH[first().len()..], "", None)
    }),
    scene("show-diff-ask", |app| {
        let _ = app.update(Msg::Page(Page::Chat));
        let t = app.tab();
        // The second block, cut in the middle of a line as a limit does it.
        let mut blocks = first().match_indices("@@ -").map(|(at, _)| at);
        let (head, block) = (blocks.next().unwrap(), blocks.next().unwrap());
        let end = first().find("havuzdan_al(").unwrap();
        let cut = format!("{}{}", &first()[..head], &first()[block..end + 8]);
        let action = "Dosya değişikliği".to_owned();
        t.pending.push(Request::new(t.id, t.turn, 17, action, cut));
        app.update(Msg::Latest)
    }),
    scene("show-diff-letters", |app| {
        let t = app.tab();
        t.pending.clear();
        let action = "Dosya değişikliği".to_owned();
        let request = Request::new(t.id, t.turn, 18, action, LETTERS.into());
        t.pending.push(request);
        app.update(Msg::Latest)
    }),
];
