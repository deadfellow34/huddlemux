//! Project-scoped, opt-in history controls. Never apply a late result to another project.
use super::{Act, App, Dialog, El, Ink, Look, Msg, Task, extra, glyph, press, press_small, small};
use crate::lang::pick;
use huddlemux_core::{json as wire, remote::bridge::history, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Row, column, container, progress_bar, row, space},
};
use serde_json::{Value, json};

#[derive(Default)]
pub struct State {
    key: String,
    status: Value,
    busy: bool,
    confirm: bool,
    limits: Option<Value>,
    error: String,
    revision: u64,
    query: String,
    offset: u64,
    applied: String,
    anchor: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Confirm,
    Query(String),
    Anchor(String, String),
    Apply(String, Value),
    Loaded(String, u64, Result<Value, String>),
}

fn msg(a: Action) -> Msg {
    Act::History(a).into()
}

impl App {
    fn supports_history_range(&self) -> bool {
        self.current().ssh.is_none()
            || self
                .ssh_link()
                .is_some_and(|link| link.knows("history-range-v1"))
    }

    pub(super) fn history_act(&mut self, action: Action) -> Task<Msg> {
        let key = self.profile_key();
        let writable = self.may_work();
        let range = self.supports_history_range();
        let h = &mut self.extra.suite.history;
        let mut request = match action {
            Action::Open => {
                h.anchor = None;
                h.query.clear();
                h.offset = 0;
                h.key = key.clone();
                h.status = Value::Null;
                json!({"action":"status"})
            }
            Action::Anchor(k, item)
                if k == key
                    && h.key == key
                    && !h.busy
                    && writable
                    && range
                    && h.status["points"]
                        .as_array()
                        .is_some_and(|rows| rows.iter().any(|p| p["id"] == item)) =>
            {
                if h.anchor.as_ref() == Some(&item) {
                    h.anchor = None;
                    return Task::none();
                }
                let Some(first) = h.anchor.take() else {
                    h.anchor = Some(item);
                    return Task::none();
                };
                json!({"action":"compare","item_id":first,"other":item})
            }
            Action::Query(q) if h.key == key && !h.busy => {
                h.query = q;
                return Task::none();
            }
            Action::Confirm if h.key == key && writable && !h.busy => {
                h.confirm = !h.confirm;
                return Task::none();
            }
            Action::Apply(k, req)
                if k == key
                    && k == h.key
                    && !h.busy
                    && writable
                    && (range || req["action"] != "compare")
                    && (req["action"] != "clear" || h.confirm) =>
            {
                if req["action"] == "configure" && h.limits.as_ref() != Some(&req) {
                    h.limits = Some(req);
                    return Task::none();
                }
                h.anchor = None;
                req
            }
            Action::Loaded(k, revision, res) if k == h.key && revision == h.revision => {
                h.busy = false;
                match res {
                    Ok(v) => {
                        if v["review"]["files"].is_array() {
                            h.offset = v["review"]["offset"].as_u64().unwrap_or_default();
                            h.applied = v["review"]["query"].as_str().unwrap_or_default().into();
                            h.query = h.applied.clone();
                        }
                        h.status = v
                    }
                    Err(why) => h.error = why,
                }
                return Task::none();
            }
            _ => return Task::none(),
        };
        h.limits = None;
        h.busy = true;
        h.confirm = false;
        h.error.clear();
        h.revision = h.revision.wrapping_add(1);
        let revision = h.revision;
        request["op"] = json!("history-v1");
        let local = request.clone();
        let checks = if request["action"] == "compare" && request["name"].is_null() {
            self.timeline_act(super::timeline::Action::Open)
        } else {
            Task::none()
        };
        let read = self.suite_bridge(
            request,
            Ok,
            move |dir| {
                let raw = local.to_string();
                let v = wire::parse(raw.as_bytes()).ok_or("Geçersiz istek.")?;
                let data = history::handle(&dir, &v, false)?;
                serde_json::from_str(&data).map_err(|e| e.to_string())
            },
            move |r| msg(Action::Loaded(key.clone(), revision, r)),
        );
        Task::batch([read, checks])
    }
    pub(super) fn history_card(&self, c: Ink) -> El<'_> {
        let h = &self.extra.suite.history;
        let current = self.profile_key() == h.key;
        let writable = self.may_work() && !h.busy && current;
        let act = |req| writable.then(|| msg(Action::Apply(h.key.clone(), req)));
        let mut body = column![
            small(self.current().chat.cwd.display().to_string(), c.muted),
            small(
                "Dosyalar projenin bulunduğu makinede saklanır. Kapatmak eski kayıtları silmez.",
                c.muted
            ),
            h.busy.then(|| small("Bekleniyor…", c.muted)),
            (!h.error.is_empty()).then(|| small(&h.error, c.red))
        ];
        let s = &h.status;
        if current && let Some(enabled) = s["enabled"].as_bool() {
            let days = s["days"].as_u64().unwrap_or(14);
            let mb = s["limit"].as_u64().unwrap_or(1024).max(1);
            let used = s["used"].as_u64().unwrap_or(0) as f32 / 1048576.;
            let set = |on: bool, d: u64, m: u64| {
                act(json!({"action":"configure","enabled":on,"days":d,"limit":m,"confirmed":true}))
            };
            let options = |vals: &[u64], is_days: bool| {
                Row::with_children(vals.iter().map(|&n| {
                    let selected = if is_days { days == n } else { mb == n };
                    let label = if is_days {
                        n.to_string()
                    } else if n >= 1024 {
                        format!("{} GB", n / 1024)
                    } else {
                        format!("{n} MB")
                    };
                    press_small(
                        label,
                        if selected {
                            Look::Primary
                        } else {
                            Look::Outline
                        },
                        if selected {
                            None
                        } else if is_days {
                            set(enabled, n, mb)
                        } else {
                            set(enabled, days, n)
                        },
                    )
                }))
                .spacing(4)
            };
            body = body
                .push(
                    row![
                        small("Kalıcı proje geçmişi", c.fg),
                        space().width(Fill),
                        press(
                            if enabled { "Kapat" } else { "Etkinleştir" },
                            Look::Outline,
                            act(json!({"action":"recording","enabled":!enabled}))
                        )
                    ]
                    .align_y(Center),
                )
                .push(small(format!("{used:.1} MB / {mb} MB · {days} gün"), c.fg))
                .push(progress_bar(0.0..=mb as f32, used.min(mb as f32)).girth(5.));
            if self.current().ssh.is_some() {
                body = body.push(small(
                    "Süre ve disk sınırını uzak bilgisayardan değiştirebilirsin.",
                    c.muted,
                ));
            } else if let Some(req) = &h.limits {
                body=body.push(small(format!("{} gün · {} MB",req["days"],req["limit"]),c.fg))
                    .push(small("Bu sınırlar tüm projelere uygulanır. Sınırı aşan sabitlenmemiş kayıtlar silinebilir.",c.gold))
                    .push(row![press("Vazgeç",Look::Plain,Some(msg(Action::Open))),
                        press("Sınırları uygula",Look::Danger,act(req.clone()))].spacing(6));
            } else {
                body = body
                    .push(small(
                        "Saklama süresi (gün) · Bu makinedeki tüm projeler",
                        c.muted,
                    ))
                    .push(options(&[1, 3, 7, 14, 30, 90], true))
                    .push(options(&[250, 500, 1024, 2048, 5120], false));
            }
            for name in ["warning", "output"] {
                if let Some(t) = s[name].as_str().filter(|s| !s.is_empty()) {
                    body = body.push(small(t, c.gold))
                }
            }
            let r = &s["review"];
            if let Some(range) = r["range"].as_array().filter(|r| r.len() == 2) {
                let at = |k: &str| r[k].as_i64().unwrap_or_default();
                let (from, to) = (at("from"), at("to"));
                let stamp = |n| format!("{} {}", time::calendar(n), time::clock(n));
                let total = r["total"].as_u64().unwrap_or(0);
                let offset = r["offset"].as_u64().unwrap_or(0);
                let known = total.saturating_sub(r["unknown"].as_u64().unwrap_or_default());
                let page = |skip: u64, name: &str| {
                    act(
                        json!({"action":"compare","item_id":range[0],"other":range[1],"offset":skip,"name":name}),
                    )
                };
                body = body
                    .push(small(
                        format!(
                            "{} → {}  ·  {known} {}",
                            stamp(from),
                            stamp(to),
                            pick("dosya değişti", "files changed")
                        ),
                        c.fg,
                    ))
                    .push(self.range_checks(from, to, c));
                if r["omitted"].as_u64() != Some(0) || !enabled {
                    body=body.push(small(pick("Kayıt eksik veya kayıt alma kapalı. Yalnızca arşivde doğrulanabilen farklar sayıldı.","Recording is off or incomplete. Only verified differences are counted."),c.gold));
                }
                if let Some(name) = r["name"].as_str().filter(|s| !s.is_empty()) {
                    body = body.push(small(name, c.fg));
                    let patch = match r["patch"].as_str() {
                        Some("") => pick(
                            "Metin farkı yok. Dosya türü, izin veya satır sonu değişmiş olabilir.",
                            "No text changes. Check file status, mode or line endings.",
                        ),
                        Some(text) => text,
                        None => pick(
                            "İkili, eksik veya 1 MB üzerindeki içerik önizlenemez.",
                            "Preview unavailable for binary, incomplete or over 1 MB files.",
                        ),
                    };
                    body = body.push(
                        iced::widget::text(patch)
                            .font(crate::theme::mono())
                            .size(13)
                            .color(c.fg),
                    );
                    if r["more"] == true {
                        body = body.push(small(
                            pick("Önizleme 64 KiB ile sınırlı.", "Preview limited to 64 KiB."),
                            c.gold,
                        ))
                    }
                    body = body.push(press_small(
                        pick("Dosyalara dön", "Back to files"),
                        Look::Outline,
                        page(offset, ""),
                    ));
                } else {
                    for item in r["rows"].as_array().into_iter().flatten() {
                        let name = item[0].as_str().unwrap_or_default();
                        let (mark, color) = match item[1].as_str() {
                            Some("added") => ("+", c.success),
                            Some("removed") => ("−", c.red),
                            Some("modified") => ("Δ", c.fg),
                            _ => ("?", c.gold),
                        };
                        body = body.push(
                            row![
                                container(small(format!("{mark}  {name}"), color)).width(Fill),
                                if mark == "?" {
                                    small(pick("Eksik kayıt", "Incomplete"), c.gold)
                                } else {
                                    press_small(
                                        pick("Fark", "Diff"),
                                        Look::Outline,
                                        page(offset, name),
                                    )
                                }
                            ]
                            .align_y(Center),
                        );
                    }
                    if total > 30 {
                        body = body.push(
                            row![
                                press_small(
                                    "←",
                                    Look::Outline,
                                    if offset > 0 {
                                        page(offset.saturating_sub(30), "")
                                    } else {
                                        None
                                    }
                                ),
                                small(
                                    format!("{} / {total}", offset.saturating_add(30).min(total)),
                                    c.muted
                                ),
                                press_small(
                                    "→",
                                    Look::Outline,
                                    if offset.saturating_add(30) < total {
                                        page(offset + 30, "")
                                    } else {
                                        None
                                    }
                                )
                            ]
                            .align_y(Center)
                            .spacing(6),
                        );
                    }
                }
                body = body.push(press_small(
                    pick("Kayıtlara dön", "Back to snapshots"),
                    Look::Plain,
                    (!h.busy).then(|| msg(Action::Open)),
                ));
            } else if let Some(id) = r["id"].as_str() {
                body = body.push(small(
                    "Seçici geri alma · Düzenlenmiş metin dosyaları (en fazla 1 MB)",
                    c.fg,
                ));
                let page = |offset, query: &str| {
                    act(json!({"action":"files","item_id":id,"offset":offset,"query":query}))
                };
                if let Some(files) = r["files"].as_array() {
                    let total = r["total"].as_u64().unwrap_or_default();
                    body = body.push(
                        row![
                            super::field("Dosya ara", &h.query).on_input(|q| msg(Action::Query(q))),
                            press_small("Ara", Look::Outline, page(0, &h.query)),
                            press_small(
                                "←",
                                Look::Outline,
                                if h.offset > 0 {
                                    page(h.offset.saturating_sub(50), &h.applied)
                                } else {
                                    None
                                }
                            ),
                            small(format!("{} / {total}", h.offset + files.len() as u64), c.fg),
                            press_small(
                                "→",
                                Look::Outline,
                                if h.offset + 50 < total {
                                    page(h.offset + 50, &h.applied)
                                } else {
                                    None
                                }
                            )
                        ]
                        .spacing(5)
                        .align_y(Center),
                    );
                    if files.is_empty() {
                        body = body.push(small("Uygun dosya yok.", c.muted))
                    }
                    for f in files {
                        body = body.push(
                            row![
                                container(small(f.as_str().unwrap_or_default(), c.fg)).width(Fill),
                                press_small(
                                    "Önizle",
                                    Look::Outline,
                                    act(json!({"action":"undo","item_id":id,"name":f}))
                                )
                            ]
                            .align_y(Center),
                        );
                    }
                } else if let Some(preview) = r["preview"].as_str() {
                    body = body.push(small(r["name"].as_str().unwrap_or_default(), c.fg));
                    let conflict = r["confirm"].as_str() == Some("");
                    if conflict {
                        body = body.push(small(
                            "Dosyada çakışma var. Arşivden bir blok seçip önizleyin.",
                            c.fg,
                        ));
                    }
                    let parts: Vec<_> = preview.split("\n@@ #").collect();
                    for (i, part) in parts.iter().enumerate() {
                        let text = if i == 0 {
                            part.to_string()
                        } else {
                            format!("@@ #{part}")
                        };
                        body = body.push(iced::widget::text(text).size(13).color(c.fg));
                        if parts.len() > 1 && !r["block"].is_number() {
                            body = body.push(press_small("Bu bloğu seç", Look::Outline,
                                act(json!({"action":"undo","item_id":id,"name":r["name"],"block":i}))));
                        }
                    }
                    body = body.push(row![
                        press("Dosyalara dön", Look::Outline, page(h.offset, &h.applied)),
                        press(if r["block"].is_number() { "Bu bloğu geri al" } else { "Dosyadaki turu geri al" },
                            Look::Danger, if conflict { None } else { act(json!({"action":"undo","item_id":id,"name":r["name"],"block":r["block"],"confirm":r["confirm"]})) })
                    ].spacing(6));
                }
                body = body.push(press_small(
                    "Vazgeç",
                    Look::Plain,
                    act(json!({"action":"status"})),
                ));
            } else if let Some(points) = s["points"].as_array() {
                let can_compare = points.len() >= 2 && self.supports_history_range();
                if !can_compare && points.len() >= 2 {
                    body = body.push(small(
                        pick(
                            "Kayıtları karşılaştırmak için uzak Huddlemux’u güncelle.",
                            "Update Huddlemux on the remote computer to compare snapshots.",
                        ),
                        c.muted,
                    ));
                }
                if can_compare {
                    body = body.push(small(
                        pick(
                            "Net farkı görmek için iki kayıt seç. Her kayıt o turun son durumudur.",
                            "Choose two snapshots to see net changes between turn ends.",
                        ),
                        c.muted,
                    ));
                }
                if points.is_empty() {
                    body = body.push(small("Henüz anlık görüntü yok.", c.muted))
                }
                for p in points {
                    let at = p["at"].as_i64().unwrap_or(0);
                    let pinned = p["pinned"].as_bool().unwrap_or(false);
                    let item = p["id"].as_str().unwrap_or_default();
                    let anchor = h.anchor.as_deref() == Some(item);
                    body = body.push(
                        row![
                            column![
                                small(
                                    format!(
                                        "{} · {} · #{}",
                                        time::calendar(at),
                                        time::clock(at),
                                        item.get(item.len().saturating_sub(6)..)
                                            .unwrap_or_default()
                                    ),
                                    c.fg
                                ),
                                small(format!("{} Δ   {} ⊘", p["changed"], p["omitted"]), c.muted)
                            ]
                            .width(Fill),
                            can_compare.then(|| press_small(
                                if anchor {
                                    pick("Seçildi", "Selected")
                                } else if h.anchor.is_some() {
                                    pick("Karşılaştır", "Compare")
                                } else {
                                    pick("Seç", "Select")
                                },
                                if anchor { Look::Primary } else { Look::Plain },
                                writable.then(|| msg(Action::Anchor(h.key.clone(), item.into())))
                            )),
                            press_small(
                                if pinned {
                                    "Sabitlemeyi kaldır"
                                } else {
                                    "Sabitle"
                                },
                                Look::Plain,
                                act(json!({"action":"pin","item_id":p["id"],"pinned":!pinned}))
                            ),
                            press_small(
                                "Geri al…",
                                Look::Plain,
                                act(json!({"action":"files","item_id":p["id"]}))
                            ),
                            press_small(
                                "Ayrı klasöre çıkar",
                                Look::Outline,
                                act(json!({"action":"extract","item_id":p["id"]}))
                            )
                        ]
                        .spacing(6)
                        .align_y(Center),
                    )
                }
                if !points.is_empty() {
                    body = if h.confirm {
                        body.push(small(
                            "Bu projenin sabitlenmemiş kayıtları silinecek.",
                            c.gold,
                        ))
                        .push(row![
                            press("Vazgeç", Look::Plain, Some(msg(Action::Confirm))),
                            press(
                                "Sil",
                                Look::Danger,
                                act(json!({"action":"clear","confirmed":true}))
                            )
                        ])
                    } else {
                        body.push(press(
                            "Geçmişi temizle",
                            Look::Outline,
                            writable.then(|| msg(Action::Confirm)),
                        ))
                    };
                }
            }
        }
        self.dialog(
            Dialog {
                title: super::DialogKind::History.title().into(),
                sign: glyph("clock", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Yenile",
                        Look::Outline,
                        (!h.busy).then(|| msg(Action::Open))
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 780.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{WINDOW, Window};

    #[test]
    fn comparing_points_is_scoped_to_the_current_project_and_current_list() {
        let (mut app, _) = App::new();
        let _ = app.update(Msg::Size(WINDOW));
        app.tab().chat.cwd = "/example".into();
        let key = app.profile_key();
        let h = &mut app.extra.suite.history;
        h.key = key.clone();
        h.status = json!({"enabled":true, "points":[{"id":"a"},{"id":"b"}]});
        let mut w = Window::of(WINDOW);
        let labels = w.read(app.history_card(app.ink()));
        assert_eq!(labels.iter().filter(|s| *s == "Seç").count(), 2);
        let _ = app.history_act(Action::Anchor(key.clone(), "missing".into()));
        assert!(app.extra.suite.history.anchor.is_none());
        let _ = app.history_act(Action::Anchor(key.clone(), "a".into()));
        assert!(
            w.read(app.history_card(app.ink()))
                .iter()
                .any(|s| s == "Karşılaştır")
        );
        app.tab().chat.cwd = "/unrelated".into();
        let _ = app.history_act(Action::Anchor(key.clone(), "b".into()));
        assert!(!app.extra.suite.history.busy);
        app.tab().chat.cwd = "/example".into();
        let _ = app.history_act(Action::Anchor(key, "b".into()));
        assert!(app.extra.suite.history.busy);
        assert!(app.extra.suite.history.anchor.is_none());
    }
}
