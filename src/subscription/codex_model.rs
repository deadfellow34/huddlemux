//! OpenAI can put another model in the place of the chosen one. That counts for one turn.
use crate::{
    catalog::means,
    hud::Hud,
    model::clean,
    stream::{Event, Sink},
};

#[derive(Default)]
pub(super) struct Stead {
    /// The model that the window knew before, and the one that stands there now.
    models: Option<(String, String)>,
}
impl Stead {
    pub fn put(&mut self, model: &str, out: &mut dyn Sink) {
        let model = clean(model);
        out.event(Event::Notice(format!(
            "OpenAI bu yanıtı başka bir modelle yazıyor: {model}"
        )));
        let hud = out.state();
        let before = self.models.take().map(|(before, _)| before);
        let before = before.unwrap_or_else(|| hud.model.clone());
        self.models = Some((before, model.clone()));
        hud.model_changed(model);
        out.refresh()
    }
    /// The next turn begins. `chosen` is what the user wants, which can be that very model.
    pub fn over(&mut self, chosen: Option<&str>, hud: &mut Hud) {
        if let Some((before, now)) = self.models.take()
            && hud.model == now
            && !chosen.is_some_and(|chosen| means(chosen, &now))
        {
            hud.model_changed(before)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::{
        stream::Sink,
        subscription::{codex_stop::tests::conn, window::Window},
    };

    /// The model that the window shows after the first answer and after the second one.
    /// Between them it keeps what it knows, as it does in a chat without a chosen model.
    fn shown(chosen: Option<&str>) -> [String; 2] {
        let turn = |id: u32, more: &str| {
            format!(
                r#"read ask; echo '{{"id":{id},"result":{{"turn":{{"id":"t{id}"}}}}}}{more}
{{"method":"turn/completed","params":{{"threadId":"d","turn":{{"id":"t{id}","status":"completed"}}}}}}'"#
            )
        };
        let other = r#"
{"method":"model/rerouted","params":{"threadId":"d","turnId":"t5","fromModel":"gpt-x","toModel":"gpt-y","reason":"highRiskCyberActivity"}}"#;
        let mut codex = conn(&format!("{}; {}; read end", turn(5, other), turn(6, "")));
        let mut window = Window::new();
        window.state().model = "gpt-x".into();
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        let first = window.state().model.clone();
        codex.model = chosen.map(str::to_owned);
        codex.codex_turn(Some("[]"), &mut window).unwrap();
        assert_eq!(window.told.len(), 1);
        [first, window.state().model.clone()]
    }

    #[test]
    fn a_model_that_stood_in_for_one_answer_is_not_named_for_the_next_one() {
        assert_eq!(shown(None), ["gpt-y", "gpt-x"]);
        // Now the user wants the other one.
        assert_eq!(shown(Some("gpt-y")), ["gpt-y", "gpt-y"]);
    }
}
