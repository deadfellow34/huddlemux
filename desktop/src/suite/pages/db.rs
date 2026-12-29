//! One question to a database, which can only read.
use super::prelude::*;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn db_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let target = field(
            "Boş bırakırsan projedeki SQLite dosyası bulunur",
            &p.db_target,
        )
        .on_input(|s| Act::DbTarget(s).into())
        .on_submit(Act::DbSchema.into());
        let sql = field("SELECT * FROM müşteriler LIMIT 10", &p.db_sql)
            .on_input(|s| Act::DbSql(s).into())
            .on_submit(Act::DbRun.into());
        let fields = [
            Some(labelled(
                "SQLite dosyası veya postgres:// adresi",
                target,
                None,
                c,
            )),
            Some(labelled("Sorgu", sql, None, c)),
        ];
        let answer = if p.db_busy {
            waits("Veritabanı okunuyor…", c)
        } else if !p.wrong.is_empty() {
            trouble(p.wrong.clone(), None, c)
        } else if p.db_output.trim().is_empty() {
            let words = "Önce “Tabloları göster” ile neyin nerede olduğuna bak. Burada yalnızca okuyabilirsin, hiçbir veri değişmez.";
            nothing("table", words, None, c)
        } else {
            let title = crate::kit::heading("Sonuç", c);
            let answer = crate::view::cut(&p.db_output, 8000);
            let answer = columns(&answer, self.tool_height() * 0.62, c);
            column![title, answer].spacing(8).into()
        };
        let ready = !p.db_busy;
        let add = Some(Act::DbInject.into()).filter(|_| !p.db_output.trim().is_empty());
        let schema = ready.then(|| Act::DbSchema.into());
        let run = (ready && !p.db_sql.trim().is_empty()).then(|| Act::DbRun.into());
        Page::new(column![form(fields, c), answer])
            .maybe(add.map(|add| press("Mesaja ekle", Look::Raised, Some(add))))
            .action(press("Tabloları göster", Look::Raised, schema))
            .action(press("Sorgula", Look::Primary, run))
    }
}
