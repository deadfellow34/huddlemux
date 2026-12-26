//! Project-scoped, opt-in history controls. Never apply a late result to another project.
use super::{Act, App, Dialog, El, Ink, Look, Msg, Task, extra, glyph, press, press_small, small};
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
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Confirm,
    Apply(String, Value),
    Loaded(String, u64, Result<Value, String>),
}

fn msg(a: Action) -> Msg {
    Act::History(a).into()
}

impl App {
    pub(super) fn history_act(&mut self, action: Action) -> Task<Msg> {
        let key = self.profile_key();
        let writable = self.may_work();
        let h = &mut self.extra.suite.history;
        let mut request = match action {
            Action::Open => {
                h.key = key.clone();
                h.status = Value::Null;
                json!({"action":"status"})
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
                    && (req["action"] != "clear" || h.confirm) =>
            {
                if req["action"] == "configure" && h.limits.as_ref() != Some(&req) {
                    h.limits = Some(req);
                    return Task::none();
                }
                req
            }
            Action::Loaded(k, revision, res) if k == h.key && revision == h.revision => {
                h.busy = false;
                match res {
                    Ok(v) => h.status = v,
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
        self.suite_bridge(
            request,
            Ok,
            move |dir| {
                let raw = local.to_string();
                let v = wire::parse(raw.as_bytes()).ok_or("Geçersiz istek.")?;
                let data = history::handle(&dir, &v, false)?;
                serde_json::from_str(&data).map_err(|e| e.to_string())
            },
            move |r| msg(Action::Loaded(key.clone(), revision, r)),
        )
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
            if let Some(id) = r["id"].as_str() {
                body = body.push(small(
                    "Seçici geri alma · Düzenlenmiş metin dosyaları (en fazla 1 MB)",
                    c.fg,
                ));
                if let Some(files) = r["files"].as_array() {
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
                    if r["total"].as_u64().unwrap_or(0) > 500 {
                        body = body.push(small("İlk 500 dosya gösteriliyor.", c.muted))
                    }
                } else if let Some(preview) = r["preview"].as_str() {
                    body=body.push(small(r["name"].as_str().unwrap_or_default(),c.fg))
                        .push(small("İlk değişen satır gösterilir. Onay, dosyadaki tüm tur değişikliklerini geri alır.",c.gold))
                        .push(small(preview,c.fg))
                        .push(press("Dosyadaki turu geri al",Look::Danger,act(json!({"action":"undo","item_id":id,"name":r["name"],"confirm":r["confirm"]}))));
                }
                body = body.push(press_small(
                    "Vazgeç",
                    Look::Plain,
                    act(json!({"action":"status"})),
                ));
            } else if let Some(points) = s["points"].as_array() {
                if points.is_empty() {
                    body = body.push(small("Henüz anlık görüntü yok.", c.muted))
                }
                for p in points {
                    let at = p["at"].as_i64().unwrap_or(0);
                    let pinned = p["pinned"].as_bool().unwrap_or(false);
                    body = body.push(
                        row![
                            column![
                                small(
                                    format!("{} · {}", time::calendar(at), time::clock(at)),
                                    c.fg
                                ),
                                small(format!("{} Δ   {} ⊘", p["changed"], p["omitted"]), c.muted)
                            ]
                            .width(Fill),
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
                title: "Zaman Makinesi".into(),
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
                width: 650.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}
