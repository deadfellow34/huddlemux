//! All settings in one file that only the password opens.
use super::prelude::*;
use huddlemux_core::workspace_meta;
use iced::widget::column;

/// A shorter password is refused.
const SHORTEST: usize = 6;

impl App {
    pub(in crate::suite) fn backup_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let usual = workspace_meta::default_backup_path().display().to_string();
        let password = field("En az 6 karakter", &p.backup_pass)
            .secure(true)
            .on_input(|s| Act::BackupPass(s).into());
        let path = field(&usual, &p.backup_path).on_input(|s| Act::BackupPath(s).into());
        let fields = [
            Some(labelled("Parola", password, None, c)),
            Some(labelled("Yedek dosyası", path, None, c)),
        ];
        let words = "Görünüm, kısayollar, kayıtlı istemler, komut kuralları, zincirler, etiketler ve kişiselleştirme yedeklenir. Parolanı unutursan yedek açılamaz.";
        let missing = (!p.backup_missing.is_empty()).then(|| {
            let names = p.backup_missing.iter().map(|one| said(one));
            let names = names.collect::<Vec<_>>().join(", ");
            let words = format!("Henüz ayarın olmadığı için yedekte yok: {names}");
            told("info", c.muted, words, None, c)
        });
        let ready = !p.backup_busy && p.backup_pass.chars().count() >= SHORTEST;
        let import = ready.then(|| Act::BackupImport.into());
        let page = |body| Page::new(body);
        if let Some(plan) = &p.backup_preview {
            let summary = plan.summary();
            let lines = summary.lines().filter_map(|line| line.split_once(' '));
            let lines = lines.map(|(sign, file)| {
                let (words, tone) = match sign {
                    "↻" => ("Değişecek", c.gold),
                    "+" => ("Eklenecek", c.success),
                    _ => ("Yedekte yok", c.muted),
                };
                Item::new(said(file)).state(words, tone).view(c)
            });
            let words = "Komut izinlerin de değişebilir, bu yüzden yalnızca kendi yedeğini geri yükle. Taslakların korunur.";
            let warning = told("info", c.gold, words, None, c);
            return page(column![
                part("Yedekten gelecekler", None, lines, c),
                warning
            ])
            .part(
                "Geri yüklemeden önce",
                Act::BackupPath(p.backup_path.clone()),
            )
            .action(press("Geri yükle", Look::Primary, import));
        }
        let busy = p.backup_busy.then(|| waits("Dosya hazırlanıyor…", c));
        let export = ready.then(|| Act::BackupExport.into());
        page(column![form(fields, c), hint(words, c), busy, missing])
            .action(press("Yedekten geri yükle", Look::Raised, import))
            .action(press("Yedekle", Look::Primary, export))
    }
}

/// What people know a file of the settings as.
fn said(file: &str) -> std::borrow::Cow<'static, str> {
    crate::lang::say(match file {
        "desktop.json" => "Görünüm ve tercihler",
        "desktop-shelf.json" => "Kayıtlı istemler",
        "command-rules.json" => "Komut kuralları",
        "pipelines.json" => "Asistan zincirleri",
        "tags.json" => "Sohbet etiketleri",
        "persona.json" => "Kişiselleştirme",
        _ => "Diğer ayarlar",
    })
}
