//! The page in the browser: what is asked of it and what it answers. It knows no threads
//! and no sockets, so its tests need no browser.
//!
//! Every document goes through here before the browser shows it. Only addresses of this
//! computer, and hosts the user said yes to, may take the place of the page. Each gets a
//! sandbox that has no windows of its own, no downloads and no way to other programs.
mod guard;
mod input;

pub use input::Hand;

use super::{
    element,
    engine::{Blocked, News, Order, Picture, Port, View},
    faults::{Fault, Faults},
    pace::{Pace, Photo},
    wire::{self, Heard},
};
use crate::mosaic::Mosaic;
use image::{ImageFormat, RgbaImage};
use input::Input;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

/// The world of our own scripts, which the page cannot reach.
const WORLD: &str = "huddlemux";
/// What they call when they have stopped something.
const TOLD: &str = "huddlemuxTold";
const GUARD: &str = include_str!("guard.js");
/// A page nobody looks at ends after this long. Its address is kept by the window.
const REST: Duration = Duration::from_secs(5 * 60);
/// The browser does not answer about its history while it changes from page to page.
const AGAIN: Duration = Duration::from_millis(60);
/// Somebody is still drawing the panel wider.
const SETTLE: Duration = Duration::from_millis(140);
/// So long the faults of the page are gathered. In a loop it has thousands in a second.
const GATHER: Duration = Duration::from_millis(100);
/// A page that tries the same for ever says so only once in this time.
const OFTEN: Duration = Duration::from_millis(500);

/// What a call was for.
enum Wait {
    Nothing,
    Pages,
    Joined,
    Opened,
    Places(Option<bool>),
    /// The document of a request, with its status and the head of its answer.
    Body(String, u64, Value),
    Shot(For, Instant),
    Look,
    Hand,
    /// All about an element, and after that where it comes from.
    Facts(f32, f32),
    Source(Box<Value>),
    Words(bool),
    Input(input::Kind),
}
enum For {
    /// The page rests, so it is drawn sharp.
    Rest,
    Message,
    Element(Box<element::Element>),
}
pub struct Page<P> {
    port: P,
    count: u64,
    waits: HashMap<u64, Wait>,
    session: Option<String>,
    /// The browser calls the page and its first frame by the same name.
    own: String,
    world: Option<i64>,
    wanted: Option<String>,
    url: String,
    allowed: HashSet<String>,
    view: View,
    /// Another size, as soon as it stays.
    resized: Option<(View, Instant)>,
    pace: Pace,
    last: Option<Picture>,
    /// A photo that was passed over for a sharp picture.
    held: Option<(String, (f32, f32))>,
    cast: Option<i64>,
    input: Input,
    asleep: Option<Instant>,
    /// When to ask where in its history the page is, and how often that went wrong.
    moved: Option<Instant>,
    tries: u32,
    /// The scale of the screen when the browser began. It has that one by itself.
    born: f32,
    /// The last word of the network about a document that did not come.
    trouble: String,
    /// What the console said since the window was last told, and when it hears of it.
    faults: Faults,
    due: Option<Instant>,
    /// Something was stopped, and since when the window knows that.
    blocked: Option<Option<Instant>>,
    /// The documents that came through the guard, by the name of their loader.
    passed: VecDeque<String>,
    /// One that did not, and was asked for again.
    again: Option<String>,
    over: bool,
}
impl<P: Port> Page<P> {
    pub fn new(port: P, view: View) -> Self {
        Self {
            port,
            count: 0,
            waits: HashMap::new(),
            session: None,
            own: String::new(),
            world: None,
            wanted: None,
            url: String::new(),
            allowed: HashSet::new(),
            view,
            resized: None,
            pace: Pace::default(),
            last: None,
            held: None,
            cast: None,
            input: Input::default(),
            asleep: None,
            moved: None,
            tries: 0,
            born: view.scale,
            trouble: String::new(),
            faults: Faults::default(),
            due: None,
            blocked: None,
            passed: VecDeque::new(),
            again: None,
            over: false,
        }
    }
    pub fn port(&mut self) -> &mut P {
        &mut self.port
    }
    /// The page is gone for good.
    pub fn over(&self) -> bool {
        self.over
    }
    fn send(&mut self, session: Option<String>, method: &str, params: Value, wait: Wait) {
        self.count += 1;
        let words = wire::call(self.count, session.as_deref(), method, params);
        if !matches!(wait, Wait::Nothing) {
            self.waits.insert(self.count, wait);
        }
        self.port.send(words)
    }
    fn ask(&mut self, method: &str, params: Value, wait: Wait) {
        if let Some(session) = self.session.clone() {
            self.send(Some(session), method, params, wait)
        }
    }
    fn call(&mut self, method: &str, params: Value) {
        self.ask(method, params, Wait::Nothing)
    }
    fn browser(&mut self, method: &str, params: Value, wait: Wait) {
        self.send(None, method, params, wait)
    }
    pub fn begin(&mut self) {
        self.browser("Target.getTargets", json!({}), Wait::Pages)
    }
    pub fn farewell(&mut self) {
        self.browser("Browser.close", json!({}), Wait::Nothing)
    }
    /// The page is there. Everything that keeps it in its place comes before its address.
    fn joined(&mut self) {
        let none = || Wait::Nothing;
        let deny = json!({"behavior": "deny", "eventsEnabled": false});
        self.browser("Browser.setDownloadBehavior", deny, none());
        // Those that are not in the list are refused without a question.
        let list = json!({"permissions": []});
        self.browser("Browser.grantPermissions", list, none());
        self.browser(
            "Target.setDiscoverTargets",
            json!({"discover": true}),
            none(),
        );
        for domain in ["Page", "Runtime", "Log", "Inspector"] {
            self.call(&format!("{domain}.enable"), json!({}))
        }
        // Nobody asks for what the page has loaded, so none of it is kept.
        let little = json!({"maxTotalBufferSize": 100_000, "maxResourceBufferSize": 10_000});
        self.call("Network.enable", little);
        // A worker of the page would answer in our place, and without the sandbox.
        self.call("Network.setBypassServiceWorker", json!({"bypass": true}));
        self.call(
            "Page.setInterceptFileChooserDialog",
            json!({"enabled": true}),
        );
        // A page that is made ready before somebody goes there would pass the guard by.
        self.call("Page.setPrerenderingAllowed", json!({"isAllowed": false}));
        let told = json!({"name": TOLD, "executionContextName": WORLD});
        self.call("Runtime.addBinding", told);
        let guard = json!({"source": GUARD, "worldName": WORLD, "runImmediately": true});
        self.call("Page.addScriptToEvaluateOnNewDocument", guard);
        self.call("Fetch.enable", guard::watch());
        // The panel may have got its size while the browser was starting.
        self.resize(self.resized.map_or(self.view, |(view, _)| view));
        if self.asleep.is_some() {
            self.freeze(true)
        }
        if let Some(url) = self.wanted.take() {
            self.go(&url)
        }
    }
    fn go(&mut self, url: &str) {
        match self.session {
            Some(_) => self.ask("Page.navigate", json!({"url": url}), Wait::Opened),
            None => self.wanted = Some(url.to_owned()),
        }
    }
    fn resize(&mut self, view: View) {
        (self.view, self.resized) = (view, None);
        let (width, height) = view.size;
        // Only the scale it began with makes its photos sharp. After a move to another
        // screen the pictures of the resting page still are.
        let scale = if view.scale == self.born {
            0.
        } else {
            view.scale
        };
        let size = json!({
            "width": width, "height": height,
            "deviceScaleFactor": scale, "mobile": view.mobile,
        });
        self.call("Emulation.setDeviceMetricsOverride", size);
        self.pace.again();
        self.cast()
    }
    /// Asks for a photo after every change.
    fn cast(&mut self) {
        if self.asleep.is_some() {
            return;
        }
        let by = self.view.zoom * self.view.scale;
        let pixels = |side: u32| ((side as f32 * by).round() as u32).max(1);
        let (width, height) = (pixels(self.view.size.0), pixels(self.view.size.1));
        let cast = json!({
            "format": "jpeg", "quality": 86, "everyNthFrame": 1,
            "maxWidth": width, "maxHeight": height,
        });
        self.call("Page.startScreencast", cast)
    }
    fn freeze(&mut self, on: bool) {
        if on {
            self.call("Page.stopScreencast", json!({}));
        }
        let state = if on { "frozen" } else { "active" };
        self.call("Page.setWebLifecycleState", json!({"state": state}));
        if !on {
            self.pace.again();
            self.cast()
        }
    }
    pub fn order(&mut self, order: Order, now: Instant) {
        match order {
            Order::Go(url) => self.go(&url),
            Order::Allow(host) => {
                self.allowed.insert(host);
            }
            Order::Walk(on) => {
                let ask = Wait::Places(Some(on));
                self.ask("Page.getNavigationHistory", json!({}), ask)
            }
            Order::Reload => self.call("Page.reload", json!({"ignoreCache": true})),
            Order::Stop => self.call("Page.stopLoading", json!({})),
            Order::View(view) if view == self.view => self.resized = None,
            Order::View(view) => {
                let since = self.resized.map_or(now, |(old, at)| match old == view {
                    true => at,
                    false => now,
                });
                self.resized = Some((view, since))
            }
            Order::Look(x, y) => {
                if let Some((x, y)) = self.input.look.offer((x, y)) {
                    self.look(x, y)
                }
            }
            Order::Take(x, y) => self.probe(x, y, true, Wait::Facts(x, y)),
            Order::Shot => self.shoot(For::Message, now),
            Order::Answer(yes) => {
                self.call("Page.handleJavaScriptDialog", json!({"accept": yes}));
            }
            Order::Rest(on) if on == self.asleep.is_some() => {}
            Order::Rest(on) => {
                self.asleep = on.then_some(now);
                self.freeze(on)
            }
            Order::Copy(cut) => {
                let ask = self.own_script(input::MARKED);
                self.ask("Runtime.evaluate", ask, Wait::Words(cut))
            }
            Order::End => self.over = true,
            order => self.touch(order),
        }
    }
    /// A script in our own world, or in that of the page while there is none.
    fn own_script(&self, script: &str) -> Value {
        let mut ask = json!({"expression": script, "returnByValue": true, "timeout": 1500});
        if let Some(world) = self.world {
            ask["contextId"] = world.into()
        }
        ask
    }
    fn probe(&mut self, x: f32, y: f32, whole: bool, wait: Wait) {
        let ask = self.own_script(&element::probe(x, y, whole));
        self.ask("Runtime.evaluate", ask, wait)
    }
    fn look(&mut self, x: f32, y: f32) {
        self.probe(x, y, false, Wait::Look)
    }
    fn shoot(&mut self, goal: For, now: Instant) {
        if self.session.is_none() {
            if matches!(goal, For::Message) {
                self.port.tell(News::Shot(None))
            }
            return;
        }
        let shot = json!({"format": "png", "optimizeForSpeed": true});
        self.ask("Page.captureScreenshot", shot, Wait::Shot(goal, now))
    }
    /// A page that is drawn smaller than it is has no use for more pixels.
    fn sharp(&self) -> bool {
        self.view.zoom > 0.999
    }
    /// When `tick` has something to do.
    pub fn next(&self) -> Option<Instant> {
        let resized = self.resized.map(|(_, at)| at + SETTLE);
        let rest = self.asleep.map(|at| at + REST);
        let pace = self.pace.next().filter(|_| self.asleep.is_none());
        let all = pace.into_iter().chain(resized).chain(rest);
        let blocked = self.blocked.flatten().map(|at| at + OFTEN);
        all.chain(self.moved).chain(self.due).chain(blocked).min()
    }
    /// False when the page was out of view for so long that it is not worth its memory.
    pub fn tick(&mut self, now: Instant) -> bool {
        match self.blocked {
            Some(None) => self.blocked = Some(Some(now)),
            Some(Some(at)) if now.duration_since(at) >= OFTEN => self.blocked = None,
            _ => {}
        }
        if self.due.take_if(|at| *at <= now).is_some() {
            self.port
                .tell(News::Faults(std::mem::take(&mut self.faults)))
        }
        if self.moved.take_if(|at| *at <= now).is_some() {
            self.ask("Page.getNavigationHistory", json!({}), Wait::Places(None))
        }
        if let Some(since) = self.asleep {
            return now.duration_since(since) < REST;
        }
        if let Some((view, since)) = self.resized
            && now.duration_since(since) >= SETTLE
        {
            self.resize(view)
        }
        if self.pace.thanks(now)
            && let Some(cast) = self.cast.take()
        {
            self.call("Page.screencastFrameAck", json!({"sessionId": cast}))
        }
        if self.pace.rests(now) {
            self.shoot(For::Rest, now)
        }
        true
    }
    pub fn heard(&mut self, words: &str, now: Instant) {
        match wire::read(words) {
            Some(Heard::Reply(id, result)) => {
                if let Some(wait) = self.waits.remove(&id) {
                    self.answered(wait, result, now)
                }
            }
            Some(Heard::Event {
                method,
                params,
                session,
            }) => match session {
                Some(session) if self.session.as_ref() != Some(&session) => {}
                Some(_) => self.happened(&method, params, now),
                None => self.browser_said(&method, &params),
            },
            None => log::warn!("preview: the browser said something unknown"),
        }
    }
    fn answered(&mut self, wait: Wait, result: Result<Value, String>, now: Instant) {
        match (wait, result) {
            (Wait::Nothing, _) => {}
            (Wait::Pages, Ok(all)) => {
                let all = all["targetInfos"].as_array().into_iter().flatten();
                let page = all
                    .filter(|t| t["type"] == "page")
                    .find_map(|t| t["targetId"].as_str());
                match page {
                    Some(own) => {
                        self.own = own.to_owned();
                        let ask = json!({"targetId": own, "flatten": true});
                        self.browser("Target.attachToTarget", ask, Wait::Joined)
                    }
                    None => self.over = true,
                }
            }
            (Wait::Joined, Ok(all)) => match all["sessionId"].as_str() {
                Some(session) => {
                    self.session = Some(session.to_owned());
                    self.joined()
                }
                None => self.over = true,
            },
            (Wait::Pages | Wait::Joined, Err(why)) => {
                log::warn!("preview: no page: {why}");
                self.over = true
            }
            (Wait::Opened, Ok(all)) => match all["errorText"].as_str() {
                // One that was stopped here, or took another way.
                None | Some("net::ERR_ABORTED") => {}
                Some(why) => self.port.tell(News::Failed(wire::line(why, 80))),
            },
            (Wait::Opened, Err(why)) => self.port.tell(News::Failed(wire::line(&why, 80))),
            (Wait::Places(walk), Ok(all)) => self.places(walk, &all),
            (Wait::Body(request, status, head), body) => self.deliver(request, status, head, body),
            (Wait::Shot(goal, asked), shot) => {
                let shot = shot.ok().and_then(|all| {
                    let bytes = wire::bytes(all["data"].as_str()?)?;
                    pixels(&bytes, ImageFormat::Png)
                });
                self.shot(goal, asked, shot)
            }
            (Wait::Look, seen) => {
                let seen = seen
                    .ok()
                    .and_then(|all| element::mark(&all["result"]["value"]));
                self.port.tell(News::Over(seen));
                if let Some((x, y)) = self.input.look.done() {
                    self.look(x, y)
                }
            }
            (Wait::Hand, seen) => {
                let hand = seen.map(|all| Hand::read(&all["result"]["value"]));
                self.points(hand.unwrap_or_default())
            }
            (Wait::Facts(x, y), Ok(mut all)) => {
                let facts = all["result"]["value"].take();
                let ask = json!({
                    "expression": element::source(x, y), "returnByValue": true, "timeout": 1500,
                });
                self.ask("Runtime.evaluate", ask, Wait::Source(Box::new(facts)))
            }
            (Wait::Facts(..), Err(_)) => self.port.tell(News::Over(None)),
            (Wait::Source(facts), source) => {
                let source = source.map(|mut all| all["result"]["value"].take());
                let source = source.unwrap_or_default();
                match element::element(&facts, &source, &self.url) {
                    Some(own) => self.shoot(For::Element(Box::new(own)), now),
                    None => self.port.tell(News::Over(None)),
                }
            }
            (Wait::Words(cut), Ok(all)) => {
                let words = all["result"]["value"].as_str().unwrap_or_default();
                if !words.is_empty() {
                    self.port.tell(News::Copied(words.to_owned()));
                    if cut {
                        self.cut()
                    }
                }
            }
            (Wait::Input(kind), _) => self.input_done(kind),
            (Wait::Places(None), Err(_)) if self.tries < 20 => {
                self.tries += 1;
                self.moved = Some(now + AGAIN)
            }
            (Wait::Places(_) | Wait::Words(_), Err(_)) => {}
        }
    }
    fn places(&mut self, walk: Option<bool>, all: &Value) {
        let at = all["currentIndex"].as_u64().unwrap_or(0) as usize;
        let list = all["entries"].as_array().cloned().unwrap_or_default();
        // The browser begins with an empty page. There is no way back to that.
        let real = |i: Option<usize>| {
            let entry = list.get(i?)?;
            (entry["url"] != "about:blank").then_some(entry)
        };
        let (back, forward) = (real(at.checked_sub(1)), real(Some(at + 1)));
        match walk {
            Some(on) => {
                let to = if on { forward } else { back };
                if let Some(id) = to.and_then(|entry| entry["id"].as_i64()) {
                    self.call("Page.navigateToHistoryEntry", json!({"entryId": id}))
                }
            }
            None => {
                let place = News::Place {
                    url: self.url.clone(),
                    back: back.is_some(),
                    forward: forward.is_some(),
                };
                self.port.tell(place)
            }
        }
    }
    fn moved(&mut self, now: Instant) {
        (self.moved, self.tries) = (Some(now), 0)
    }
    fn shot(&mut self, goal: For, asked: Instant, shot: Option<RgbaImage>) {
        match goal {
            For::Rest => {
                let held = self.held.take();
                let Some(shot) = shot else {
                    self.pace.sharp(asked, false);
                    if let Some((data, view)) = held {
                        self.photo(&data, view)
                    }
                    return;
                };
                let view = held
                    .map(|(_, view)| view)
                    .or(self.last.as_ref().map(|p| p.view));
                let size = self.view.size;
                let view = view.unwrap_or((size.0 as f32, size.1 as f32));
                let new = self.show(&shot, view);
                self.pace.sharp(asked, new)
            }
            For::Message => self.port.tell(News::Shot(shot.map(Arc::new))),
            For::Element(own) => {
                let view = (self.view.size.0 as f32, self.view.size.1 as f32);
                let part = shot.and_then(|shot| {
                    let at = own.cut(view, shot.dimensions())?;
                    let part = image::imageops::crop_imm(&shot, at.x, at.y, at.w, at.h);
                    Some(Arc::new(part.to_image()))
                });
                self.port.tell(News::Taken(own, part))
            }
        }
    }
    /// False when it looks like the one in view.
    fn show(&mut self, shot: &RgbaImage, view: (f32, f32)) -> bool {
        let (size, raw) = (shot.dimensions(), shot.as_raw());
        let next = match &self.last {
            Some(last) => last.mosaic.next(raw, size),
            None => Mosaic::new(raw, size),
        };
        let Some(mosaic) = next else { return false };
        let same = self
            .last
            .as_ref()
            .is_some_and(|last| last.view == view && last.mosaic.same(&mosaic));
        if !same {
            let picture = Picture { mosaic, view };
            self.last = Some(picture.clone());
            self.port.show(picture)
        }
        !same
    }
    fn photo(&mut self, data: &str, view: (f32, f32)) {
        let shot = wire::bytes(data).and_then(|bytes| pixels(&bytes, ImageFormat::Jpeg));
        if let Some(shot) = shot {
            self.show(&shot, view);
        }
    }
    fn cast_came(&mut self, mut said: Value, now: Instant) {
        self.cast = said["sessionId"].as_i64();
        let Value::String(data) = said["data"].take() else {
            return;
        };
        let about = &said["metadata"];
        let side = |key: &str, own: u32| about[key].as_f64().map_or(own as f32, |v| v as f32);
        let size = self.view.size;
        let view = (side("deviceWidth", size.0), side("deviceHeight", size.1));
        let mut print = DefaultHasher::new();
        data.hash(&mut print);
        match self.pace.photo(print.finish(), self.sharp(), now) {
            Photo::Skip => {}
            Photo::Show => self.photo(&data, view),
            Photo::Wait => {
                self.held = Some((data, view));
                self.pace.asks(now);
                self.shoot(For::Rest, now)
            }
        }
    }
    fn browser_said(&mut self, method: &str, said: &Value) {
        let about = &said["targetInfo"];
        match method {
            // The sandbox leaves no way to this. Should there be one, it ends here.
            "Target.targetCreated" if about["type"] == "page" => {
                let id = about["targetId"].as_str().unwrap_or_default();
                if !id.is_empty() && id != self.own {
                    let id = json!({"targetId": id});
                    self.browser("Target.closeTarget", id, Wait::Nothing);
                    self.blocks(Blocked::Window)
                }
            }
            "Target.targetDestroyed" | "Target.targetCrashed"
                if said["targetId"] == self.own.as_str() && method.ends_with("Destroyed") =>
            {
                self.over = true
            }
            _ => {}
        }
    }
    fn happened(&mut self, method: &str, said: Value, now: Instant) {
        let main = |frame: &Value| frame.as_str() == Some(&self.own);
        match method {
            "Page.screencastFrame" => self.cast_came(said, now),
            "Fetch.requestPaused" => self.paused(&said),
            "Runtime.executionContextCreated" => {
                let own = &said["context"];
                if own["name"] == WORLD && main(&own["auxData"]["frameId"]) {
                    self.world = own["id"].as_i64()
                }
            }
            "Runtime.executionContextsCleared" => self.world = None,
            "Runtime.bindingCalled" if said["name"] == TOLD => {
                let what = match said["payload"] == "download" {
                    true => Blocked::Download,
                    false => Blocked::Program,
                };
                self.blocks(what)
            }
            "Runtime.consoleAPICalled" => self.fault(Fault::console(&said), now),
            "Runtime.exceptionThrown" => self.fault(Fault::thrown(&said), now),
            "Log.entryAdded" => match guard::sandboxed(&said) {
                Some(news) => news.into_iter().for_each(|what| self.blocks(what)),
                None => self.fault(Fault::log(&said), now),
            },
            "Page.frameNavigated" if said["frame"]["parentId"].is_null() => {
                let frame = &said["frame"];
                self.port.tell(News::Fresh);
                (self.faults, self.due) = (Faults::default(), None);
                if self.passed_by(frame) {
                    return;
                }
                self.input = Input::default();
                self.pace.again();
                let trouble = std::mem::take(&mut self.trouble);
                match frame["unreachableUrl"].as_str() {
                    Some(url) => {
                        self.url = url.to_owned();
                        self.port.tell(News::Failed(trouble))
                    }
                    None => self.url = frame["url"].as_str().unwrap_or_default().to_owned(),
                }
                self.moved(now)
            }
            "Page.navigatedWithinDocument" if main(&said["frameId"]) => {
                self.url = said["url"].as_str().unwrap_or_default().to_owned();
                self.moved(now)
            }
            "Page.frameStartedLoading" if main(&said["frameId"]) => {
                self.port.tell(News::Loads(true))
            }
            "Page.frameStoppedLoading" if main(&said["frameId"]) => {
                self.moved(now);
                self.port.tell(News::Loads(false))
            }
            "Network.loadingFailed" if said["type"] == "Document" => {
                self.trouble = wire::line(said["errorText"].as_str().unwrap_or_default(), 80)
            }
            "Page.windowOpen" => self.blocks(Blocked::Window),
            "Page.downloadWillBegin" => self.blocks(Blocked::Download),
            "Page.fileChooserOpened" => self.blocks(Blocked::Files),
            "Page.javascriptDialogOpening" => match said["type"].as_str() {
                // The user has asked to leave already.
                Some("beforeunload") => {
                    self.call("Page.handleJavaScriptDialog", json!({"accept": true}))
                }
                kind => {
                    let words = said["message"].as_str().unwrap_or_default();
                    let words = wire::clean(words, 600);
                    self.port.tell(News::Asks(kind != Some("alert"), words))
                }
            },
            "Page.javascriptDialogClosed" => self.port.tell(News::Asked),
            "Inspector.targetCrashed" => self.port.tell(News::Crashed),
            "Inspector.detached" => self.over = true,
            _ => {}
        }
    }
    /// Something was stopped. The window hears of it, but not of each one in a loop.
    fn blocks(&mut self, what: Blocked) {
        if self.blocked.is_none() {
            self.blocked = Some(None);
            self.port.tell(News::Blocked(what))
        }
    }
    fn fault(&mut self, fault: Option<Fault>, now: Instant) {
        if let Some(fault) = fault {
            self.faults.add(fault);
            self.due.get_or_insert(now + GATHER);
        }
    }
}
fn pixels(bytes: &[u8], format: ImageFormat) -> Option<RgbaImage> {
    let picture = image::load_from_memory_with_format(bytes, format).ok()?;
    Some(picture.into_rgba8())
}

#[cfg(test)]
mod tests;
