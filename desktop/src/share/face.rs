//! Both pages that open in a browser wear the face of the app: its colours,
//! its signs and its names for things. Their files cannot ask the app for
//! them, so these tests compare the two. They also hold the pages to what the
//! content security policy and the promise of the share allow.
use super::*;
use crate::{share::panel::Control, testing::Window, theme::Ink, view::short_name};
use huddlemux_core::{
    connection::Profile,
    model::Provider,
    remote::{Page, WORKER},
    stream::Ask,
};
use iced::Color;

const LOOK: &str = include_str!("../../../src/remote/look.css");
const FEED_CSS: &str = include_str!("../../../src/remote/feed.css");
const RENDER: &str = include_str!("../../../src/remote/render.js");
const FACTS_CSS: &str = include_str!("../../../src/remote/facts.css");
const PARTS: &str = include_str!("../../../src/remote/parts.js");
const STEPS: &str = include_str!("../../../src/remote/steps.js");
const FACTS: &str = include_str!("../../../src/remote/facts.js");
const FEED: &str = include_str!("../../../src/remote/feed.js");
const PERMIT_CSS: &str = include_str!("../../../src/remote/permit.css");
const PERMIT: &str = include_str!("../../../src/remote/permit.js");
const HERALD: &str = include_str!("../../../src/remote/herald.js");
const ATTACH: &str = include_str!("../../../src/remote/attachments.js");
const WORDS: &str = include_str!("../../../src/remote/words.js");
const SPEAK: &str = include_str!("../../../src/remote/speak.js");
const ATTACH_CSS: &str = include_str!("../../../src/remote/attachments.css");
/// The scripts of both pages, in the order in which they are joined.
const SCRIPTS: [&str; 10] = [
    RENDER, PARTS, STEPS, FACTS, FEED, PERMIT, HERALD, ATTACH, WORDS, SPEAK,
];
/// What each page adds: its name, its markup, its look and what it does.
const PAGES: [[&str; 4]; 2] = [
    [
        "desktop",
        include_str!("index.html"),
        include_str!("style.css"),
        concat!(
            include_str!("gates.js"),
            "\n",
            include_str!("stand.js"),
            "\n",
            include_str!("app.js")
        ),
    ],
    [
        "terminal",
        include_str!("../../../src/remote/mobile.html"),
        include_str!("../../../src/remote/mobile.css"),
        concat!(
            include_str!("../../../src/remote/choose.js"),
            "\n",
            include_str!("../../../src/remote/marks.js"),
            "\n",
            include_str!("../../../src/remote/mobile.js")
        ),
    ],
];

/// A checkout on Windows may end its lines in another way.
fn unix(text: &str) -> String {
    text.replace("\r\n", "\n")
}
fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.split_once(start).expect(start).1;
    from.split_once(end).expect(end).0
}
fn hex(color: Color) -> String {
    let [r, g, b, _] = color.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}
/// Entries of an object in a script that stand between two of its lines.
fn entries<'a>(script: &'a str, name: &str) -> Vec<&'a str> {
    between(script, &format!("const {name} = {{"), "\n}\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}
fn unquoted(word: &str) -> &str {
    word.trim().trim_matches([',', '"'])
}

#[test]
fn the_pages_have_the_colours_of_the_app() {
    let look = unix(LOOK);
    let (light, rest) = look
        .split_once("@media (prefers-color-scheme: dark)")
        .unwrap();
    let (dark, rest) = rest.split_once("\n  }\n}").unwrap();
    for (block, c) in [(light, Ink::new(false)), (dark, Ink::new(true))] {
        let roles = [
            ("bg", c.bg),
            ("panel", c.panel),
            ("layer", c.layer),
            ("sunken", c.sunken),
            ("edge", c.edge),
            ("strong", c.strong),
            ("fg", c.fg),
            ("muted", c.muted),
            ("gold", c.gold),
            ("red", c.red),
            ("success", c.success),
            ("active", c.active),
            ("send", c.send),
            ("copper", c.copper),
            ("codex", c.provider(Provider::Codex)),
            ("claude", c.provider(Provider::Claude)),
            (
                "antigravity",
                c.provider(Provider::Acp(Profile::Antigravity)),
            ),
            ("opencode", c.provider(Provider::Acp(Profile::OpenCode))),
            ("copilot", c.provider(Provider::Acp(Profile::Copilot))),
        ];
        for (name, color) in roles {
            let line = format!("--{name}: {};", hex(color));
            assert!(block.contains(&line), "{line} is not in look.css");
        }
        assert_eq!(block.matches(": #").count(), roles.len());
    }
    // Everything else names a role, so that no theme can miss a colour.
    let [desktop, terminal] = PAGES.map(|page| page[2]);
    for css in [
        rest, FEED_CSS, FACTS_CSS, PERMIT_CSS, ATTACH_CSS, desktop, terminal,
    ] {
        assert!(!css.contains(": #") && !css.contains(" #fff"));
    }
}

#[test]
fn signs_are_the_drawings_of_the_app() {
    let parts = unix(PARTS);
    let block = between(&parts, "const SIGNS = {", "\n}\n");
    let signs: Vec<_> = block
        .split("\",")
        .filter(|s| !s.trim().is_empty())
        .collect();
    assert!(signs.len() > 20, "{signs:?}");
    for sign in signs {
        let (name, drawing) = sign.split_once(':').unwrap();
        let app = crate::glyphs::path(name.trim());
        assert_eq!(app, Some(unquoted(drawing)), "{name}");
    }
}

#[test]
fn assistants_have_the_names_and_marks_of_the_app() {
    let parts = unix(PARTS);
    let known = entries(&parts, "ASSISTANTS");
    for &connection in Connection::ALL {
        let (tone, mark) = match connection.provider() {
            Provider::Codex => ("codex", "codex"),
            Provider::Claude => ("claude", "spark"),
            Provider::Acp(Profile::Antigravity) => ("antigravity", "arc"),
            Provider::Acp(Profile::OpenCode) => ("opencode", "frame"),
            Provider::Acp(Profile::Copilot) => ("copilot", "goggles"),
        };
        let (label, short) = (connection.label(), short_name(connection));
        let line = format!(r#""{label}": ["{short}", "{tone}", "{mark}"],"#);
        assert!(known.contains(&line.as_str()), "{line} is not in parts.js");
    }
    assert_eq!(known.len(), Connection::ALL.len());
}

#[test]
fn code_names_its_language_as_in_the_app() {
    let render = unix(RENDER);
    let languages = entries(&render, "LANGUAGES");
    assert!(languages.len() > 40);
    for line in languages {
        let (word, title) = line.split_once(": ").unwrap();
        let app = crate::paint::title(Some(unquoted(word)));
        assert_eq!(app, unquoted(title), "{word}");
    }
}

/// The names on the computer, as somebody reads them who follows the page.
#[test]
fn the_page_names_things_as_the_computer_does() {
    let [_, html, _, script] = PAGES[0];
    let mut a = App::new().0;
    a.tabs = vec![tests::room(Connection::OpenAI).2];
    a.active = 0;
    a.share_open();
    a.share_ask("bir", "482913", 1);
    a.share_device("iki", Rights::default(), 0);
    let _ = a.update(crate::ssh::page(crate::ssh::Access::Share));
    let _ = a.share_control(Control::Device("iki".into()));
    let texts = Window::new().texts(&a);
    for name in ["Uzak erişim", "Eşleştir", "Mesaj göndersin"] {
        assert!(texts.iter().any(|t| t == name), "{name}: {texts:?}");
        assert!(html.contains(name) || script.contains(name), "{name}");
    }
}

/// The page tells a permission from a question by the words it gets.
#[test]
fn the_page_knows_the_words_for_waiting_and_stopping() {
    let script = PAGES[0][3];
    let (_, _, mut tab) = tests::room(Connection::Claude);
    (tab.busy, tab.turn) = (true, 7);
    let ask = Ask::new("Read", r#"{"file_path":"README.md"}"#);
    tab.pending.push(Request::of(12, 7, 6, ask, None));
    let stage = |tab: &Tab| Slot::new("oda".into(), tab, true).stage;
    let waits = stage(&tab);
    tab.pending.clear();
    tab.cancelled = true;
    for words in [waits, stage(&tab)] {
        assert!(
            script.contains(&format!("room.stage === \"{words}\"")),
            "{words}"
        );
    }
}

/// The bytes a browser gets: shared parts first, the page's own last.
#[test]
fn the_server_hands_out_the_whole_page() {
    let hub = Hub(Arc::default());
    let get = |path: &str| {
        let request = format!("GET {path} HTTP/1.1");
        match hub.request(&request, &HashMap::new(), &[]) {
            Page::Asset(kind, text) => (kind, text),
            _ => panic!("{path} is not served"),
        }
    };
    let [_, html, css, script] = PAGES[0];
    assert_eq!(get("/"), ("text/html", html));
    assert_eq!(
        get("/style.css"),
        (
            "text/css",
            [LOOK, FEED_CSS, FACTS_CSS, PERMIT_CSS, css, ATTACH_CSS]
                .join("\n")
                .as_str()
        )
    );
    assert_eq!(
        get("/app.js"),
        (
            "text/javascript",
            [SCRIPTS.join("\n").as_str(), script].join("\n").as_str()
        )
    );
}

/// The policy forbids all of this. A page that needs it would break silently.
#[test]
fn nothing_in_the_markup_and_the_look_works_around_the_policy() {
    for [name, html, css, _] in PAGES {
        assert_eq!(html.matches("<script").count(), 1, "{name}");
        assert!(html.contains(r#"<script src="/app.js" defer></script>"#));
        for forbidden in [
            "<style", " style=", "://", "<img", "<iframe", "<base", "action=",
        ] {
            assert!(!html.contains(forbidden), "{name}: {forbidden}");
        }
        let handler = |word: &str| word.starts_with("on") && word.contains('=');
        assert!(!html.split_whitespace().any(handler), "{name}");
        // Nothing moves by itself, so there is nothing to switch off either.
        for forbidden in ["url(", "@import", "@font-face", "animation", "transition"] {
            for css in [LOOK, FEED_CSS, FACTS_CSS, PERMIT_CSS, css, ATTACH_CSS] {
                assert!(!css.contains(forbidden), "{name}: {forbidden}");
            }
        }
    }
}
/// Text of a chat becomes a text node and nothing else, and only two switches
/// are remembered.
#[test]
fn no_script_makes_markup_or_keeps_what_it_saw() {
    let [desktop, terminal] = PAGES.map(|page| page[3]);
    let all = [SCRIPTS.concat().as_str(), WORKER, desktop, terminal].concat();
    for forbidden in [
        "innerHTML",
        "outerHTML",
        "insertAdjacent",
        "setHTML",
        "DOMParser",
        "createContextualFragment",
        "document.write",
        "eval(",
        "Function(",
        "import(",
        ".href",
        ".cookie",
        "sessionStorage",
        "indexedDB",
    ] {
        assert!(!all.contains(forbidden), "{forbidden}");
    }
    assert_eq!(all.matches(".src").count(), 1);
    assert!(ATTACH.contains(r#"url.startsWith("blob:")"#) && ATTACH.contains("image.src = url"));
    // The only address is the name of the drawing language.
    assert_eq!(all.matches("://").count(), 1);
    assert!(PARTS.contains("\"http://www.w3.org/2000/svg\""));
    assert_eq!(desktop.matches("localStorage").count(), 2);
    assert_eq!(desktop.matches("Item(name").count(), 2);
    let keys = |word: &str| desktop.matches(&format!("{word}\"")).count();
    assert_eq!((keys("name = \"summary"), keys("\"notes")), (2, 5));
    assert_eq!(all.matches("localStorage").count(), 2);
}

/// A browser writes a field to the disk of its device, sent or not, so that it
/// can bring it back. It may also hand the words to a service for spelling.
#[test]
fn the_browser_is_told_to_forget_what_is_typed() {
    for [name, html, _, _] in PAGES {
        let mut drafts = 0;
        for tag in html.split('<').map(|tag| tag.split('>').next().unwrap()) {
            let draft = tag.starts_with("textarea");
            let typed = tag.starts_with("input") && !tag.contains("type=\"checkbox\"");
            if draft || typed {
                assert!(tag.contains("autocomplete=\"off\""), "{name}: {tag}");
            }
            if draft {
                assert!(tag.contains("spellcheck=\"false\""), "{name}: {tag}");
                drafts += 1
            }
        }
        assert_eq!(drafts, 1, "{name}");
    }
}

#[test]
fn everything_a_script_asks_for_is_on_its_page() {
    for [name, html, _, script] in PAGES {
        let once = |id: &str| {
            let found = html.matches(&format!(" id=\"{id}\"")).count();
            assert_eq!(found, 1, "{name}: {id}");
        };
        for script in SCRIPTS.into_iter().chain([script]) {
            for rest in script.split("$(\"").skip(1) {
                once(unquoted(rest.split(')').next().unwrap()));
            }
        }
        for link in ["for=\"", "aria-labelledby=\"", "aria-describedby=\""] {
            for rest in html.split(link).skip(1) {
                once(rest.split('"').next().unwrap());
            }
        }
        // A sign that is not drawn would leave a button without a face.
        for rest in html.split("data-sign=\"").skip(1) {
            let sign = rest.split('"').next().unwrap();
            assert!(PARTS.contains(&format!("\n  {sign}:")), "{name}: {sign}");
        }
    }
}

/// A request reads on the phone as it does in the window: the same names for its fields
/// and for what it does, and nothing is left out that the window shows.
#[test]
fn a_request_has_the_words_of_the_card_in_the_app() {
    let script = unix(PERMIT);
    let wish = unix(include_str!("../permit/wish.rs"));
    let card = unix(include_str!("../permit.rs"));
    let arms = |text: &str| -> HashMap<String, String> {
        let arms = text
            .split("\",\n")
            .filter_map(|arm| arm.split_once(" => \""));
        let named = arms.flat_map(|(names, label)| {
            let label = label.trim_matches(['"', ',', '\n', ' ']).to_owned();
            let names = names.split('|').map(|name| unquoted(name).to_owned());
            names
                .map(move |name| (name, label.clone()))
                .collect::<Vec<_>>()
        });
        named.collect()
    };
    let labels = arms(between(&wish, "match key {\n", "        other => other"));
    let wishes = arms(between(
        &card,
        "Some(match action {\n",
        "        _ => return None",
    ));
    for (table, all, least) in [("FIELDS", labels, 20), ("WISHES", wishes, 18)] {
        let rows = entries(&script, table);
        assert!(rows.len() >= least, "{table}");
        for row in rows {
            let (name, label) = row.split_once(": ").unwrap();
            let app = all.get(unquoted(name)).map(String::as_str);
            assert_eq!(app, Some(unquoted(label)), "{table}: {name}");
        }
    }
    let quiet = between(&wish, "fn silent(key: &str) -> bool {", "\n}\n");
    for name in between(&script, "const SILENT = [", "\n]").split(',') {
        let name = name.trim();
        assert!(name.is_empty() || quiet.contains(name), "{name}");
    }
}
