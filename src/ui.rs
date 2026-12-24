use crate::{
    chat::Chat,
    index::{Filter, Index, Report},
    model::{Provider, clean},
    terminal::{self, Screen},
    time,
    view::{self, clip, compact},
};
use huddlemux_core::connection::Connection;
use std::{
    env,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Sessions,
    Usage,
    Detail,
    Doctor,
    Help,
    New,
}
enum Prompt {
    Search(String),
    Command(String),
}
enum Action {
    Stay,
    Refresh,
    Start(Box<Chat>),
    Quit,
}

struct App {
    filter: Filter,
    days: u32,
    page: Page,
    cursor: usize,
    offset: usize,
    prompt: Option<Prompt>,
    note: String,
    color: bool,
    diagnostics: Vec<String>,
}

impl App {
    fn select(&mut self, page: Page) {
        self.page = page;
        self.offset = 0;
    }
    fn switch_scope(&mut self, all: bool) {
        self.filter.all = all;
        self.cursor = 0;
        self.offset = 0;
        if self.page != Page::Usage {
            self.select(Page::Sessions);
        }
    }
    fn open(&self, r: &Report<'_>) -> Result<Action, String> {
        let s = r.sessions.get(self.cursor).ok_or("Seçili oturum yok.")?;
        Chat::resume(s).map(Box::new).map(Action::Start)
    }
    fn command(&mut self, text: &str, r: &Report<'_>) -> Result<Action, String> {
        let input = text.trim();
        let (name, arg) = input.split_once(' ').unwrap_or((input, ""));
        let arg = arg.trim();
        match name {
            "resume" if !arg.is_empty() => {
                return Chat::resume(r.resolve(arg)?)
                    .map(Box::new)
                    .map(Action::Start);
            }
            "resume" | "list" => self.select(Page::Sessions),
            "usage" => self.select(Page::Usage),
            "connect" => self.select(Page::New),
            "api" | "sub" | "acp" => {
                let conn = Connection::slash(
                    &format!("/{name}"),
                    if arg.is_empty() { "codex" } else { arg },
                )?;
                return Ok(Action::Start(Box::new(Chat::at(
                    conn,
                    self.filter.dir.clone(),
                    None,
                )?)));
            }
            "doctor" => self.select(Page::Doctor),
            "all" => self.switch_scope(true),
            "here" => self.switch_scope(false),
            "help" | "?" => self.select(Page::Help),
            "search" | "ara" => {
                self.filter.search = arg.into();
                self.cursor = 0;
                self.select(Page::Sessions);
            }
            "new" if arg.is_empty() => self.select(Page::New),
            "new" => {
                return Chat::new(Provider::parse(arg)?, None)
                    .map(Box::new)
                    .map(Action::Start);
            }
            "q" | "quit" | "exit" => return Ok(Action::Quit),
            _ => return Err("Komut bulunamadı. /help ile komutları gösterin.".into()),
        }
        Ok(Action::Stay)
    }

    fn key(&mut self, k: char, r: &Report<'_>) -> Result<Action, String> {
        self.note.clear();
        if matches!(k, '\x03' | '\x04') {
            return Ok(Action::Quit);
        }
        if let Some(mut prompt) = self.prompt.take() {
            if k == '\x1b' {
                if let Prompt::Search(original) = prompt {
                    self.filter.search = original;
                }
                return Ok(Action::Stay);
            }
            if matches!(k, '\n' | '\r') {
                if let Prompt::Command(text) = prompt {
                    return self.command(&text, r);
                }
                return Ok(Action::Stay);
            }
            let buffer = match &mut prompt {
                Prompt::Search(_) => {
                    self.cursor = 0;
                    &mut self.filter.search
                }
                Prompt::Command(text) => text,
            };
            match k {
                '\x7f' | '\x08' => {
                    buffer.pop();
                }
                '\x15' => buffer.clear(),
                c if !c.is_control() && buffer.len() < 240 => buffer.push(c),
                _ => {}
            }
            self.prompt = Some(prompt);
            return Ok(Action::Stay);
        }
        match k {
            'q' => return Ok(Action::Quit),
            '\x1b' if self.page != Page::Sessions => self.select(Page::Sessions),
            '\x1b' => {
                self.filter.search.clear();
                self.cursor = 0;
            }
            'a' => self.switch_scope(!self.filter.all),
            'k' | 'j' if self.page == Page::New => {
                let n = Connection::ALL.len();
                self.offset = (self.offset + if k == 'k' { n - 1 } else { 1 }) % n;
            }
            'c' | '1'..='9' | '\r' | '\n' if self.page == Page::New => {
                let i = if k == 'c' {
                    0
                } else {
                    k.to_digit(10).map_or(self.offset, |n| n as usize - 1)
                };
                if let Some(&c) = Connection::ALL.get(i) {
                    return Ok(Action::Start(Box::new(Chat::at(
                        c,
                        self.filter.dir.clone(),
                        None,
                    )?)));
                }
            }
            'n' => self.select(Page::New),
            'h' => self.select(if self.page == Page::Doctor {
                Page::Sessions
            } else {
                Page::Doctor
            }),
            '?' => self.select(if self.page == Page::Help {
                Page::Sessions
            } else {
                Page::Help
            }),
            'u' => self.select(if self.page == Page::Usage {
                Page::Sessions
            } else {
                Page::Usage
            }),
            't' => {
                self.days = match self.days {
                    1 => 7,
                    7 => 30,
                    30 => 0,
                    _ => 1,
                };
                self.offset = 0;
            }
            '\t' => {
                let mut all = Connection::providers();
                if let Some(p) = self.filter.provider {
                    all.find(|&v| v == p);
                }
                self.filter.provider = all.next();
                self.cursor = 0;
                self.offset = 0;
                if self.page != Page::Usage {
                    self.select(Page::Sessions)
                }
            }
            'r' => return Ok(Action::Refresh),
            'f' => {
                self.select(Page::Sessions);
                self.prompt = Some(Prompt::Search(self.filter.search.clone()));
            }
            '/' => self.prompt = Some(Prompt::Command(String::new())),
            'd' | ' ' => self.select(if self.page == Page::Detail {
                Page::Sessions
            } else {
                Page::Detail
            }),
            '\r' | '\n' if matches!(self.page, Page::Sessions | Page::Detail) => {
                return self.open(r);
            }
            '\r' | '\n' => self.select(Page::Sessions),
            'k' | 'j' | 'g' | 'G' | 'K' | 'J' => {
                let (at, end) = if self.page == Page::Doctor {
                    (&mut self.offset, self.diagnostics.len().saturating_sub(1))
                } else if self.page == Page::Usage {
                    (&mut self.offset, r.by_model.len().saturating_sub(1))
                } else {
                    (&mut self.cursor, r.sessions.len().saturating_sub(1))
                };
                *at = match k {
                    'k' => at.saturating_sub(1),
                    'K' => at.saturating_sub(10),
                    'g' => 0,
                    'G' => end,
                    'J' => at.saturating_add(10).min(end),
                    _ => at.saturating_add(1).min(end),
                };
            }
            _ => {}
        }
        Ok(Action::Stay)
    }

    fn style(&self, code: &str, s: String) -> String {
        if self.color {
            crate::paint::style(code, s)
        } else {
            s
        }
    }

    fn draw(&self, r: &Report<'_>, now: i64, (cols, rows): (usize, usize)) -> Vec<String> {
        let w = cols.saturating_sub(2);
        let mut lines = Vec::new();
        let name = match self.page {
            Page::Sessions => "Oturumlar",
            Page::Usage => "Kullanım",
            Page::New => "Yeni oturum",
            Page::Help => "Kısayollar",
            Page::Doctor => "Hook ve ayarlar",
            Page::Detail => "Oturum ayrıntısı",
        };
        let provider = self
            .filter
            .provider
            .map_or("Tümü".to_owned(), |p| p.to_string());
        let header = format!(
            " HUDDLEMUX  /  {name}   {provider}  ·  {} oturum  ·  {}  ·  {} token",
            r.sessions.len(),
            view::period(self.days),
            compact(r.total.tokens.total)
        );
        lines.push(self.style(crate::paint::MINT, clip(&header, w)));
        if matches!(self.page, Page::Sessions | Page::Usage | Page::Detail) {
            let dir = clean(&self.filter.dir.to_string_lossy());
            let budget = w.saturating_sub(50);
            let dir = if dir.chars().count() > budget {
                format!(
                    "…{}",
                    dir.chars()
                        .skip(dir.chars().count() - budget.saturating_sub(1))
                        .collect::<String>()
                )
            } else {
                dir
            };
            let scope = if self.filter.all {
                " [ Bu makinedeki tüm konuşmalar ]    a  Bu klasöre dön".to_owned()
            } else {
                format!(" [ Bu klasör ] {dir}    a  Bu makinedeki tüm konuşmalar")
            };
            lines.push(self.style(crate::paint::SKY, clip(&scope, w)));
        }
        if !self.filter.search.is_empty() {
            lines.push(self.style(
                "33",
                clip(&format!(" Filtre  {}", clean(&self.filter.search)), w),
            ));
        }
        if self.filter.api != Some(true)
            && rows >= 16
            && matches!(self.page, Page::Sessions | Page::Usage)
        {
            for q in view::quotas(r, now, self.filter.provider) {
                lines.push(self.style(crate::paint::DIM, clip(&format!(" {q}"), w)));
            }
        }
        lines.push(self.style("2", "─".repeat(w)));
        let warning = r.warning().or_else(|| {
            (self.page == Page::Usage && r.incomplete_split()).then(|| {
                " Bazı kayıtlarda yalnızca toplam var. Girdi ve çıktı dökümü eksik.".to_owned()
            })
        });
        let footer_count = 2 + usize::from(warning.is_some());
        let space = rows.saturating_sub(lines.len() + footer_count);
        let mut body = match self.page {
            Page::Sessions => self.sessions(r, now, w, space),
            Page::Usage => self.usage(r, w, space),
            Page::Detail => r.sessions.get(self.cursor).map_or_else(
                || vec![" Seçili oturum yok.".into()],
                |s| {
                    view::detail(s, now)
                        .lines()
                        .map(|l| clip(&format!(" {l}"), w))
                        .collect()
                },
            ),
            Page::New => {
                let mut items = vec![
                    format!(
                        "  {}",
                        crate::paint::style(crate::paint::BOLD, "Bağlantı seç")
                    ),
                    String::new(),
                ];
                for (i, name) in Connection::ALL.iter().enumerate() {
                    let selected = i == self.offset;
                    let text = format!(" {} {}   {name}", if selected { "❯" } else { " " }, i + 1);
                    items.push(self.style(
                        if selected { crate::paint::ACTIVE } else { "0" },
                        crate::paint::pad(&text, w),
                    ))
                }
                items.push(String::new());
                items.push(clip(
                    &format!("   {}", clean(&self.filter.dir.to_string_lossy())),
                    w,
                ));
                items
            }
            Page::Doctor => self
                .diagnostics
                .iter()
                .skip(
                    self.offset
                        .min(self.diagnostics.len().saturating_sub(space)),
                )
                .map(|l| clip(l, w))
                .collect(),
            Page::Help => HELP.lines().map(|l| clip(l, w)).collect(),
        };
        body.truncate(space);
        lines.append(&mut body);
        lines.resize(rows.saturating_sub(footer_count), String::new());
        if let Some(s) = warning {
            lines.push(self.style("33", clip(&s, w)))
        }
        lines.push(self.style("2", "─".repeat(w)));
        let hint = match &self.prompt {
            Some(Prompt::Command(text)) => format!(" /{}▏", clean(text)),
            Some(Prompt::Search(_)) => format!(" Ara   {}▏", clean(&self.filter.search)),
            None if !self.note.is_empty() => format!(" {}", clean(&self.note)),
            None if self.page == Page::New => " ↑↓ Bağlantı   Enter Başla   Esc Geri".into(),
            None if self.page == Page::Doctor => " ↑↓ Kaydır   h Geri   r Yenile   q Çık".into(),
            None if self.page == Page::Usage => {
                " t Dönem   ↑↓ Kaydır   Tab Araç   u Oturumlar   ? Yardım   q Çık".into()
            }
            None if self.page == Page::Sessions => {
                " ↑↓ Seç  Enter Devam  f Ara  u Kullanım  n Yeni  h Hook  Tab Araç  ?  q Çık".into()
            }
            None => " Esc Geri    ? Yardım    q Çık".into(),
        };
        lines.push(self.style("1", clip(&hint, w)));
        lines.truncate(rows);
        lines
    }

    fn sessions(&self, r: &Report<'_>, now: i64, w: usize, h: usize) -> Vec<String> {
        let Some(selected) = r.sessions.get(self.cursor) else {
            return if !self.filter.all {
                vec![
                    " Bu klasörde eşleşen konuşma yok.".into(),
                    String::new(),
                    " a   Bu makinedeki tüm konuşmalar".into(),
                    " n   Yeni oturum aç".into(),
                ]
            } else {
                vec![" Eşleşen oturum yok. Esc ile filtreyi temizle veya n ile başla.".into()]
            };
        };
        let extra = if h >= 7 { 3 } else { 0 };
        let visible = h.saturating_sub(extra + 1).max(1);
        let start = (self.cursor / visible) * visible;
        let mut lines = Vec::new();
        let cols = |p: &str, age: &str, project: &str, model: &str, tokens: &str, label: &str| {
            let mut row = format!("{p:<7} {age:>5}  ");
            if w >= 74 && self.filter.all {
                row.push_str(&format!("{:<16}  ", clip(project, 16)));
            }
            if w >= 114 || (!self.filter.all && w >= 93) {
                row.push_str(&format!("{:<20}  ", clip(model, 20)));
            }
            if w >= 53 {
                row.push_str(&format!("{tokens:>7}   "));
            }
            row.push_str(label);
            row
        };
        lines.push(self.style(
            "2",
            clip(
                &format!(
                    "   {}",
                    cols("ARAÇ", "SON", "PROJE", "MODEL", "TOKEN", "KONU")
                ),
                w,
            ),
        ));
        for (i, s) in r.sessions.iter().enumerate().skip(start).take(visible) {
            let row = cols(
                s.log.label(),
                &time::age(now - s.last),
                &clean(s.log.project()),
                view::model(s),
                &view::count(s),
                s.label,
            );
            let active = i == self.cursor;
            let text = clip(&format!(" {} {row}", if active { "›" } else { " " }), w);
            let row = if active {
                self.style(crate::paint::ACTIVE, crate::paint::pad(&text, w))
            } else if let Some((prefix, tail)) = text.split_at_checked(10) {
                let code = if s.log.connection.provider() == Provider::Codex {
                    crate::paint::MINT
                } else {
                    crate::paint::GOLD
                };
                self.style(code, prefix.to_owned()) + tail
            } else {
                text
            };
            lines.push(row);
        }
        if extra > 0 {
            lines.resize(visible + 1, String::new());
            lines.push(self.style("2", "─".repeat(w)));
            lines.push(clip(
                &format!(
                    " {}/{}   {}   ·   {}   ·   {} alt ajan   ·   {} token",
                    self.cursor + 1,
                    r.sessions.len(),
                    r.short_id(&selected.log.id),
                    view::model(selected),
                    selected.agents,
                    if selected.usage.count == 0 {
                        "—".into()
                    } else {
                        view::amount(selected.usage.tokens.total)
                    }
                ),
                w,
            ));
            lines.push(clip(
                &format!(" {}", clean(&selected.log.cwd.to_string_lossy())),
                w,
            ));
        }
        lines
    }

    fn usage(&self, r: &Report<'_>, w: usize, h: usize) -> Vec<String> {
        if r.total.count == 0 {
            return vec![" Bu dönemde token kaydı yok. t ile dönemi değiştir.".into()];
        }
        let mut out = Vec::new();
        let t = r.total.tokens;
        if r.api.count > 0 {
            out.push(clip(
                &format!(
                    " Asistan kayıtları {}  ·  Huddlemux API {}",
                    compact(r.subscription.tokens.total),
                    compact(r.api.tokens.total)
                ),
                w,
            ));
        }
        out.push(self.style(
            "1",
            clip(
                &format!(
                    " Toplam {}   ·   Girdi {}   ·   Çıktı {}",
                    view::amount(t.total),
                    view::amount(t.input),
                    view::amount(t.output)
                ),
                w,
            ),
        ));
        out.push(clip(
            &format!(
                " Önbellekten okuma {}   ·   Yazma {}   ·   Alt ajan {}",
                compact(t.read),
                compact(t.write),
                compact(r.total.sub)
            ),
            w,
        ));
        out.push(String::new());
        let row = |name: &str, ratio: f64, tok: &str, sub: &str| {
            let n = w.saturating_sub(65).min(28);
            let fill = (ratio * (n as f64)).round() as usize;
            let bar = format!("{}{}", "━".repeat(fill), "·".repeat(n.saturating_sub(fill)));
            let line = format!(
                " {:<25}  {bar} {:>5.1}%  {:>9}   {:>9}",
                clip(name, 25),
                ratio * 100.0,
                tok,
                sub
            );
            clip(&line, w)
        };
        for (p, stats) in &r.by_provider {
            let frac = stats.tokens.total as f64 / t.total.max(1) as f64;
            out.push(self.style(
                if *p == Provider::Codex {
                    "1;36"
                } else {
                    "1;33"
                },
                row(
                    &p.to_string(),
                    frac,
                    &compact(stats.tokens.total),
                    &compact(stats.sub),
                ),
            ));
        }
        out.push(String::new());
        out.push(self.style(
            "2",
            clip(
                &format!(
                    " {:<25}  {:width$} {:>6}  {:>9}   {:>9}",
                    "MODEL",
                    "",
                    "PAY",
                    "TOPLAM",
                    "ALT AJAN",
                    width = w.saturating_sub(65).min(28)
                ),
                w,
            ),
        ));
        let mut models = r.by_model.iter().collect::<Vec<_>>();
        models.sort_by_key(|(_, s)| std::cmp::Reverse(s.tokens.total));
        let cap = h.saturating_sub(out.len() + 1);
        let start = self.offset.min(models.len().saturating_sub(cap));
        for ((p, m), s) in models.iter().skip(start).take(cap) {
            let fraction = s.tokens.total as f64 / t.total.max(1) as f64;
            let name = if *m == "bilinmiyor" {
                format!("{p} / {m}")
            } else {
                m.to_string()
            };
            out.push(row(
                &name,
                fraction,
                &compact(s.tokens.total),
                &compact(s.sub),
            ));
        }
        out.push(self.style(
            "2",
            clip(
                " B bin  ·  Mn milyon  ·  Mr milyar  ·  Önbellek ve alt ajanlar toplama dahil",
                w,
            ),
        ));
        out
    }
}

const HELP: &str = r#" Oturumlar
   ↑ ↓ / k j      Seçimi taşı          Enter      Devam et
   g / G          İlk / son            d          Ayrıntı
   f              Ara                  Esc        Geri veya aramayı sil
   h              Hook ve ayar kaynakları
   a              Bu klasör / Bu makinedeki tüm konuşmalar
   Tab            Asistan filtresi
   n              Yeni oturum          r          Yenile
   u              Kullanım             t          Bugün / 7g / 30g / tümü
   ?              Yardım               q          Çık

 Komutlar
   /resume [kimlik]      Listeden seç veya bir oturumu aç
   /search metin         Başlık, proje, model veya kimlik ara
   /usage                Token ve kota kayıtlarını gör
   /all veya /here       Tüm makine veya bu klasör
   /api openai           Yeni API konuşması aç
   /acp agy              Yerel ACP sohbeti aç
   /sub claude           Yeni abonelik konuşması aç

 Liste son kayda göre sıralanır ve 4 saniyede bir yenilenir.
 Oturum satırları her zaman konuşmanın tamamını kapsar."#;

// Ignore pasted multi-line text outside the search bar. Pasting cannot launch a session.
#[derive(Default)]
struct Keys {
    pasting: bool,
}
impl Keys {
    fn decode(&mut self, bytes: &[u8]) -> Vec<char> {
        let text = String::from_utf8_lossy(bytes);
        let mut s = text.as_ref();
        let mut keys = Vec::new();
        while let Some(c) = s.chars().next() {
            s = &s[c.len_utf8()..];
            if c == '\x1b' && s.starts_with("[200~") {
                self.pasting = true;
                s = &s[5..];
                continue;
            }
            if c == '\x1b' && s.starts_with("[201~") {
                self.pasting = false;
                s = &s[5..];
                continue;
            }
            if self.pasting {
                continue;
            }
            if c == '\x1b' && (s.starts_with('[') || s.starts_with('O')) {
                let Some(pos) = s[1..].find(|c: char| ('@'..='~').contains(&c)) else {
                    break;
                };
                let seq = &s[1..pos + 2];
                s = &s[pos + 2..];
                match seq {
                    "A" => keys.push('k'),
                    "B" => keys.push('j'),
                    "H" => keys.push('g'),
                    "F" => keys.push('G'),
                    "5~" => keys.push('K'),
                    "6~" => keys.push('J'),
                    _ => {}
                }
            } else {
                keys.push(c)
            }
        }
        keys
    }
}

pub fn pick(data: &mut Index, filter: Filter, days: u32) -> Result<Option<Chat>, String> {
    let mut app = App {
        filter,
        days,
        page: Page::Sessions,
        cursor: 0,
        offset: 0,
        prompt: None,
        note: String::new(),
        diagnostics: Vec::new(),
        color: env::var_os("NO_COLOR").is_none(),
    };
    let mut keys = Keys::default();
    let mut screen = Screen::open().map_err(|e| e.to_string())?;
    let mut anchor: Option<(Provider, String)> = None;
    loop {
        data.refresh();
        let last = Instant::now();
        let mut displayed = app.filter.clone();
        let mut days = app.days;
        let mut r = data.snapshot(&displayed, days, time::now());
        // Keep the report while navigating. Building one walks every token record.
        loop {
            let now = time::now();
            if displayed != app.filter || days != app.days {
                displayed = app.filter.clone();
                days = app.days;
                r = data.snapshot(&displayed, days, now);
            }
            if let Some((provider, id)) = anchor.take()
                && let Some(i) = r
                    .sessions
                    .iter()
                    .position(|s| s.log.connection.provider() == provider && s.log.id == id)
            {
                app.cursor = i
            }
            app.cursor = app.cursor.min(r.sessions.len().saturating_sub(1));
            if app.page == Page::Doctor {
                let (cwd, provider) = r
                    .sessions
                    .get(app.cursor)
                    .map_or((app.filter.dir.as_path(), app.filter.provider), |s| {
                        (s.log.cwd.as_path(), Some(s.log.connection.provider()))
                    });
                let api = r
                    .sessions
                    .get(app.cursor)
                    .map_or(app.filter.api == Some(true), |s| s.log.connection.api());
                app.diagnostics = crate::doctor::report(data, cwd, provider, api);
            }
            let size = terminal::size();
            screen
                .paint(&app.draw(&r, now, size))
                .map_err(|e| e.to_string())?;
            let input = loop {
                let chunk = screen.input().map_err(|e| e.to_string())?;
                if !chunk.is_empty()
                    || last.elapsed() >= Duration::from_secs(4)
                    || terminal::size() != size
                {
                    break chunk;
                }
            };
            let mut refresh = false;
            for k in keys.decode(&input) {
                // Multiple keys may arrive in one read. Resolve Enter against the new filter.
                if (app.prompt.is_none() || matches!(k, '\n' | '\r')) && displayed != app.filter {
                    r = data.snapshot(&app.filter, app.days, now);
                    app.cursor = app.cursor.min(r.sessions.len().saturating_sub(1));
                    displayed = app.filter.clone();
                }
                match app.key(k, &r) {
                    Ok(Action::Stay) => {}
                    Ok(Action::Refresh) => refresh = true,
                    Ok(Action::Quit) => return Ok(None),
                    Ok(Action::Start(chat)) => return Ok(Some(*chat)),
                    Err(e) => app.note = e,
                }
            }
            if refresh || last.elapsed() >= Duration::from_secs(4) {
                if app.filter == displayed {
                    anchor = r
                        .sessions
                        .get(app.cursor)
                        .map(|s| (s.log.connection.provider(), s.log.id.clone()));
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrows_and_untrusted_paste() {
        let mut keys = Keys::default();
        assert_eq!(keys.decode(b"\x1b[B\x1b[Aq"), vec!['j', 'k', 'q']);
        assert!(keys.decode(b"\x1b[200~/new codex\n").is_empty());
        assert_eq!(keys.decode(b"n1\x1b[201~u"), vec!['u']);
    }
}
