//! Local progress and explicitly saved panel presets. The active screen bucket
//! is window state and is never part of the persisted preferences.
use super::*;
use huddlemux_core::json::Value;
use serde_json::json;

const LIMIT: usize = 64;
type Order = [Panel; Panel::ALL.len()];

#[derive(Clone, Debug, Default)]
pub(crate) struct Preferences {
    pub(super) lesson: usize,
    pub(super) done: [bool; LESSONS.len()],
    pub(super) since: String,
    layouts: Vec<Snapshot>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    project: String,
    screen: u8,
    base: Layout,
    left: f32,
    right: f32,
    beside: f32,
    bottom: f32,
    sidebar: bool,
    aside: bool,
    tasks: bool,
    tab: Panel,
    folded: Vec<String>,
    tools: Order,
}

#[derive(Default)]
pub(crate) struct Active {
    key: Option<(String, u8)>,
    tools: Option<Order>,
}

impl Preferences {
    pub(crate) fn parse(v: &Value<'_>) -> Self {
        let mut prefs = Self {
            since: v["since"].text().into(),
            ..Self::default()
        };
        for (i, l) in LESSONS.iter().enumerate() {
            if l.command == v["lesson"].text() {
                prefs.lesson = i;
            }
            prefs.done[i] = v["done"].items().iter().any(|id| id.text() == l.command);
        }
        for item in v["layouts"].items().iter().take(LIMIT) {
            let Some(base) = Layout::read(item["base"].text()) else {
                continue;
            };
            let Some(screen) = item["screen"].number::<u8>().filter(|&n| n < 8) else {
                continue;
            };
            let mut tools = Panel::ALL;
            for (i, id) in item["tools"].items().iter().take(tools.len()).enumerate() {
                if let Some(j) = tools[i..].iter().position(|tab| tab.name() == id.text()) {
                    tools.swap(i, i + j);
                }
            }
            prefs.layouts.push(Snapshot {
                project: item["project"].text().into(),
                screen,
                base,
                tools,
                left: item["left"]
                    .number::<f32>()
                    .unwrap_or(256.)
                    .clamp(216., 380.),
                right: item["right"]
                    .number::<f32>()
                    .unwrap_or(340.)
                    .clamp(300., 520.),
                beside: item["beside"]
                    .number::<f32>()
                    .unwrap_or(0.)
                    .clamp(0., 4000.),
                bottom: item["bottom"]
                    .number::<f32>()
                    .unwrap_or(248.)
                    .clamp(146., 500.),
                sidebar: item["sidebar"].yes(),
                aside: item["aside"].yes(),
                tasks: item["tasks"].yes(),
                tab: Panel::named(item["tab"].text()),
                folded: item["folded"]
                    .items()
                    .iter()
                    .take(32)
                    .map(|v| v.text().into())
                    .collect(),
            });
        }
        prefs
    }

    pub(crate) fn encode(&self) -> serde_json::Value {
        let done = LESSONS
            .iter()
            .zip(self.done)
            .filter_map(|(l, done)| done.then_some(l.command))
            .collect::<Vec<_>>();
        let layouts = self
            .layouts
            .iter()
            .map(|s| {
                json!({
                    "project": s.project, "screen": s.screen, "base": s.base.key(),
                    "left":s.left, "right":s.right, "beside":s.beside, "bottom":s.bottom,
                    "sidebar":s.sidebar, "aside":s.aside, "tasks":s.tasks,
                    "tab":s.tab.name(), "folded":s.folded, "tools":s.tools.map(Panel::name)
                })
            })
            .collect::<Vec<_>>();
        json!({"lesson":LESSONS[self.lesson].command,"done":done,"since":self.since,"layouts":layouts})
    }
}

impl App {
    fn workspace_key(&self) -> (String, u8) {
        let width = [990., 1180., 1500.].partition_point(|&w| self.width >= w);
        (
            self.profile_key(),
            width as u8 + 4 * u8::from(self.height >= 760.),
        )
    }

    pub(crate) fn panel_tools(&self) -> Order {
        self.extra.suite.active_layout.tools.unwrap_or(Panel::ALL)
    }

    pub(super) fn move_tool_first(&mut self, tool: Panel) {
        let mut tools = self
            .extra
            .suite
            .guide
            .order
            .unwrap_or_else(|| self.panel_tools());
        if let Some(i) = tools.iter().position(|&t| t == tool) {
            tools[..=i].rotate_right(1);
            self.extra.suite.guide.order = Some(tools);
        }
    }

    pub(super) fn save_workspace(&mut self) -> Task<Msg> {
        let (project, screen) = self.workspace_key();
        if let Some(order) = self.extra.suite.guide.order.take() {
            self.extra.suite.active_layout.tools = Some(order);
        }
        let snapshot = Snapshot {
            project: project.clone(),
            screen,
            base: self.prefs.layout.unwrap_or(Layout::Code),
            left: self.prefs.left,
            right: self.prefs.right,
            beside: self.prefs.beside,
            bottom: self.prefs.bottom,
            sidebar: self.wide_left,
            aside: self.right,
            tasks: self.tasks,
            tab: self.prefs.tab,
            folded: self.prefs.details_folded.clone(),
            tools: self.panel_tools(),
        };
        let layouts = &mut self.prefs.guide.layouts;
        layouts.retain(|s| s.project != project || s.screen != screen);
        layouts.insert(0, snapshot);
        layouts.truncate(LIMIT);
        self.extra.suite.active_layout.key = Some((project, screen));
        self.extra.card = None;
        self.save()
    }

    pub(super) fn reset_workspace(&mut self) -> Task<Msg> {
        let (project, screen) = self.workspace_key();
        self.prefs
            .guide
            .layouts
            .retain(|s| s.project != project || s.screen != screen);
        self.standard_workspace(self.prefs.layout.unwrap_or(Layout::Code));
        self.extra.suite.active_layout.key = Some((project, screen));
        self.extra.card = None;
        self.save()
    }

    pub(super) fn standard_workspace(&mut self, base: Layout) {
        self.extra.suite.active_layout.tools = None;
        self.prefs.right = 340.;
        self.prefs.beside = 0.;
        self.prefs.bottom = 248.;
        self.prefs.details_folded.clear();
        self.right = false;
        self.workspace_layout(base);
    }

    pub(crate) fn restore_panel_layout(&mut self) {
        if self.prefs.guide.layouts.is_empty() || self.is_mini() {
            return;
        }
        let key = self.workspace_key();
        let active = &mut self.extra.suite.active_layout;
        if active.key.as_ref() == Some(&key) {
            return;
        }
        let previous = active.key.replace(key.clone());
        let layouts = &self.prefs.guide.layouts;
        let Some(s) = layouts
            .iter()
            .find(|s| s.project == key.0 && s.screen == key.1)
            .cloned()
        else {
            if previous.is_none()
                || layouts.iter().any(|s| {
                    previous
                        .as_ref()
                        .is_some_and(|k| k.0 == s.project && k.1 == s.screen)
                })
            {
                // At the start it is the one that the user has chosen, saved for no project.
                let chosen = self.prefs.layout.filter(|_| previous.is_none());
                self.standard_workspace(chosen.unwrap_or(Layout::Code));
            }
            return;
        };
        self.workspace_layout(s.base);
        self.prefs.left = s.left;
        self.prefs.right = s.right;
        self.prefs.beside = s.beside;
        self.prefs.bottom = s.bottom;
        self.prefs.tab = s.tab;
        self.prefs.details_folded = s.folded;
        self.wide_left = s.sidebar;
        self.left = self.width >= 990. && s.sidebar;
        self.prefs.aside = s.aside;
        self.right = false;
        self.right = s.aside && self.docked();
        self.tasks = s.tasks;
        self.extra.suite.active_layout.tools = Some(s.tools);
    }

    pub(super) fn custom_layout<'a>(&self, mut body: Column<'a, Msg>, c: Ink) -> Column<'a, Msg> {
        let mut tools = row![].spacing(5);
        for tab in self
            .extra
            .suite
            .guide
            .order
            .unwrap_or_else(|| self.panel_tools())
        {
            tools = tools.push(button(tab.title(), false, event(Action::First(tab))));
        }
        let (project, screen) = self.workspace_key();
        let saved = self
            .prefs
            .guide
            .layouts
            .iter()
            .any(|s| s.project == project && s.screen == screen);
        body = body.push(small("Sağ panelde ilk sıraya taşımak istediğin aracı seç.", c.muted))
            .push(tools.wrap())
            .push(small("Panel ölçüleri, açık bölümler ve araç sırası bu proje ve pencere boyutu için saklanır.", c.muted));
        body.push(
            row![
                button(
                    if saved {
                        "Düzeni güncelle"
                    } else {
                        "Düzeni kaydet"
                    },
                    true,
                    event(Action::SaveLayout)
                ),
                button("Düzeni sıfırla", false, event(Action::ResetLayout))
            ]
            .spacing(6)
            .wrap(),
        )
    }
}
