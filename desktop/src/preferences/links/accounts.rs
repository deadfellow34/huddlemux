//! The further accounts of Claude Code and Codex, below the programs: how each stands, how to
//! sign in, and what can be done with it. Without one there is only the button that adds it.
use super::{GAP, MARK, RIM, ROW};
use crate::{
    accounts::{Act, connection},
    app::App,
    bleed::bleed,
    kit::{Act as Step, Look, command, heading, mark_in, notice, press, sheet, steps, tip},
    lang::text,
    layer::focusable,
    terminal,
    theme::{Ink, control},
    view::{El, glyph, small},
};
use huddlemux_core::{
    accounts::{Entry, Way, words},
    allowance::Owner,
    connection::Connection,
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    widget::{button, column, container, row, tooltip::Position},
};

impl App {
    /// Whether the page has a part for them. If not, the button stands over the programs.
    pub(super) fn has_accounts(&self) -> bool {
        let known = self.extra.accounts.known();
        known.open().next().is_some() || !known.trouble.is_empty()
    }
    pub(super) fn add_account(&self) -> Option<El<'_>> {
        let any = !self.account_kinds().is_empty();
        any.then(|| {
            let face = press("Hesap ekle", Look::Plain, Some(Act::Add.into()));
            let hint = "Claude Code veya Codex’i ikinci bir hesapla da kullan";
            bleed(tip(face, hint, Position::Bottom), 8.)
        })
    }
    pub(super) fn account_list(&self, c: Ink) -> Option<El<'_>> {
        if !self.has_accounts() {
            return None;
        }
        let known = self.extra.accounts.known();
        let title = container(heading("Diğer hesaplar", c)).width(Fill);
        let head = row![title, self.add_account()].align_y(Center);
        let trouble = &known.trouble;
        let trouble = (!trouble.is_empty()).then(|| notice("warn", c.red, trouble.as_str(), c));
        let rows: Vec<_> = known.open().map(|e| self.account_row(e, c)).collect();
        let rows = (!rows.is_empty()).then(|| sheet(rows, Padding::ZERO, c));
        Some(column![head, trouble, rows].spacing(8).into())
    }
    fn account_row<'a>(&'a self, e: &'a Entry, c: Ink) -> El<'a> {
        let (owner, own) = ((e.provider, e.id), &self.extra.accounts);
        let open = own.shown == Some(owner);
        let msg = Act::Show(owner);
        let name = text(e.name.as_str()).size(14).color(c.fg);
        let line = row![
            container(mark_in(e.provider, MARK, c.provider(e.provider))).center_x(MARK),
            column![name, self.account_state(e, c)]
                .spacing(2)
                .width(Fill),
            self.account_next(owner, e.trouble.is_some(), open),
            glyph(if open { "less" } else { "down" }, c.muted, 16.)
        ]
        .spacing(GAP)
        .align_y(Center);
        let face = button(line)
            .width(Fill)
            .padding(ROW)
            .on_press(msg.clone().into())
            .style(|theme, status| control(theme, status, false));
        let head = container(focusable(face.into(), msg.into())).padding(RIM);
        let body = open.then(|| {
            let inset = Padding::ZERO.left(RIM + ROW[1] + MARK + GAP);
            let inset = inset.right(RIM + ROW[1]).bottom(16);
            container(self.account_detail(e, c)).padding(inset)
        });
        column![head, body].into()
    }
    /// Which assistant it is of, and how its sign-in stands.
    fn account_state<'a>(&'a self, e: &'a Entry, c: Ink) -> El<'a> {
        let (owner, own) = ((e.provider, e.id), &self.extra.accounts);
        let title = super::title(connection(e.provider));
        if let Some(why) = e.trouble {
            return small(why, c.gold);
        }
        if own.asks.contains(&owner) {
            return small(format!("{title}, denetleniyor…"), c.provider(e.provider));
        }
        match own.proofs.get(&owner) {
            None => small(format!("{title}, girişi henüz denetlenmedi"), c.muted),
            Some(proof) => match &proof.found {
                Ok(()) => {
                    let when = time::ago(time::now() - proof.at);
                    small(format!("{title}, girişi hazır, {when} denetlendi"), c.muted)
                }
                Err(why) => small(format!("{title}: {why}"), c.gold),
            },
        }
    }
    fn signed(&self, owner: Owner) -> bool {
        let proof = self.extra.accounts.proofs.get(&owner);
        proof.is_some_and(|proof| proof.found.is_ok())
    }
    /// The next step of a row that is folded.
    fn account_next(&self, owner: Owner, broken: bool, open: bool) -> Option<El<'_>> {
        if broken || open || self.extra.accounts.asks.contains(&owner) {
            return None;
        }
        let (words, act) = match self.signed(owner) {
            true => ("Sohbet aç", Act::Begin(owner)),
            false => ("Denetle", Act::Check(owner)),
        };
        Some(press(words, Look::Outline, Some(act.into())))
    }
    fn account_detail<'a>(&'a self, e: &'a Entry, c: Ink) -> El<'a> {
        let (owner, own) = ((e.provider, e.id), &self.extra.accounts);
        let (signed, asks) = (self.signed(owner), own.asks.contains(&owner));
        let fine = e.trouble.is_none();
        let check = |words| {
            let act = (!asks).then(|| Act::Check(owner).into());
            press(words, Look::Outline, act)
        };
        let begin = (fine && !signed).then(|| {
            let step = "Giriş yap. Tarayıcıda bu hesabı seç";
            steps(
                [
                    (step, Step::Below(self.account_login(owner, c))),
                    (
                        "Giriş bitince denetle",
                        Step::Beside(check("Girişi denetle")),
                    ),
                ],
                c,
            )
        });
        let shares = own.shares.get(&owner).filter(|words| !words.is_empty());
        let shares = shares.map(|words| small(words.as_str(), c.muted));
        let conn = connection(e.provider);
        let acts = row![
            (fine && signed).then(|| press(
                "Sohbet aç",
                Look::Outline,
                Some(Act::Begin(owner).into())
            )),
            (fine && signed).then(|| check("Yeniden denetle")),
            press(
                "Adını değiştir",
                Look::Outline,
                Some(Act::Rename(owner).into())
            ),
            fine.then(|| press("Çıkış yap", Look::Outline, Some(Act::SignOut(owner).into()))),
            press("Kaldır", Look::Danger, Some(Act::Remove(owner).into()))
        ];
        let acts = acts.spacing(8).wrap().vertical_spacing(8);
        let note = missing(conn, self, c);
        column![begin, note, shares, acts].spacing(12).into()
    }
    /// The assistant signs in by itself: in a terminal that opens here, or with a line for
    /// one.
    fn account_login(&self, owner: Owner, c: Ink) -> El<'_> {
        let way = words(owner.0, Way::In);
        let shelf = self.extra.accounts.known().shelf.as_ref();
        let line = shelf.and_then(|shelf| shelf.line(owner.0, owner.1, way));
        let line = line.map(|line| command(line, true, c));
        let run = terminal::offered().then(|| {
            let act = Act::SignIn(owner).into();
            press("Terminalde giriş yap", Look::Outline, Some(act))
        });
        column![line, run].spacing(8).into()
    }
}
/// The program itself is not here any more.
fn missing(conn: Connection, app: &App, c: Ink) -> Option<El<'static>> {
    let gone = app.extra.accounts.known.is_some() && !app.diagnostics.installed(conn);
    let looked = app.diagnostics.row(conn, &app.current().chat.cwd).is_some();
    (gone && looked).then(|| small("Bu hesabın programı kurulu değil.", c.gold))
}
