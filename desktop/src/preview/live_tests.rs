//! The whole way with a real browser: a small server, a page, a press, an element. Without
//! a browser on this computer there is nothing to test.
use super::{
    engine::{Blocked, Button, Engine, News, Order, Picture, Press, Spot, View, Why},
    faults::Faults,
    find,
    keys::Key,
};
use iced::futures::{StreamExt, channel::mpsc::UnboundedReceiver};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Deneme</title>
<style>*{margin:0}body{background:#fff;font:16px sans-serif}#a{position:absolute;left:20px;top:20px;width:120px;height:40px}
#b{position:absolute;left:20px;top:80px;width:200px;height:30px}#c,#d,#e{position:absolute;left:20px;display:block}
#c{top:140px}#d{top:180px}#e{top:220px}</style>
<button id="a" class="ana dugme" data-testid="kaydet">Kaydet</button><input id="b">
<a id="c" href="https://ornek.invalid/x">Dışarı</a><a id="d" href="/dosya" download>İndir</a>
<a id="e" href="/iki" target="_blank">İki</a>
<script>console.error('Kırık', 7);
a.onclick=()=>{document.body.style.background='#00f'};
b.onkeydown=e=>{if(e.key==='Enter')console.error('yazıldı:'+b.value)};</script>"#;

/// The browser fetches the next page before anybody goes there.
const EARLY: &str = r#"<a id="a" href="/sonra" style="position:absolute;left:0;top:0;width:200px;height:200px">Sonra</a>
<script type="speculationrules">{"prefetch":[{"source":"list","urls":["/sonra"],"eagerness":"immediate"}]}</script>
<script>setTimeout(()=>console.error('hazır'),700)</script>"#;
/// Only in a sandbox this is an error.
const LATER: &str = "<script>try{document.domain=document.domain;console.error('açık')}catch{console.error('kapalı')}
for(let i=0;i<20000;i++)console.error('sel '+i)</script>";

/// Answers until the test is over.
fn server() -> u16 {
    let ear = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ear.local_addr().unwrap().port();
    thread::spawn(move || {
        for mut stream in ear.incoming().flatten() {
            let mut asked = [0; 4096];
            let n = stream.read(&mut asked).unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..n]).into_owned();
            let body = match asked.split(' ').nth(1) {
                Some("/") => PAGE,
                Some("/iki") => "<title>İki</title><p>İkinci sayfa",
                Some("/erken") => EARLY,
                Some("/sonra") => LATER,
                _ => "",
            };
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close";
            let _ = write!(
                stream,
                "{head}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}
fn said(all: &Faults, words: &str) -> bool {
    all.list.iter().any(|fault| fault.words == words)
}
struct Run {
    engine: Engine,
    news: UnboundedReceiver<News>,
    picture: Option<Picture>,
    base: PathBuf,
}
impl Run {
    fn until<T>(&mut self, what: &str, mut take: impl FnMut(&News, &Self) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(40);
        let mut seen = Vec::new();
        while Instant::now() < end {
            let next = iced::futures::FutureExt::now_or_never(self.news.next());
            let Some(news) = next else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            let news = news.unwrap_or_else(|| panic!("{what}: it ended, {seen:?}"));
            if matches!(news, News::Picture) {
                self.picture = self.engine.picture().or(self.picture.take())
            }
            if let Some(own) = take(&news, self) {
                return own;
            }
            seen.push(format!("{news:?}").chars().take(200).collect::<String>())
        }
        panic!("{what} did not come: {seen:#?}")
    }
    fn press(&self, x: f32, y: f32) {
        let at = Spot {
            x,
            y,
            ..Spot::default()
        };
        self.engine.line.send(Order::Move(at));
        for press in [Press::Down, Press::Up] {
            self.engine
                .line
                .send(Order::Press(press, Button::Left, 1, at))
        }
    }
    fn blue(news: &News, own: &Self) -> Option<()> {
        let picture = own
            .picture
            .as_ref()
            .filter(|_| matches!(news, News::Picture))?;
        let (w, h) = picture.mosaic.size();
        let [r, g, b, _] = picture.mosaic.point(w - 10, h - 10);
        (r < 10 && g < 10 && b > 240).then_some(())
    }
}

#[test]
fn a_page_is_seen_used_and_picked_from() {
    let Some(found) = find::for_tests() else {
        eprintln!("skipped: no Chromium on this computer");
        return;
    };
    let base = std::env::temp_dir().join(format!("ortak-preview-{}", std::process::id()));
    let view = View {
        size: (500, 400),
        mobile: false,
        zoom: 1.,
        scale: 1.5,
    };
    let (engine, news) = Engine::with(view, Some(base.clone()), move || vec![found]);
    let mut run = Run {
        engine,
        news,
        picture: None,
        base,
    };
    let home = format!("http://localhost:{}/", server());
    run.engine.line.send(Order::Go(home.clone()));
    run.until("the fault", |news, _| match news {
        News::Faults(all) if said(all, "Kırık 7") => Some(()),
        _ => None,
    });
    // Its pictures have the pixels of the screen.
    let sharp = |own: &Run| {
        let picture = own.picture.as_ref();
        picture.is_some_and(|p| p.mosaic.size() == (750, 600) && p.view == (500., 400.))
    };
    if !sharp(&run) {
        run.until("a picture", |_, own| sharp(own).then_some(()))
    }
    run.press(60., 40.);
    run.until("the blue page", Run::blue);

    run.engine.line.send(Order::Take(60., 40.));
    let (own, picture) = run.until("the element", |news, _| match news {
        News::Taken(own, picture) => Some((own.clone(), picture.clone())),
        _ => None,
    });
    assert_eq!(own.mark.name, "button#a.ana.dugme");
    assert!(
        own.facts().contains("data-testid: kaydet"),
        "{}",
        own.facts()
    );
    let picture = picture.expect("a picture of it");
    assert_eq!(
        picture.dimensions(),
        (228, 108),
        "120 × 40 with room around, at 1.5"
    );

    run.press(100., 95.);
    run.engine.line.send(Order::Type("şeker".into()));
    let enter = Key {
        down: true,
        key: "Enter".into(),
        code: "Enter".into(),
        number: 13,
        text: Some("\r".into()),
        ..Key::default()
    };
    run.engine.line.send(Order::Key(enter));
    run.until("the typed words", |news, _| match news {
        News::Faults(all) if said(all, "yazıldı:şeker") => Some(()),
        _ => None,
    });

    // Another host asks, a download is stopped, and a window of its own opens in place.
    run.press(30., 150.);
    let url = run.until("the question", |news, _| match news {
        News::Leaves(url) => Some(url.clone()),
        _ => None,
    });
    assert_eq!(url, "https://ornek.invalid/x");
    run.press(30., 190.);
    run.until("the stopped download", |news, _| {
        matches!(news, News::Blocked(Blocked::Download)).then_some(())
    });
    run.press(25., 230.);
    let back = run.until("the second page", |news, _| match news {
        News::Place { url, back, .. } if url.ends_with("/iki") => Some(*back),
        _ => None,
    });
    assert!(back);

    // A page that was fetched beforehand gets the sandbox as well, and one that never stops
    // talking comes in few words.
    run.engine.line.send(Order::Go(format!("{home}erken")));
    run.until("the early page", |news, _| match news {
        News::Faults(all) if said(all, "hazır") => Some(()),
        _ => None,
    });
    run.press(50., 50.);
    let (mut told, mut closed) = (0, false);
    run.until("the sandbox and all of the flood", |news, _| match news {
        News::Fresh => {
            (told, closed) = (0, false);
            None
        }
        News::Faults(all) => {
            told += all.count;
            closed |= said(all, "kapalı");
            assert!(all.list.len() <= 60);
            (closed && told > 20_000).then_some(())
        }
        _ => None,
    });

    let base = run.base.clone();
    assert!(base.read_dir().unwrap().count() > 0);
    run.engine.line.send(Order::End);
    let why = run.until("the end", |news, _| match news {
        News::Ended(why) => Some(*why),
        _ => None,
    });
    assert_eq!(why, Why::Gone);
    assert_eq!(base.read_dir().unwrap().count(), 0, "nothing of it stays");
    let _ = std::fs::remove_dir_all(base);
}
