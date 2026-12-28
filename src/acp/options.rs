use super::*;
fn choices(list: &Value<'_>, out: &mut Vec<(String, String)>) {
    for item in list.items() {
        if item["options"].exists() {
            choices(&item["options"], out);
            continue;
        }
        let id = item["value"].text();
        if !id.is_empty() {
            out.push((id.into(), clean(item["name"].text())))
        }
    }
}
fn legacy(v: &Value<'_>, method: &str, label: &str) -> OptionList {
    let (current, list, key) = if method == "session/set_mode" {
        ("currentModeId", "availableModes", "id")
    } else {
        ("currentModelId", "availableModels", "modelId")
    };
    OptionList {
        id: key.into(),
        label: label.into(),
        current: v[current].text().into(),
        method: method.into(),
        items: v[list]
            .items()
            .iter()
            .filter_map(|o| {
                let id = o[key].text();
                (!id.is_empty()).then(|| (id.into(), clean(o["name"].text())))
            })
            .collect(),
    }
}
/// The model of the list that this name begins with, and the effort behind it.
fn offered<'a>(list: &'a OptionList, name: &'a str) -> Option<(&'a str, &'a str)> {
    let ids = list.items.iter().map(|(id, _)| id.as_str());
    let fits = ids.filter_map(|id| match name.strip_prefix(id)? {
        "" => Some((id, "")),
        rest => Some((id, rest.strip_prefix('-')?)),
    });
    fits.max_by_key(|(id, _)| id.len())
}
impl Client {
    pub(super) fn options(&mut self, r: &Value<'_>) {
        let mut s = self.settings.clone();
        if r["configOptions"].exists() {
            s = Settings::default();
            for o in r["configOptions"].items() {
                let id = o["id"].text();
                if id.is_empty() {
                    continue;
                }
                let mut list = OptionList {
                    id: id.into(),
                    label: clean(o["name"].text()),
                    current: o["currentValue"].text().into(),
                    method: "session/set_config_option".into(),
                    ..Default::default()
                };
                choices(&o["options"], &mut list.items);
                match o["category"].text() {
                    "model" => s.model = list,
                    "mode" => s.mode = list,
                    "thought_level" | "reasoning_effort" => s.effort = list,
                    _ => match id {
                        "model" => s.model = list,
                        "mode" => s.mode = list,
                        "thought_level" if self.profile == Profile::Antigravity => s.effort = list,
                        "effort" | "reasoning_effort" => s.effort = list,
                        _ => {}
                    },
                }
            }
        }
        if r["modes"].exists() && s.mode.items.is_empty() {
            s.mode = legacy(&r["modes"], "session/set_mode", "Mod")
        }
        if r["models"].exists() && s.model.items.is_empty() {
            s.model = legacy(&r["models"], "session/set_model", "Model")
        }
        if !r["currentModeId"].text().is_empty() {
            s.mode.current = r["currentModeId"].text().into()
        }
        self.caps.mode = !s.mode.items.is_empty();
        self.caps.models = !s.model.items.is_empty();
        self.caps.effort = !s.effort.items.is_empty();
        self.settings = s;
        if self.caps.models || self.caps.effort || self.caps.mode {
            let _ = registry::save_options(&self.base, self.profile, &self.settings);
        }
    }
    pub(super) fn publish(&self, out: &mut dyn Sink) {
        let hud = out.state();
        if !self.settings.model.current.is_empty() {
            hud.model_changed(clean(&self.settings.model.current))
        }
        hud.effort = clean(&self.settings.effort.current);
        out.event(Event::Options(Box::new(self.settings.clone()), self.caps))
    }
    /// agy opens an earlier session with its own defaults. What answered there last stands in
    /// its log: the id of the model with the effort behind it. Gives what is set again.
    pub(crate) fn as_before(
        &mut self,
        model: &str,
        effort: Option<&str>,
        out: &mut dyn Sink,
    ) -> Result<(Option<String>, Option<String>)> {
        if self.profile != Profile::Antigravity {
            return Ok((None, None));
        }
        let list = &self.settings.model;
        let named = |(id, level): (&str, &str)| (id.to_owned(), level.to_owned());
        let known = effort.and_then(|level| Some((offered(list, model)?.0.into(), level.into())));
        let logged = || {
            let log = crate::parse::antigravity_calls(&self.transcript()?).ok()?;
            offered(list, &log.1).map(named)
        };
        let before = known.or_else(logged);
        let Some((model, effort)) = before.or_else(|| offered(list, model).map(named)) else {
            return Ok((None, None));
        };
        self.configure("model", &model, out)?;
        let levels = &self.settings.effort.items;
        let effort = Some(effort).filter(|e| levels.iter().any(|(id, _)| id == e));
        if let Some(effort) = &effort {
            self.configure("effort", effort, out)?
        }
        Ok((Some(model), effort))
    }
    pub fn configure(&mut self, kind: &str, value: &str, out: &mut dyn Sink) -> Result<()> {
        let list = match kind {
            "model" => &self.settings.model,
            "effort" => &self.settings.effort,
            "mode" => &self.settings.mode,
            _ => return Err("Bilinmeyen ayar.".into()),
        };
        if !list.items.iter().any(|(id, _)| id == value) {
            return Err(format!(
                "Bu oturumda desteklenmiyor. {kind} · {}",
                clean(value)
            ));
        }
        if value == list.current {
            return Ok(());
        }
        let method = list.method.clone();
        let fields = if method == "session/set_config_option" {
            format!(r#""configId":{},"value":{}"#, quote(&list.id), quote(value))
        } else {
            format!("{}:{}", quote(&list.id), quote(value))
        };
        let params = format!(r#"{{"sessionId":{},{fields}}}"#, quote(&self.remote));
        let line = self.rpc(&method, &params, out)?;
        let r = &json::parse(&line).ok_or(BAD)?["result"];
        if !r["configOptions"].exists() {
            let opt = match kind {
                "model" => {
                    self.settings.effort = OptionList::default();
                    &mut self.settings.model
                }
                "mode" => &mut self.settings.mode,
                _ => &mut self.settings.effort,
            };
            opt.current = value.into()
        }
        self.options(r);
        self.publish(out);
        self.save(out)
    }
}
