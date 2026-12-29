use super::*;
use crate::preview::engine::{Button, Press, Spot};
use std::cell::RefCell;

/// A browser that only writes down what it is told.
#[derive(Default)]
struct Paper {
    sent: Vec<Value>,
    news: Vec<News>,
    shown: Vec<Picture>,
}
impl Port for &RefCell<Paper> {
    fn send(&mut self, words: String) {
        let words = serde_json::from_str(&words).unwrap();
        self.borrow_mut().sent.push(words)
    }
    fn tell(&mut self, news: News) {
        self.borrow_mut().news.push(news)
    }
    fn show(&mut self, picture: Picture) {
        self.borrow_mut().shown.push(picture)
    }
}
const VIEW: View = View {
    size: (400, 300),
    mobile: false,
    zoom: 1.,
    scale: 1.,
};
struct Set<'a> {
    page: Page<&'a RefCell<Paper>>,
    paper: &'a RefCell<Paper>,
    now: Instant,
}
impl<'a> Set<'a> {
    /// With a page that is ready.
    fn new(paper: &'a RefCell<Paper>) -> Self {
        let mut own = Self {
            page: Page::new(paper, VIEW),
            paper,
            now: Instant::now(),
        };
        own.page.begin();
        let list = json!({"targetInfos": [{"type": "browser"}, {"type": "page", "targetId": "P"}]});
        own.reply("Target.getTargets", list);
        own.reply("Target.attachToTarget", json!({"sessionId": "S"}));
        own.paper.borrow_mut().news.clear();
        own
    }
    fn order(&mut self, order: Order) {
        self.page.order(order, self.now)
    }
    fn sent(&self, method: &str) -> Vec<Value> {
        let paper = self.paper.borrow();
        let own = paper.sent.iter().filter(|call| call["method"] == method);
        own.map(|call| call["params"].clone()).collect()
    }
    /// Answers the last call of this name.
    fn reply(&mut self, method: &str, result: Value) {
        let id = {
            let paper = self.paper.borrow();
            let last = paper.sent.iter().rfind(|call| call["method"] == method);
            last.unwrap_or_else(|| panic!("{method} was not asked"))["id"].clone()
        };
        let words = json!({"id": id, "result": result}).to_string();
        self.page.heard(&words, self.now)
    }
    fn says(&mut self, method: &str, params: Value) {
        let words = json!({"method": method, "params": params, "sessionId": "S"}).to_string();
        self.page.heard(&words, self.now)
    }
    fn wait(&mut self, ms: u64) -> bool {
        self.now += Duration::from_millis(ms);
        self.page.tick(self.now)
    }
    fn news(&self) -> String {
        let mut paper = self.paper.borrow_mut();
        let all: Vec<_> = paper
            .news
            .drain(..)
            .map(|news| format!("{news:?}"))
            .collect();
        all.join("\n")
    }
    /// A document that was let in and is shown.
    fn arrives(&mut self, url: &str) {
        let head = json!({"requestId": "r", "frameId": "P", "networkId": url,
            "request": {"url": url}, "responseStatusCode": 200, "responseHeaders": []});
        self.says("Fetch.requestPaused", head);
        let frame = json!({"id": "P", "url": url, "loaderId": url});
        self.says("Page.frameNavigated", json!({"frame": frame}))
    }
    fn asked(&mut self, url: &str) {
        let request = json!({"requestId": url, "frameId": "P", "request": {"url": url}});
        self.says("Fetch.requestPaused", request)
    }
}
fn photo(kind: ImageFormat, shade: u8) -> String {
    let picture = image::RgbImage::from_pixel(8, 6, image::Rgb([shade; 3]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, kind).unwrap();
    let mut words = String::new();
    huddlemux_core::picture::encode(bytes.get_ref(), &mut words);
    words
}

#[test]
fn the_guards_stand_before_the_first_address() {
    let paper = RefCell::default();
    let mut set = Set {
        page: Page::new(&paper, VIEW),
        paper: &paper,
        now: Instant::now(),
    };
    set.page.begin();
    set.order(Order::Go("http://localhost:5173/".into()));
    assert!(
        set.sent("Page.navigate").is_empty(),
        "nothing opens without them"
    );
    // The panel has got its size while the browser was starting.
    let view = View {
        size: (640, 480),
        ..VIEW
    };
    set.order(Order::View(view));
    set.reply(
        "Target.getTargets",
        json!({"targetInfos": [{"type": "page", "targetId": "P"}]}),
    );
    set.reply("Target.attachToTarget", json!({"sessionId": "S"}));
    let names: Vec<_> = paper
        .borrow()
        .sent
        .iter()
        .map(|c| c["method"].clone())
        .collect();
    let at = |name: &str| {
        names
            .iter()
            .position(|own| own == name)
            .unwrap_or(usize::MAX)
    };
    for guard in [
        "Browser.setDownloadBehavior",
        "Browser.grantPermissions",
        "Page.addScriptToEvaluateOnNewDocument",
        "Runtime.addBinding",
        "Fetch.enable",
        "Page.setInterceptFileChooserDialog",
        "Network.setBypassServiceWorker",
    ] {
        assert!(at(guard) < at("Page.navigate"), "{guard}");
    }
    assert_eq!(
        set.sent("Browser.setDownloadBehavior")[0]["behavior"],
        "deny"
    );
    assert_eq!(
        set.sent("Page.navigate")[0]["url"],
        "http://localhost:5173/"
    );
    assert_eq!(
        set.sent("Emulation.setDeviceMetricsOverride")[0]["width"],
        640
    );
}

#[test]
fn only_this_computer_opens_without_a_question() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    set.asked("http://127.0.0.1:3000/a");
    assert_eq!(set.sent("Fetch.continueRequest").len(), 1);
    set.asked("https://ornek.com/oturum");
    assert_eq!(set.sent("Fetch.failRequest")[0]["errorReason"], "Aborted");
    assert!(set.news().contains("Leaves(\"https://ornek.com/oturum\")"));
    set.order(Order::Allow("ornek.com".into()));
    set.asked("https://ornek.com/oturum");
    assert_eq!(set.sent("Fetch.continueRequest").len(), 2);
    set.asked("https://alt.ornek.com/");
    set.asked("file:///etc/passwd");
    set.asked("http://localhost@ornek.org/");
    assert_eq!(set.sent("Fetch.failRequest").len(), 4);
    assert_eq!(set.sent("Fetch.continueRequest").len(), 2);
}

#[test]
fn every_document_gets_the_sandbox_or_does_not_come() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let arrives = |status: u64, head: Value| {
        json!({"requestId": "r", "frameId": "P", "request": {"url": "http://localhost/"},
            "responseStatusCode": status, "responseHeaders": head})
    };
    let head = json!([{"name": "Content-Type", "value": "text/html"},
        {"name": "Content-Encoding", "value": "gzip"}, {"name": "content-length", "value": "9"}]);
    set.says("Fetch.requestPaused", arrives(200, head.clone()));
    assert!(set.sent("Fetch.continueRequest").is_empty());
    set.reply(
        "Fetch.getResponseBody",
        json!({"body": "<p>ş", "base64Encoded": false}),
    );
    let own = &set.sent("Fetch.fulfillRequest")[0];
    assert_eq!(
        wire::bytes(own["body"].as_str().unwrap()).unwrap(),
        "<p>ş".as_bytes()
    );
    let names: Vec<_> = own["responseHeaders"].as_array().unwrap().iter().collect();
    assert_eq!(names.len(), 2);
    let rules = names[1]["value"].as_str().unwrap();
    assert!(names[1]["name"] == "Content-Security-Policy" && rules.starts_with("sandbox "));
    for never in ["allow-popups", "allow-downloads", "allow-top-navigation"] {
        assert!(!rules.contains(never), "{never}");
    }
    // Without its text there is nothing to put the sandbox on.
    set.says("Fetch.requestPaused", arrives(200, head));
    let id = set.paper.borrow().sent.last().unwrap()["id"].clone();
    let broken = json!({"id": id, "error": {"message": "no"}}).to_string();
    set.page.heard(&broken, set.now);
    assert_eq!(set.sent("Fetch.fulfillRequest").len(), 1);
    assert_eq!(set.sent("Fetch.failRequest").len(), 1);
}

#[test]
fn a_file_is_not_saved_and_that_is_said() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let file = |name: &str, value: &str| {
        json!({"requestId": "r", "frameId": "P", "request": {"url": "http://localhost/"},
            "responseStatusCode": 200, "responseHeaders": [{"name": name, "value": value}]})
    };
    for (name, value) in [
        ("Content-Disposition", "Attachment; filename=a.html"),
        ("Content-Type", "application/zip"),
        ("content-type", "application/octet-stream; a=b"),
    ] {
        set.says("Fetch.requestPaused", file(name, value));
        assert_eq!(set.news().matches("Download").count(), 1);
        set.wait(0);
        set.wait(1000);
    }
    assert_eq!(set.sent("Fetch.failRequest").len(), 3);
    for value in [
        "text/html",
        "application/json",
        "image/svg+xml",
        "application/xhtml+xml",
        "",
    ] {
        set.says("Fetch.requestPaused", file("content-type", value))
    }
    assert_eq!(set.sent("Fetch.getResponseBody").len(), 5);
}

#[test]
fn a_server_cannot_send_the_page_to_a_program() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let turn = |to: &str| {
        json!({"requestId": to, "frameId": "P", "request": {"url": "http://localhost/"},
            "responseStatusCode": 302, "responseHeaders": [{"name": "location", "value": to}]})
    };
    for fine in ["/a", "b?c=d:e", "http://ornek.com", " ht\ttps://ornek.com"] {
        set.says("Fetch.requestPaused", turn(fine))
    }
    assert_eq!(set.sent("Fetch.continueRequest").len(), 4);
    // The browser reads over a tab in the middle and over signs before it.
    let bad = [
        "steam://run/1",
        "mail\tto:a@b.c",
        "\u{1}ms-settings:x",
        "file:///a",
    ];
    for bad in bad {
        set.says("Fetch.requestPaused", turn(bad))
    }
    assert_eq!(set.sent("Fetch.continueRequest").len(), 4);
    assert_eq!(set.sent("Fetch.failRequest").len(), 4);
    assert_eq!(set.news().matches("Program").count(), 1, "not one for each");
    set.wait(0);
    set.wait(1000);
    set.says("Fetch.requestPaused", turn("steam://run/1"));
    assert_eq!(set.news().matches("Program").count(), 1);
}

#[test]
fn a_page_without_an_origin_or_without_an_end_does_not_come() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let came = |name: &str, value: &str| {
        json!({"requestId": value, "frameId": "P", "networkId": "L",
            "request": {"url": "http://localhost/"}, "responseStatusCode": 200,
            "responseHeaders": [{"name": name, "value": value}]})
    };
    let policy = "Content-Security-Policy";
    for fine in [
        "default-src 'self'",
        "a; Sandbox allow-scripts Allow-Same-Origin",
    ] {
        set.says("Fetch.requestPaused", came(policy, fine))
    }
    set.says("Fetch.requestPaused", came("content-length", "70000"));
    assert_eq!(set.sent("Fetch.getResponseBody").len(), 3);
    for bad in [
        "sandbox",
        "img-src *;  SANDBOX allow-scripts",
        "a b, sandbox allow-forms",
    ] {
        set.says("Fetch.requestPaused", came(policy, bad))
    }
    set.says("Fetch.requestPaused", came("Content-Length", "99000000"));
    assert_eq!(set.sent("Fetch.getResponseBody").len(), 3);
    assert_eq!(set.sent("Fetch.failRequest").len(), 4);
}

#[test]
fn a_document_that_was_fetched_before_goes_through_the_guard() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let came =
        |url: &str, loader: &str| json!({"frame": {"id": "P", "url": url, "loaderId": loader}});
    set.arrives("http://localhost/");
    assert!(set.sent("Page.navigate").is_empty());
    // Nobody has seen this one on its way.
    set.says("Page.frameNavigated", came("http://localhost/iki", "L2"));
    assert_eq!(set.sent("Page.navigate")[0]["url"], "http://localhost/iki");
    assert!(!set.news().contains("Leaves"));
    set.says("Page.frameNavigated", came("https://ornek.com/", "L3"));
    assert_eq!(set.sent("Page.navigate")[1]["url"], "about:blank");
    assert!(set.news().contains("Leaves(\"https://ornek.com/\")"));
}

#[test]
fn the_pointer_does_not_lag_behind() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let at = |x: f32| Spot {
        x,
        ..Spot::default()
    };
    (0..5).for_each(|x| set.order(Order::Move(at(x as f32))));
    assert_eq!(set.sent("Input.dispatchMouseEvent").len(), 1);
    set.reply("Input.dispatchMouseEvent", json!({}));
    let all = set.sent("Input.dispatchMouseEvent");
    assert_eq!((all.len(), &all[1]["x"]), (2, &json!(4.0)));
    set.order(Order::Move(at(7.)));
    set.order(Order::Press(Press::Down, Button::Left, 1, at(7.)));
    let all = set.sent("Input.dispatchMouseEvent");
    let kinds: Vec<_> = all[2..].iter().map(|call| call["type"].clone()).collect();
    assert_eq!(kinds, ["mouseMoved", "mousePressed"]);
    for _ in 0..3 {
        set.order(Order::Wheel(at(1.), 0., 40.))
    }
    set.reply("Input.dispatchMouseEvent", json!({}));
    let all = set.sent("Input.dispatchMouseEvent");
    assert_eq!(
        all.last().unwrap()["deltaY"],
        80.0,
        "nothing of the wheel is lost"
    );
}

#[test]
fn a_resting_page_gets_one_sharp_picture() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let cast = |data: String| {
        json!({"sessionId": 5, "data": data,
            "metadata": {"deviceWidth": 400, "deviceHeight": 300}})
    };
    set.says("Page.screencastFrame", cast(photo(ImageFormat::Jpeg, 9)));
    assert_eq!(set.sent("Page.captureScreenshot").len(), 1);
    assert!(paper.borrow().shown.is_empty());
    set.reply(
        "Page.captureScreenshot",
        json!({"data": photo(ImageFormat::Png, 9)}),
    );
    assert_eq!(paper.borrow().shown.len(), 1);
    assert_eq!(paper.borrow().shown[0].view, (400., 300.));
    set.wait(40);
    assert_eq!(set.sent("Page.screencastFrameAck").len(), 1);
    set.says("Page.screencastFrame", cast(photo(ImageFormat::Jpeg, 9)));
    set.wait(2000);
    assert_eq!(
        set.sent("Page.captureScreenshot").len(),
        1,
        "it is the same page"
    );
    // No picture came: the photo is better than nothing.
    set.says("Page.screencastFrame", cast(photo(ImageFormat::Jpeg, 200)));
    set.reply("Page.captureScreenshot", json!({}));
    assert_eq!(paper.borrow().shown.len(), 2);
}

#[test]
fn a_hidden_page_rests_and_ends_after_a_while() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    set.order(Order::Rest(true));
    assert_eq!(set.sent("Page.setWebLifecycleState")[0]["state"], "frozen");
    assert!(set.wait(60_000));
    set.order(Order::Rest(false));
    assert_eq!(set.sent("Page.setWebLifecycleState")[1]["state"], "active");
    set.order(Order::Rest(true));
    assert!(set.wait(299_000) && !set.wait(2000));
}

#[test]
fn a_size_counts_when_it_stays() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    for width in [410, 420, 430] {
        let size = (width, 300);
        set.order(Order::View(View { size, ..VIEW }));
        set.wait(60);
    }
    let size = "Emulation.setDeviceMetricsOverride";
    assert_eq!(set.sent(size).len(), 1);
    set.wait(200);
    assert_eq!(set.sent(size).last().unwrap()["width"], 430);
    set.order(Order::View(View {
        size: (430, 300),
        ..VIEW
    }));
    assert!(set.page.next().is_none());
}

#[test]
fn what_the_page_does_becomes_news() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    set.arrives("http://localhost/a");
    set.wait(0);
    let id = set.paper.borrow().sent.last().unwrap()["id"].clone();
    let busy = json!({"id": id, "error": {"message": "Not attached to an active page"}});
    set.page.heard(&busy.to_string(), set.now);
    set.wait(100);
    assert_eq!(
        set.sent("Page.getNavigationHistory").len(),
        2,
        "it asks once more"
    );
    let list = json!({"currentIndex": 1, "entries": [
        {"id": 1, "url": "about:blank"}, {"id": 2, "url": "http://localhost/a"},
        {"id": 3, "url": "http://localhost/b"}]});
    set.reply("Page.getNavigationHistory", list.clone());
    let news = set.news();
    assert!(
        news.contains("Fresh") && news.contains("back: false, forward: true"),
        "{news}"
    );
    set.order(Order::Walk(false));
    set.reply("Page.getNavigationHistory", list.clone());
    assert!(
        set.sent("Page.navigateToHistoryEntry").is_empty(),
        "no way to the empty page"
    );
    set.order(Order::Walk(true));
    set.reply("Page.getNavigationHistory", list);
    assert_eq!(set.sent("Page.navigateToHistoryEntry")[0]["entryId"], 3);
    let gone = json!({"frame": {"id": "P", "url": "chrome-error://chromewebdata/",
        "unreachableUrl": "http://localhost:1/"}});
    set.says("Page.frameNavigated", gone);
    assert!(set.news().contains("Failed(\"\")"));
    let ask = |kind: &str| json!({"type": kind, "message": "Emin misin?"});
    set.says("Page.javascriptDialogOpening", ask("beforeunload"));
    assert_eq!(set.sent("Page.handleJavaScriptDialog")[0]["accept"], true);
    set.says("Page.javascriptDialogOpening", ask("alert"));
    set.says("Page.javascriptDialogOpening", ask("confirm"));
    let news = set.news();
    assert!(
        news.contains("Asks(false") && news.contains("Asks(true"),
        "{news}"
    );
}

#[test]
fn a_second_window_ends_at_once() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    let born = |id: &str| {
        json!({"method": "Target.targetCreated",
            "params": {"targetInfo": {"type": "page", "targetId": id}}})
        .to_string()
    };
    set.page.heard(&born("P"), set.now);
    assert!(set.sent("Target.closeTarget").is_empty());
    set.page.heard(&born("Q"), set.now);
    assert_eq!(set.sent("Target.closeTarget")[0]["targetId"], "Q");
    let gone = |id: &str| {
        json!({"method": "Target.targetDestroyed", "params": {"targetId": id}}).to_string()
    };
    set.page.heard(&gone("Q"), set.now);
    assert!(!set.page.over());
    set.page.heard(&gone("P"), set.now);
    assert!(set.page.over());
}

#[test]
fn an_element_comes_with_its_picture() {
    let paper = RefCell::default();
    let mut set = Set::new(&paper);
    set.says(
        "Runtime.executionContextCreated",
        json!({"context": {"id": 7, "name": WORLD,
        "auxData": {"frameId": "P"}}}),
    );
    set.order(Order::Take(20., 30.));
    assert_eq!(set.sent("Runtime.evaluate")[0]["contextId"], 7);
    let seen = json!({"name": "button", "x": 50, "y": 50, "w": 100, "h": 100});
    set.reply("Runtime.evaluate", json!({"result": {"value": seen}}));
    assert!(set.sent("Runtime.evaluate")[1]["contextId"].is_null());
    set.reply(
        "Runtime.evaluate",
        json!({"result": {"value": {"file": "/a.tsx:1"}}}),
    );
    set.reply(
        "Page.captureScreenshot",
        json!({"data": photo(ImageFormat::Png, 1)}),
    );
    let paper = paper.borrow();
    let Some(News::Taken(own, Some(picture))) = paper.news.last() else {
        panic!("{:?}", paper.news)
    };
    assert!(own.facts().contains("Kaynak dosya: /a.tsx:1"));
    assert!(picture.width() < 8 && picture.height() < 6);
}
