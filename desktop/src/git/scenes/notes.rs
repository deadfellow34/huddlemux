//! Notes on lines of the shop, of the user and of a review.
use crate::{
    along::{Act, Remark, typed},
    app::{App, Msg},
};
use iced::Task;

/// Writes a note about the first shown line with this code.
fn noted(app: &mut App, code: &str, words: &str) -> Task<Msg> {
    let sheet = app.repo().and_then(|repo| repo.sheet.as_ref());
    let file = sheet.and_then(|sheet| sheet.as_ref().ok()?.files.first());
    let page = file.expect("an open file").page();
    let line = (0..page.lines.len()).find(|&i| page.code(i).contains(code));
    let line = line.expect("a line with this code");
    let remark = Remark::new("src/odeme/form.ts", &page, line..line + 1);
    let field = app.update(Act::New(Box::new(remark)).into());
    let _ = app.update(typed(words));
    field
}

/// One note stands there, and another one is being written.
pub(super) fn write(app: &mut App) -> Task<Msg> {
    let first = noted(app, "ay > 12", "Yıl da geçmiş olabilir, onu da denetle.");
    let _ = app.update(Act::Done.into());
    let field = noted(app, "replaceAll", "Kart numarası tek yerde temizlensin.");
    Task::batch([first, field])
}
/// The answer of a review.
pub(super) fn found(app: &mut App) -> Task<Msg> {
    let dir = app.current().chat.cwd.clone();
    app.review_came(
        &dir,
        9,
        &[
            "`src/odeme/form.ts:12` · Yalnızca boşluk siliniyor. Numarayı tireyle yazan biri “16 haneli olmalı” hatasını alır.",
            "`src/odeme/form.ts:26` · Aynı temizlik burada bir kez daha yazılmış, biri değişince öbürü unutulur.",
            "`tests/odeme.test.ts:6` · Tireli numara için test yok.",
        ],
    );
    app.read_finds()
}
