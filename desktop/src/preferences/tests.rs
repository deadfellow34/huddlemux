use super::{About, Depth, Geometry, News, PAGES, Set, dialog_size};
use crate::{
    alert::Level,
    app::{App, Msg, Page, SettingsTab},
    ssh::{Access, Step, Trouble, Ui, message, page},
    testing::Window,
};
use huddlemux_core::{connection::Connection, model::Provider, progress::Detail};
use iced::{
    Rectangle, Size,
    advanced::{
        Layout,
        layout::Limits,
        renderer::Headless,
        widget::{
            Id, Operation, Tree,
            operation::{Scrollable, black_box},
        },
    },
};

/// The three required window sizes, then arbitrary ones. HUDDLEMUX_SCALE keeps
/// the logical size, so the small ones are not what the @1.25 runs see.
const WINDOWS: [(f32, f32); 7] = [
    (760., 520.),
    (900., 600.),
    (1366., 768.),
    (608., 416.),
    (720., 480.),
    (1092.8, 614.4),
    (1920., 1080.),
];
/// Scenes that must overflow at 760x520, so the scrollbar check really runs.
const OVERFLOWING: [&str; 4] = [
    "connections/claude",
    "remote/code/history",
    "remote/way/project",
    "remote/share/ask",
];

type Setup = Box<dyn Fn(&mut App)>;

fn has(texts: &[String], words: &str) -> bool {
    texts.iter().any(|t| t == words)
}

/// Layout without a window or GPU; also runs on the Windows CI job.
fn renderer() -> iced::Renderer {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime
        .block_on(<iced::Renderer as Headless>::new(
            crate::theme::face(),
            iced::Pixels(14.),
            Some("tiny-skia"),
        ))
        .unwrap()
}

/// Lays out the real settings_shell for the window and measures it.
fn measure(a: &App, window: Size, r: &iced::Renderer) -> Geometry {
    let mut el = a.settings_shell(a.ink());
    let mut tree = Tree::new(&el);
    let node = el
        .as_widget_mut()
        .layout(&mut tree, r, &Limits::new(Size::ZERO, window));
    let mut g = Geometry::default();
    let op: &mut dyn Operation<Geometry> = &mut g;
    el.as_widget_mut().operate(
        &mut tree,
        Layout::new(&node),
        r,
        &mut black_box::<Geometry, ()>(op),
    );
    g
}

fn tab_scene(page: Page, tab: SettingsTab, index: bool) -> (String, Setup) {
    let name = format!("{page:?}/{tab:?}/index={index}").to_lowercase();
    let setup: Setup = Box::new(move |a: &mut App| {
        a.page = page;
        a.preferences = tab;
        a.settings_index = index;
    });
    (name, setup)
}

/// Every Page x SettingsTab x index combination.
fn tabs() -> Vec<(String, Setup)> {
    let pages = [Page::Settings, Page::Connections, Page::Usage, Page::Remote];
    let tabs = [
        SettingsTab::General,
        SettingsTab::Look,
        SettingsTab::Chat,
        SettingsTab::Keys,
        SettingsTab::Copies,
        SettingsTab::Storage,
        SettingsTab::Sync,
        SettingsTab::Tools,
        SettingsTab::About,
    ];
    pages
        .into_iter()
        .flat_map(|page| tabs.map(|tab| (page, tab)))
        .flat_map(|(page, tab)| [false, true].map(|index| tab_scene(page, tab, index)))
        .collect()
}

fn remote(access: Access) -> Setup {
    Box::new(move |a: &mut App| {
        a.page = Page::Remote;
        a.ssh.access = access;
    })
}

fn remote_with(access: Access, extra: fn(&mut App)) -> Setup {
    Box::new(move |a: &mut App| {
        remote(access)(a);
        extra(a);
    })
}

/// The ways to another computer and back, each state of them.
fn far_scenes() -> Vec<(&'static str, Setup)> {
    let list = |extra: fn(&mut App)| -> Setup {
        Box::new(move |a: &mut App| {
            a.ssh_saved();
            remote(Access::Connect)(a);
            extra(a)
        })
    };
    /// A new computer, up to one of the steps.
    fn step(a: &mut App, step: Step) {
        let _ = a.update(page(Access::Ssh));
        for (field, words) in [(1, "deniz@ofis.ornek.ts.net"), (0, "Ofis masaüstü")] {
            let _ = a.update(message(Ui::Field(field, words.into())));
        }
        a.ssh.step = step
    }
    let way = |extra: fn(&mut App)| remote_with(Access::Ssh, extra);
    let share = |extra: fn(&mut App)| remote_with(Access::Share, extra);
    fn shared(a: &mut App) {
        for i in 0..4 {
            let _ = a.update(Msg::New(Connection::Claude));
            a.tab().chat.cwd = std::env::temp_dir().join(format!("proje-{i}"));
            a.tab()
                .add_doc(crate::app::Doc::new(true, "Merhaba".into()))
        }
        a.tabs.retain(|t| !t.chat.cwd.as_os_str().is_empty());
        a.active = 0;
        a.share_open();
        remote(Access::Share)(a)
    }
    vec![
        ("remote/saved", list(|_| ())),
        (
            "remote/doubt",
            list(|a| a.ssh.doubt = Some(a.ssh.profiles[1].id())),
        ),
        ("remote/trying", list(|a| a.ssh_trying())),
        (
            "remote/way/wrong",
            way(|a| {
                step(a, Step::Device);
                let _ = a.update(message(Ui::Field(1, "ofis bilgisayarı".into())));
                let _ = a.update(message(Ui::Next));
            }),
        ),
        (
            "remote/way/devices",
            way(|a| {
                step(a, Step::Device);
                a.ssh_devices()
            }),
        ),
        ("remote/way/key", way(|a| step(a, Step::Key))),
        ("remote/way/identity", way(|a| step(a, Step::Verify))),
        (
            "remote/way/changed",
            way(|a| {
                step(a, Step::Verify);
                a.ssh_failed(Trouble::Changed)
            }),
        ),
        (
            "remote/way/project",
            way(|a| {
                step(a, Step::Verify);
                a.ssh_hello()
            }),
        ),
        (
            "remote/way/edit",
            way(|a| {
                a.ssh_saved();
                let _ = a.update(message(Ui::Edit(a.ssh.profiles[0].clone())));
            }),
        ),
        ("remote/share/choose", share(|a| a.share_offer())),
        ("remote/share/open", share(shared)),
        (
            "remote/share/ask",
            share(|a| {
                shared(a);
                a.share_ask("bir", "482913", 5);
                a.share_ask("iki", "100200", 5);
                a.share_device("a1b2c3d4", Default::default(), 3);
            }),
        ),
        (
            "remote/share/leave",
            share(|a| {
                shared(a);
                let _ = a.update(Msg::Quit);
            }),
        ),
    ]
}

/// Page bodies that need more than a page and a tab.
fn special_scenes() -> [(&'static str, Setup); 6] {
    [
        (
            "remote/ssh/guide",
            remote_with(Access::Ssh, |a| a.ssh.guide = true),
        ),
        (
            "remote/code/list",
            remote_with(Access::Code, |a| a.remote.fixture(false)),
        ),
        (
            OVERFLOWING[1],
            remote_with(Access::Code, |a| a.remote.fixture(true)),
        ),
        (
            OVERFLOWING[0],
            Box::new(|a: &mut App| {
                a.page = Page::Connections;
                let _ = a.update(Msg::ProbeDetail(Connection::Claude));
            }),
        ),
        (
            "usage/cards",
            Box::new(|a: &mut App| {
                a.page = Page::Usage;
                a.usage.report.cards = crate::usage::sample_cards(huddlemux_core::time::now());
                a.usage.owner = a.usage_owner();
            }),
        ),
        (
            "settings/error",
            Box::new(|a: &mut App| {
                a.page = Page::Settings;
                a.settings_error = "Ayar kaydedilemedi: deneme hatası.".into();
            }),
        ),
    ]
}

/// Every page body the dialog can show, beyond the plain page/tab grid.
fn scenes() -> Vec<(String, Setup)> {
    let accesses = [
        ("connect", Access::Connect),
        ("ssh", Access::Ssh),
        ("share", Access::Share),
        ("code", Access::Code),
    ];
    let sections = accesses.map(|(name, access)| (format!("remote/{name}"), remote(access)));
    let special = special_scenes().into_iter().chain(far_scenes());
    let special = special.map(|(name, setup)| (name.to_string(), setup));
    tabs().into_iter().chain(sections).chain(special).collect()
}

#[test]
fn dialog_grows_with_the_window_up_to_one_cap() {
    for ((w, h), want) in [
        // A small window belongs to the settings as a whole.
        ((760., 520.), (760., 520.)),
        ((923., 600.), (923., 600.)),
        ((924., 600.), (876., 552.)),
        ((1100., 700.), (1040., 652.)),
        ((1366., 768.), (1120., 691.)),
        // A screen of 1920x1080 at 125 %, and one at 100 %.
        ((1536., 824.), (1260., 742.)),
        ((1920., 1040.), (1520., 936.)),
        ((2560., 1400.), (1520., 1080.)),
    ] {
        assert_eq!(
            dialog_size(Size::new(w, h)),
            Size::new(want.0, want.1),
            "{w}x{h}"
        );
    }
}

#[test]
fn settings_dialog_keeps_one_outer_size_for_every_page_and_tab() {
    let r = renderer();
    for (w, h) in WINDOWS {
        let window = Size::new(w, h);
        let mut sizes = vec![];
        let mut overflowed = vec![];
        for (name, setup) in scenes() {
            let (mut a, _) = App::new();
            let _ = a.update(Msg::Size(window));
            setup(&mut a);
            let g = measure(&a, window, &r);
            assert_eq!(
                g.problems(window),
                Vec::<String>::new(),
                "{name} at {w}x{h}"
            );
            sizes.push(g.dialog());
            if g.scrolls.iter().any(|s| s.overflows()) {
                overflowed.push(name)
            }
        }
        assert!(sizes.iter().all(|s| *s == sizes[0]), "{w}x{h}: {sizes:?}");
        if (w, h) == WINDOWS[0] {
            for name in OVERFLOWING {
                assert!(
                    overflowed.iter().any(|v| v == name),
                    "{name}: {overflowed:?}"
                );
            }
        }
    }
}

/// Where a text stands that cannot be scrolled out of view.
fn fixed(a: &App, window: Size, r: &iced::Renderer, words: &str) -> Option<Rectangle> {
    struct Fixed<'a> {
        words: &'a str,
        list: bool,
        deep: bool,
        found: Option<Rectangle>,
    }
    impl Operation for Fixed<'_> {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            let outer = self.deep;
            self.deep |= std::mem::take(&mut self.list);
            each(self);
            self.deep = outer
        }
        fn scrollable(
            &mut self,
            _: Option<&Id>,
            _: Rectangle,
            _: Rectangle,
            _: iced::Vector,
            _: &mut dyn Scrollable,
        ) {
            self.list = true
        }
        fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
            if !self.deep && text == self.words {
                self.found = Some(bounds)
            }
        }
    }
    let mut fixed = Fixed {
        words,
        list: false,
        deep: false,
        found: None,
    };
    let mut el = a.settings_shell(a.ink());
    let mut tree = Tree::new(&el);
    let limits = Limits::new(Size::ZERO, window);
    let node = el.as_widget_mut().layout(&mut tree, r, &limits);
    let layout = Layout::new(&node);
    el.as_widget_mut().operate(&mut tree, layout, r, &mut fixed);
    fixed.found
}
#[test]
fn the_buttons_of_a_step_are_in_view_in_every_window() {
    let r = renderer();
    let steps = [
        ("remote/way/wrong", ["Doğrudan bağlan", "Devam"]),
        ("remote/way/devices", ["Doğrudan bağlan", "Devam"]),
        ("remote/way/key", ["Geri", "Devam"]),
        ("remote/way/identity", ["Geri", "Bağlan"]),
        ("remote/way/changed", ["Geri", "Yeniden dene"]),
        ("remote/way/edit", ["Kaydet", "Bağlan"]),
        ("remote/share/choose", ["Vazgeç", "Paylaşımı başlat"]),
    ];
    let scenes = far_scenes();
    for (w, h) in WINDOWS {
        let window = Size::new(w, h);
        let lower = (h + dialog_size(window).height) / 2.;
        for (name, both) in steps {
            let (mut a, _) = App::new();
            let _ = a.update(Msg::Size(window));
            let scene = scenes.iter().find(|scene| scene.0 == name);
            scene.expect("a scene with this name").1(&mut a);
            let [back, on] = both.map(|words| {
                let place = fixed(&a, window, &r, words);
                place.unwrap_or_else(|| panic!("{words} in {name} at {w}x{h}"))
            });
            // The way on stands last, and both are whole.
            assert!(back.x + back.width < on.x, "{name} at {w}x{h}");
            assert!(
                on.y > h / 4. && on.y + on.height < lower,
                "{name} at {w}x{h}"
            );
        }
    }
}

fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(Size::new(900., 600.)));
    a
}

#[test]
fn every_page_of_the_settings_is_reached_and_names_itself() {
    let mut w = Window::new();
    for leaf in &PAGES {
        let mut a = app();
        let _ = a.update(leaf.open());
        assert!(a.settings_open(), "{}", leaf.title);
        assert!(std::ptr::eq(a.leaf(), leaf), "{}", leaf.title);
        let texts = w.texts(&a);
        assert!(texts.iter().any(|t| t == leaf.title), "{texts:?}");
    }
    // The gear opens the first one, whatever was open before.
    let mut a = app();
    let _ = a.update(Msg::Preferences(SettingsTab::Keys));
    let _ = a.update(Msg::Escape);
    let _ = a.update(Msg::Page(Page::Settings));
    assert_eq!(a.preferences, SettingsTab::General);
}

#[test]
fn a_page_goes_back_to_what_it_came_with_and_that_can_be_undone() {
    let mut a = app();
    let undo = |a: &App, w: &mut Window, tab| {
        let mut a2 = app();
        a2.prefs = a.prefs.clone();
        let _ = a2.update(Msg::Preferences(tab));
        let _ = w.texts(&a2);
        !a2.prefs.changed(tab).0.is_empty()
    };
    let mut w = Window::new();
    let tabs = [SettingsTab::General, SettingsTab::Look, SettingsTab::Chat];
    for tab in tabs {
        assert!(!undo(&a, &mut w, tab), "{tab:?}")
    }
    let looks = [
        Set::Theme(3),
        Set::Font(19),
        Set::Clock(false),
        Set::Gauges(2),
    ];
    let work = [
        Set::Detail(Detail::High),
        Set::Steps(false),
        Set::Thoughts(Provider::Claude, false),
    ];
    for one in looks.iter().chain(&work).cloned() {
        let _ = a.update(one.into());
    }
    let _ = a.update(Set::Alerts(Level::Off).into());
    // The colours belong together and are told as one.
    let changed = a.prefs.changed(SettingsTab::Look).0;
    assert!(matches!(changed[0], Set::Colors(_)) && a.prefs.theme == 3);
    assert_eq!(changed[1..], looks[1..]);
    assert_eq!(a.prefs.changed(SettingsTab::Chat).0, work);
    assert!(tabs.iter().all(|&tab| undo(&a, &mut w, tab)));
    // Another page keeps what the user chose there.
    let _ = a.update(Msg::Defaults(SettingsTab::Look));
    assert_eq!((a.prefs.theme, a.prefs.font), (0, 16));
    assert!(a.prefs.clock && a.prefs.gauges == 0);
    assert_eq!(a.prefs.changed(SettingsTab::Chat).0, work);
    assert_eq!(a.prefs.alerts, Level::Off);
    let toast = format!("{:?}", a.toast.as_ref().unwrap());
    let undone = format!("{:?}", Set::Several(changed.clone()));
    for part in ["Görünüm", "Geri al", undone.as_str()] {
        assert!(toast.contains(part), "{part}: {toast}")
    }
    let _ = a.update(Set::Several(changed.clone()).into());
    assert_eq!(a.prefs.changed(SettingsTab::Look).0, changed);
    // Nothing to give back, so nothing is said.
    let _ = a.update(Msg::Defaults(SettingsTab::Look));
    a.toast = None;
    let _ = a.update(Msg::Defaults(SettingsTab::Look));
    assert!(a.toast.is_none());
}

#[test]
fn a_newer_ortak_is_asked_for_and_only_then_told() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::Preferences(SettingsTab::About));
    let own = format!("Sürüm {}", env!("HUDDLEMUX_VERSION"));
    let texts = w.texts(&a);
    // Before anybody asked, nothing is said about other versions.
    assert!(texts.contains(&own) && has(&texts, "Geliştirici: Aytuğ Yayman · 2026"));
    // It asks the net, so only the press is looked at here.
    let ask = w.clicked(&a, "Güncellemeyi denetle");
    assert!(matches!(ask[..], [Msg::News(News::Ask)]));
    let _ = a.update(News::Ask.into());
    assert!(w.texts(&a).contains(&format!("{own}, yenisi soruluyor…")));
    assert!(w.clicked(&a, "Güncellemeyi denetle").is_empty());
    let _ = a.update(About::sample());
    assert!(w.texts(&a).contains(&format!("{own}, 1.0.0 hazır")));
    let page = w.clicked(&a, "İndir");
    let [Msg::OpenLink(page)] = &page[..] else {
        panic!("{} messages", page.len())
    };
    assert!(page.ends_with("/releases/tag/v1.0.0"));
    // Not knowing it is not the same as having the newest one.
    let _ = a.update(News::Told(Err("Son sürüm öğrenilemedi.".into())).into());
    let texts = w.texts(&a);
    assert!(texts.contains(&own) && has(&texts, "Son sürüm öğrenilemedi."));
    // The facts wait for the one who looks for them, but can always be copied.
    assert!(!has(&texts, "Yazı çözümü") && has(&texts, "Tanıyı kopyala"));
    let folded = texts.len();
    w.click(&mut a, "Tanı bilgileri");
    assert!(w.texts(&a).len() > folded + 4);
}

#[test]
fn values_out_of_range_stay_in_it() {
    let mut a = app();
    for (size, kept) in [(5, 13), (14, 14), (90, 22)] {
        let _ = a.update(Set::Font(size).into());
        assert_eq!(a.prefs.font, kept);
    }
    let _ = a.update(Set::Theme(200).into());
    assert!((a.prefs.theme as usize) < crate::theme::THEMES.len());
    let _ = a.ink();
}

#[test]
fn a_larger_interface_leaves_less_room_in_the_same_window() {
    let mut a = app();
    let _ = a.update(Msg::Size(Size::new(1500., 900.)));
    let _ = a.update(Set::Zoom(150).into());
    assert_eq!((a.width.round(), a.height.round()), (1000., 600.));
    assert_eq!(crate::graphics::app_scale(), 1.5);
    let _ = a.update(Set::Zoom(90).into());
    assert_eq!((a.width.round(), a.height.round()), (1667., 1000.));
    let _ = a.update(Msg::Defaults(SettingsTab::Look));
    assert_eq!((a.width.round(), a.height.round()), (1500., 900.));
    assert_eq!(crate::graphics::app_scale(), 1.);
    // The sidebar goes and comes with the room.
    let _ = a.update(Msg::Size(Size::new(1300., 800.)));
    assert!(a.left);
    let _ = a.update(Set::Zoom(150).into());
    assert!(!a.left);
    let _ = a.update(Set::Zoom(100).into());
    assert!(a.left);
}

#[test]
fn subagent_limit_accepts_a_custom_value_and_clears_to_default() {
    use iced::{
        advanced::widget::operation::focusable,
        keyboard::{Modifiers, key::Named},
    };
    let mut a = app();
    let _ = a.update(Msg::Preferences(SettingsTab::Chat));
    let mut w = Window::new();
    w.operate(
        &a,
        &mut focusable::focus::<()>(Id::new("agent-limit-codex-local")),
    );
    for key in ["2", "0", "x", "0", "1"] {
        for msg in w.press(&a, key, Modifiers::empty()) {
            let _ = a.update(msg);
        }
    }
    let limit = |a: &App| {
        a.prefs
            .agent_limits
            .get(Connection::Codex, false)
            .map(|n| n.get())
    };
    assert_eq!(limit(&a), Some(200));
    for _ in 0..3 {
        for msg in w.key(&a, Named::Backspace, Modifiers::empty()) {
            let _ = a.update(msg);
        }
    }
    assert_eq!(limit(&a), None);
}

#[test]
fn subagent_limits_are_independent_and_reset_with_chat_preferences() {
    use crate::platform::{Prefs, limits::SUPPORTED};
    use std::num::NonZeroU8;
    let mut a = app();
    let _ = a.update(Msg::Preferences(SettingsTab::Chat));
    let mut w = Window::new();
    let texts = w.texts(&a);
    assert!(has(&texts, "Eş zamanlı alt ajan sınırı"));
    assert!(has(&texts, "Antigravity (agy)"));
    for (i, conn) in SUPPORTED.into_iter().enumerate() {
        for ssh in [false, true] {
            let n = NonZeroU8::new(1 + i as u8 + 10 * u8::from(ssh));
            let _ = a.update(Set::AgentLimit(conn, ssh, n).into());
        }
    }
    let saved = Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(saved.agent_limits, a.prefs.agent_limits);
    assert_eq!(
        saved.agent_limits.get(Connection::Codex, true),
        NonZeroU8::new(12)
    );
    assert_eq!(saved.agent_limits.get(Connection::OpenAI, false), None);
    let (changes, _) = a.prefs.changed(SettingsTab::Chat);
    assert_eq!(changes.len(), 6);
    let _ = a.update(Msg::Defaults(SettingsTab::Chat));
    assert_eq!(a.prefs.agent_limits, Default::default());
    let _ = a.update(Set::Several(changes).into());
    assert_eq!(a.prefs.agent_limits, saved.agent_limits);
    let bad =
        Prefs::parse(br#"{"agent_limits":{"local":{"codex":0,"claude":-1},"ssh":{"agy":256}}}"#);
    assert_eq!(bad.agent_limits, Default::default());
}

#[test]
fn what_has_no_effect_rests_and_keeps_its_place() {
    let mut a = app();
    let size = Size::new(1280., 1100.);
    let _ = a.update(Msg::Size(size));
    let mut w = Window::of(size);
    let _ = a.update(Msg::Preferences(SettingsTab::Chat));
    let rows = [
        "Araç adımlarını göster",
        "Düşünceleri göster",
        "Yanıt bitince daralt",
        "Copilot",
        "Alt ajanları göster",
    ];
    let places = |w: &mut Window, a: &App| rows.map(|row| w.spot(a, row).expect(row));
    let dialog = w.place(&a, "settings-dialog").unwrap();
    // Some font metrics wrap the provider list below the viewport. A click
    // there would dismiss the dialog instead of exercising the disabled chip.
    let target = w.spot(&a, "Copilot").unwrap();
    if target.y + target.height > dialog.y + dialog.height - 36. {
        w.wheel(&mut a, -138.);
    }
    let before = places(&mut w, &a);
    let target = w.spot(&a, "Copilot").unwrap();
    let active = w.clicked(&a, "Copilot");
    assert!(
        dialog.contains(target.center()),
        "{target:?} outside {dialog:?}"
    );
    assert!(
        matches!(active.as_slice(), [Msg::Set(Set::Thoughts(..))]),
        "{active:?} at {target:?}"
    );
    assert!(a.prefs.show_summary(Connection::Codex));
    let _ = a.update(Set::Detail(Detail::High).into());
    // Open chats follow at once.
    assert_eq!(a.current().chat.thinking, Detail::High);
    w.settle_on(&mut a, "Kapalı");
    let hint = "Yalnızca durum, süre ve izin istekleri görünür.";
    assert!(!a.prefs.show_summary(Connection::Codex) && has(&w.texts(&a), hint));
    assert_eq!(places(&mut w, &a), before);
    let pressed = w.clicked(&a, "Copilot");
    assert!(pressed.is_empty(), "{pressed:?}");
    // The level comes back as it was, and nothing else has changed.
    assert_eq!(a.prefs.detail, Detail::High);
    w.click(&mut a, "Orta");
    assert!(a.prefs.show_summary(Connection::Codex));
    assert!(a.prefs.changed(SettingsTab::Chat).0.is_empty());
}
#[test]
fn a_level_from_the_message_box_is_the_one_of_the_settings() {
    let mut a = app();
    let level = |a: &mut App, value: &str| {
        let _ = a.update(Msg::Pick("thinking".into(), value.into()));
        let one = a.prefs.show_summary(a.current().chat.connection);
        (Depth::of(&a.prefs), one)
    };
    assert_eq!(level(&mut a, "low"), (Depth::Off, false));
    // It takes only the work away, not the numbers over the message box.
    assert_eq!(a.prefs.detail, Detail::Medium);
    assert_eq!(level(&mut a, "high"), (Depth::High, true));
    assert_eq!(level(&mut a, "off"), (Depth::High, false));
    assert_eq!(level(&mut a, "bilinmeyen"), (Depth::High, false));
    assert_eq!(level(&mut a, "low"), (Depth::Off, false));
    assert_eq!(level(&mut a, "on"), (Depth::High, true));
    // The menu says so too, and closes when something was chosen.
    let _ = a.update(Msg::Menu(crate::app::Menu::Detail));
    let mut w = Window::new();
    assert!(has(&w.texts(&a), "Codex özetini gizle"));
    w.settle_on(&mut a, "Kapalı");
    assert!(a.menu.is_none() && Depth::of(&a.prefs) == Depth::Off);
    let _ = a.update(Msg::Menu(crate::app::Menu::Detail));
    assert!(!has(&w.texts(&a), "Codex özetini gizle"));
}

/// How far the page in the dialog is scrolled.
fn scrolled(w: &mut Window, a: &App) -> f32 {
    struct Moved(Vec<f32>);
    impl Operation for Moved {
        fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
            each(self)
        }
        fn scrollable(
            &mut self,
            id: Option<&iced::advanced::widget::Id>,
            _: iced::Rectangle,
            _: iced::Rectangle,
            moved: iced::Vector,
            _: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            if [super::PREFERENCES, super::USAGE]
                .iter()
                .any(|name| id == Some(&iced::advanced::widget::Id::new(name)))
            {
                self.0.push(moved.y)
            }
        }
    }
    let mut moved = Moved(Vec::new());
    w.operate(a, &mut moved);
    let [y] = moved.0[..] else {
        panic!("one page, not {}", moved.0.len())
    };
    y
}
#[test]
fn every_page_opens_at_its_top() {
    let mut a = App::new().0;
    let mut w = Window::new();
    let _ = a.update(Msg::Preferences(SettingsTab::Keys));
    assert_eq!(scrolled(&mut w, &a), 0.);
    w.wheel(&mut a, -100.);
    assert_eq!(scrolled(&mut w, &a), 100.);
    // An error above the page does not move it.
    a.settings_error = "Yazılamadı.".into();
    assert_eq!(scrolled(&mut w, &a), 100.);
    a.settings_error.clear();
    let _ = a.update(Msg::Page(Page::Connections));
    assert_eq!(scrolled(&mut w, &a), 0.);
    w.wheel(&mut a, -120.);
    assert!(scrolled(&mut w, &a) > 0.);
    let _ = a.update(Msg::Page(Page::Usage));
    a.usage.report = crate::usage::sample_report(huddlemux_core::time::now(), 7);
    assert_eq!(scrolled(&mut w, &a), 0.);
}

#[test]
fn the_accent_and_the_faces_are_chosen_on_the_page_of_looks() {
    let mut a = app();
    let _ = a.update(Msg::Preferences(SettingsTab::Look));
    let texts = |a: &App| Window::new().texts(a);
    assert!(texts(&a).iter().any(|t| t == "Vurgu rengi"));
    let plain = a.ink().mint;
    let _ = a.update(Set::Accent(1).into());
    assert!(a.ink().mint != plain);
    // Another theme keeps the accent.
    let _ = a.update(Set::Theme(6).into());
    assert_eq!(
        a.ink().mint,
        crate::theme::Ink::palette(6, false).accent(1).mint
    );
    // A face that is not here any more is still named.
    let _ = a.update(Set::Face("Yok Böyle Yazı".into()).into());
    let _ = texts(&a);
    let _ = a.update(Msg::Defaults(SettingsTab::Look));
    assert_eq!((a.prefs.accent, a.prefs.theme), (0, 0));
    assert!(a.prefs.face.is_empty());
}
#[test]
fn the_window_speaks_the_chosen_language_on_every_page() {
    use crate::lang::Language;
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    assert!(has(&w.texts(&a), "Uygulama dili"));
    let _ = a.update(Set::Language(Language::English).into());
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(kept.language, Language::English);
    assert!(has(&w.texts(&a), "App language"));
    // Names, and what a language calls itself.
    let own = ["Türkçe", "Français", "Español", "Português", "Aytuğ"];
    for leaf in &PAGES {
        let _ = a.update(leaf.open());
        let texts = w.texts(&a);
        let left = texts.iter().filter(|text| {
            let turkish = text.contains(|c| "çğışöüÇĞİŞÖÜ".contains(c));
            turkish && !own.iter().any(|own| text.contains(own))
        });
        let left = left.collect::<Vec<_>>();
        assert!(left.is_empty(), "{}: {left:?}", leaf.title);
    }
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    let _ = a.update(Set::Language(Language::Turkish).into());
    assert!(has(&w.texts(&a), "Uygulama dili"));
}

#[test]
fn settings_tab_follows_focus_and_language_preview_can_be_cancelled() {
    use crate::lang::Language;
    use iced::keyboard::key::Named;
    let mut a = app();
    let size = Size::new(608., 416.);
    let _ = a.update(Msg::Size(size));
    let _ = a.update(Msg::Preferences(SettingsTab::General));
    a.prefs.language = Language::Turkish;
    let mut w = Window::of(size);
    let mut language_step = None;
    let mut steps = 0;
    while steps < 40 {
        steps += 1;
        let step = a.update(Msg::NextFocus(false));
        w.carry(&a, step);
        if language_step.is_none() {
            let _ = w.key(&a, Named::ArrowDown, Default::default());
            if w.taken {
                assert!(w.key(&a, Named::Escape, Default::default()).is_empty());
                assert!(w.taken);
                assert_eq!(a.prefs.language, Language::Turkish);
                let _ = w.key(&a, Named::ArrowDown, Default::default());
                let apply = w.key(&a, Named::Enter, Default::default());
                assert!(
                    apply
                        .iter()
                        .any(|msg| matches!(msg, Msg::Set(Set::Language(Language::English))))
                );
                language_step = Some(steps);
            }
        }
        // The first small adjustment can leave the language picker visible.
        // Keep going until returning to it actually requires a scroll.
        if w.spot(&a, "Uygulama dili").unwrap().y < -40. {
            break;
        }
    }
    assert!(w.spot(&a, "Uygulama dili").unwrap().y < -40.);
    let down = scrolled(&mut w, &a);
    for _ in language_step.expect("previewed the language picker")..steps {
        let step = a.update(Msg::NextFocus(true));
        w.carry(&a, step);
    }
    assert!(scrolled(&mut w, &a) < down);
    let label = w.spot(&a, "Uygulama dili").unwrap();
    assert!(label.y >= 0. && label.y + label.height <= size.height);
    let _ = w.key(&a, Named::ArrowDown, Default::default());
    let apply = w.key(&a, Named::Enter, Default::default());
    assert!(
        apply
            .iter()
            .any(|msg| matches!(msg, Msg::Set(Set::Language(Language::English))))
    );
}
