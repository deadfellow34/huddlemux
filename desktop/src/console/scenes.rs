//! Terminals for the pictures: written ones, and a real program that fills its screen.
use super::{
    One,
    live::{End, Live, Size},
    pty::Program,
    seat::Seat,
};
use crate::app::App;
use alacritty_terminal::{
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// What a build, a test and a program with frames write.
const WORK: &str = "\x1b]0;proje\x07\x1b[1;32mdeniz@ofis\x1b[0m:\x1b[1;34m~/proje\x1b[0m$ ls\r\n\
\x1b[1;34msrc\x1b[0m  \x1b[1;34mtests\x1b[0m  \x1b[1;32mçalıştır.sh\x1b[0m  \x1b[31marşiv.tar.gz\x1b[0m  \x1b[1;36mbağ\x1b[0m  README.md\r\n\
\x1b[1;32mdeniz@ofis\x1b[0m:\x1b[1;34m~/proje\x1b[0m$ git diff\r\n\
\x1b[1mdiff --git a/src/fatura.rs b/src/fatura.rs\x1b[0m\r\n\
\x1b[36m@@ -12,7 +12,7 @@\x1b[0m fn toplam(satırlar: &[Satır]) -> Kuruş {\r\n\
\x20    let ara: Kuruş = satırlar.iter().map(|s| s.tutar).sum();\r\n\
\x1b[31m-    ara + ara * 18 / 100\x1b[0m\r\n\
\x1b[32m+    ara + yuvarla(ara * oran / 100)\x1b[0m\r\n\
\x20}\r\n\
\x1b[1;32mdeniz@ofis\x1b[0m:\x1b[1;34m~/proje\x1b[0m$ cargo test\r\n\
\x1b[1;32m   Compiling\x1b[0m proje v0.3.1\r\n\
\x1b[1;33mwarning\x1b[0m\x1b[1m: unused variable: `gün`\x1b[0m\r\n\
\x1b[1;34m  --> \x1b[0msrc/takvim.rs:41:9\r\n\
test fatura::toplam_yuvarlanır ... \x1b[32mok\x1b[0m\r\n\
test fatura::iade ... \x1b[31mFAILED\x1b[0m\r\n\
\x1b[7m 2 test \x1b[0m \x1b[42;30m 1 geçti \x1b[0m \x1b[41;97m 1 kaldı \x1b[0m \x1b[2m0.12 sn\x1b[0m \x1b[4:3m\x1b[58;5;203mbak\x1b[0m \x1b[3meğik\x1b[0m \x1b[9mçizik\x1b[0m\r\n\
\x1b[38;5;208m╭─ Kaynak ─────────╮\x1b[0m \x1b[36m╔═ Bellek ═════╗\x1b[0m\r\n\
\x1b[38;5;208m│\x1b[0m CPU \x1b[32m▁▂▃▄▅▆▇█\x1b[33m▇▅▃\x1b[0m  \x1b[38;5;208m│\x1b[0m \x1b[36m║\x1b[0m \x1b[35m██████\x1b[2m░░░░\x1b[0m   \x1b[36m║\x1b[0m\r\n\
\x1b[38;5;208m├──────────┬───────┤\x1b[0m \x1b[36m╠══════╦═══════╣\x1b[0m\r\n\
\x1b[38;5;208m│\x1b[0m \x1b[34m⣀⣤⣶⣿⣶⣤⣀\x1b[0m  \x1b[38;5;208m│\x1b[0m 漢字  \x1b[38;5;208m│\x1b[0m \x1b[36m║\x1b[0m e\u{301}🙂  \x1b[36m║\x1b[0m 12 MB \x1b[36m║\x1b[0m\r\n\
\x1b[38;5;208m╰──────────┴───────╯\x1b[0m \x1b[36m╚══════╩═══════╝\x1b[0m\r\n\
Belge: \x1b]8;;https://ornek.example/belge\x1b\\kurulum\x1b]8;;\x1b\\, https://ornek.example/yol\r\n\
\x1b[1;32mdeniz@ofis\x1b[0m:\x1b[1;34m~/proje\x1b[0m$ ";

const SOURCE: &str = "//! Faturanın toplamı ve iadesi.\nuse std::fmt;\n\n/// Kuruş olarak bir tutar.\n#[derive(Clone, Copy, Debug, PartialEq)]\npub struct Kurus(pub i64);\n\nimpl fmt::Display for Kurus {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {\n        write!(f, \"{},{:02} ₺\", self.0 / 100, self.0 % 100)\n    }\n}\n\npub fn toplam(satirlar: &[Kurus], oran: i64) -> Kurus {\n    let ara: i64 = satirlar.iter().map(|s| s.0).sum();\n    Kurus(ara + ara * oran / 100) // KDV\n}\n";

impl App {
    fn console_put(&mut self, all: Vec<Arc<Live>>, shown: usize) {
        let Some(key) = self.console_key() else {
            return;
        };
        let own = &mut self.extra.consoles;
        own.count += all.len() as u64;
        let group = own.groups.entry(key).or_default();
        let one = |live| One {
            live,
            seat: Seat::Here("/".into()),
            name: "proje".into(),
            ask: None,
        };
        group.all = all.into_iter().map(one).collect();
        group.shown = shown
    }
    /// Coloured output, and beside it one that has ended.
    pub(crate) fn console_shown(&mut self, ended: bool) {
        let work = Live::still(1, 90, 40, WORK.as_bytes());
        let past = Live::still(
            2,
            90,
            40,
            "$ npm run dev\r\nhata: 3000 kullanılıyor\r\n".as_bytes(),
        );
        past.said().end = Some(End::Code(1));
        let mark = |column| Point::new(Line(11), Column(column));
        let mut marked = Selection::new(SelectionType::Simple, mark(9), Side::Left);
        marked.update(mark(30), Side::Right);
        work.term().selection = Some(marked);
        self.console_put(vec![work, past], usize::from(ended))
    }
    /// A real program that fills the screen, with a file of ours.
    pub(crate) fn console_filled(&mut self, place: &Path) {
        let file = place.join("fatura.rs");
        if std::fs::write(&file, SOURCE).is_err() {
            return;
        }
        let vim = Program {
            bin: "/usr/bin/vim".into(),
            args: [
                "-u",
                "NONE",
                "-N",
                "-n",
                "-c",
                "set number cursorline laststatus=2 t_Co=256",
            ]
            .into_iter()
            .chain(["-c", "syntax on"])
            .map(Into::into)
            .chain([file.into()])
            .collect(),
            dir: place.to_owned(),
            blind: false,
        };
        let wake = self.extra.consoles.bell.to.clone();
        let live = Live::start(1, wake, move || Ok((vim, None)));
        live.resize(Size::new(90, 30, (8, 18)));
        // The picture must not come before the program.
        let until = Instant::now() + Duration::from_secs(3);
        while live.news() < 4 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20))
        }
        std::thread::sleep(Duration::from_millis(300));
        self.console_put(vec![live], 0)
    }
}
