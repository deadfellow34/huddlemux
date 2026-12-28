//! Why a request gets no card, told to the user, and the text of a permission
//! card. The module of each provider decides with these, so a reason never
//! disagrees with the answer.
use crate::{
    json::{Value, parse, quote},
    stream::{Tool, ask::CARD, visible},
};

/// Told to the user: what happened and what to do next.
pub(crate) type Why = &'static str;

pub(crate) const LONG: Why = concat!(
    "İstek gösterilemeyecek kadar uzun olduğu için izin verilmedi. ",
    "Daha küçük parçalarla denemesini iste."
);
pub(crate) const EMPTY: Why =
    "İstekte ne yapılacağı yazmadığı için izin verilmedi. Yeniden denemesini iste.";
pub(crate) const DIFF: Why = concat!(
    "Değişikliğin tamamı gösterilemediği için izin verilmedi. ",
    "Daha küçük parçalarla denemesini iste."
);
pub(crate) const UNKNOWN: Why = "Huddlemux bu istek türünü tanımadığı için izin verilmedi. Huddlemux’u güncelleyip yeniden dene.";
pub(crate) const DIRECTORY: Why = concat!(
    "Codex bir dizinin tamamına yazma izni istedi. Huddlemux bunu vermez. ",
    "Dosyaları tek tek değiştirmesini iste."
);
pub(crate) const NETWORK: Why = concat!(
    "Codex ağ erişimi istedi ama hangi sunucuya bağlanacağını yazmadı. ",
    "Gerekiyorsa ağ erişimini Codex ayarlarından aç."
);
pub(crate) const PERMISSIONS: Why = concat!(
    "Codex bütün tur için ek izin istedi ama istediğinin tamamı gösterilemiyor. ",
    "Her işlem için ayrı izin istemesini söyle."
);
pub(crate) const CODEX_QUESTION: Why =
    "Codex sana bir soru sordu ama burada seçim yapılamıyor. Yanıtını mesaj olarak yaz.";
pub(crate) const CODEX_TOOL: Why = concat!(
    "Huddlemux bu MCP aracı için izin soramadığından istek reddedildi. ",
    "Kullanmak istiyorsan araca Codex ayarlarından izin ver."
);
pub(crate) const FORM: Why = concat!(
    "Bir MCP sunucusu senden bilgi istedi ama Huddlemux bunu iletemiyor. ",
    "Sunucunun ayarlarını tamamlayıp yeniden dene."
);
/// The user did answer the form, but not in the way it demands.
pub(crate) const FORM_RULE: Why = concat!(
    "Yanıtın MCP sunucusunun istediği biçimde olmadığı için gönderilmedi. ",
    "Yeniden sormasını iste."
);
pub(crate) const CLAUDE_QUESTION: Why =
    "Claude sana bir soru sordu ama burada seçim yapılamıyor. Yanıtını mesaj olarak yaz.";
pub(crate) const QUESTION: Why = concat!(
    "Sorunun tamamı gösterilemediği için yanıtlanamadı. ",
    "Daha kısa ve az seçenekle sormasını iste."
);
pub(crate) const PLAN: Why = concat!(
    "Claude planı için onay istedi ama burada onaylanamıyor. ",
    "Planı beğendiysen uygulamasını mesajla iste."
);
pub(crate) const CLAUDE_TOOL: Why = concat!(
    "Huddlemux bu araç için izin soramadığından istek reddedildi. ",
    "Kullanmak istiyorsan araca Claude Code ayarlarından izin ver."
);
const AGENT_TOOL: Why = concat!(
    "Huddlemux bu tür araçlar için izin soramadığından istek reddedildi. ",
    "Kullanmak istiyorsan araca ajanın kendi ayarlarından izin ver."
);
// Some agents describe a step only before they ask. Asking again changes nothing.
const UNSAID: Why = concat!(
    "Ajan izin isterken ne yapacağını tam yazmadığı için istek reddedildi. ",
    "Kullanmak istiyorsan araca ajanın kendi ayarlarından izin ver."
);
const ONCE: Why = concat!(
    "Ajan tek seferlik izin seçeneği sunmadığı için istek reddedildi. ",
    "Kalıcı izni yalnızca ajanın kendi ayarlarından verebilirsin."
);
pub(crate) const MANY: Why = concat!(
    "Aynı anda çok fazla izin istendiği için bu istek reddedildi. ",
    "Bekleyenleri yanıtla, sonra yeniden denemesini iste."
);
pub(crate) const FULL: Why =
    "Bu turda çok fazla adım olduğu için izin verilmedi. Kalanını yeni bir mesajla iste.";
/// A deny rule of the user stands in the command.
pub(crate) const RULE: Why = "Bu komut engelli komutlar listende olduğu için çalıştırılmadı.";
/// Only Claude Code takes a note with a refusal. Elsewhere it must not vanish.
pub const UNSENT: Why = "İstek reddedildi ama notun iletilemedi. Notunu mesaj olarak yaz.";
/// Whether a notice tells that an answer of the user did not arrive whole.
pub(crate) fn lost(notice: &str) -> bool {
    notice == UNSENT || notice == FORM_RULE
}

/// A request is shown completely or not at all.
pub(crate) fn card(text: &str) -> Result<String, Why> {
    let text = visible(text);
    match text.len() {
        0 => Err(EMPTY),
        1..=CARD => Ok(text),
        _ => Err(LONG),
    }
}

/// Whether a command line says anything. None when it is neither text nor a list
/// of words: a card would leave out what it cannot read.
fn line(v: &Value<'_>) -> Option<bool> {
    let word = |w: &Value<'_>| matches!(w, Value::String(_));
    match v {
        Value::Null => Some(false),
        Value::String(line) => Some(!line.is_empty()),
        Value::Array(words) if words.iter().all(word) => Some(!words.is_empty()),
        _ => None,
    }
}

/// The title and the paths of a step can be words of the model. A card finds the
/// input of the tool as a line of JSON, so none of their lines may look like one:
/// the card would show a command that is not the one that runs.
fn words(text: &str) -> String {
    let line = |line: &str| match parse(line.as_bytes()) {
        Some(Value::Object(_) | Value::Array(_)) => quote(line),
        _ => line.to_owned(),
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The text of the card for a permission request of an ACP agent. `once` says
/// that the agent offers a permission for this one time.
pub(crate) fn acp(step: &Tool, call: &Value<'_>, once: bool) -> Result<String, Why> {
    let (input, places) = (&call["rawInput"], &call["locations"]);
    let part = |v: &Value<'_>| {
        if v.exists() {
            v.encode()
        } else {
            String::new()
        }
    };
    let mut content = call["content"].items().iter();
    let whole = match step.kind.as_str() {
        "edit" | "delete" | "move" if !step.patch.is_empty() => true,
        // The change did come, but it is broken or far too large.
        "edit" | "delete" | "move" if content.any(|c| c["type"].text() == "diff") => {
            return Err(DIFF);
        }
        "edit" | "delete" | "move" => false,
        "execute" => match (line(&input["command"]), line(&input["cmd"])) {
            (Some(command), Some(cmd)) => command || cmd,
            _ => false,
        },
        "read" | "search" | "fetch" | "think" => input.exists() || !places.items().is_empty(),
        _ => return Err(AGENT_TOOL),
    };
    if !whole || step.name.is_empty() {
        return Err(UNSAID);
    }
    if !once {
        return Err(ONCE);
    }
    card(&format!(
        "{}\n{}\n{}\n{}",
        words(&step.name),
        words(&step.patch),
        part(input),
        part(places)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_acp_request_is_shown_completely_or_explained() {
        let ask = |kind: &str, patch: &str, call: &str, once: bool| {
            let step = Tool {
                kind: kind.into(),
                name: "Adım".into(),
                patch: patch.into(),
                ..Default::default()
            };
            acp(&step, &parse(call.as_bytes()).unwrap(), once)
        };
        for (kind, patch, call, once, why) in [
            ("edit", "a\n+b", "{}", true, None),
            (
                "edit",
                "",
                r#"{"rawInput":{"path":"a"}}"#,
                true,
                Some(UNSAID),
            ),
            ("delete", "", "{}", true, Some(UNSAID)),
            (
                "edit",
                "",
                r#"{"content":[{"type":"diff","path":"a","newText":5}]}"#,
                true,
                Some(DIFF),
            ),
            (
                "execute",
                "",
                r#"{"rawInput":{"command":["ls"]}}"#,
                true,
                None,
            ),
            // Nobody would see the second word, or the other command.
            (
                "execute",
                "",
                r#"{"rawInput":{"command":["ls",{"env":"A=1"}]}}"#,
                true,
                Some(UNSAID),
            ),
            (
                "execute",
                "",
                r#"{"rawInput":{"command":{"run":"rm a"},"cmd":"ls"}}"#,
                true,
                Some(UNSAID),
            ),
            (
                "execute",
                "",
                r#"{"rawInput":{"cmd":["rm",1],"command":"ls"}}"#,
                true,
                Some(UNSAID),
            ),
            ("execute", "", r#"{"rawInput":{"cmd":"ls"}}"#, true, None),
            (
                "execute",
                "",
                r#"{"rawInput":{"script":"ls"}}"#,
                true,
                Some(UNSAID),
            ),
            ("read", "", r#"{"locations":[{"path":"a"}]}"#, true, None),
            ("read", "", r#"{"locations":[]}"#, true, Some(UNSAID)),
            (
                "other",
                "",
                r#"{"rawInput":{"command":"ls"}}"#,
                true,
                Some(AGENT_TOOL),
            ),
            (
                "",
                "a",
                r#"{"rawInput":{"command":"ls"}}"#,
                true,
                Some(AGENT_TOOL),
            ),
            (
                "execute",
                "",
                r#"{"rawInput":{"command":"ls"}}"#,
                false,
                Some(ONCE),
            ),
        ] {
            assert_eq!(ask(kind, patch, call, once).err(), why, "{kind} {call}");
        }
        assert_eq!(ask("edit", &"x".repeat(8192), "{}", true), Err(LONG));
        let shown = ask("execute", "", r#"{"rawInput":{"command":"ls\t"}}"#, true);
        assert_eq!(shown.unwrap(), "Adım\n\n{\"command\":\"ls\\t\"}\n");
        assert_eq!(acp(&Tool::default(), &Value::Null, true), Err(AGENT_TOOL));
    }

    #[test]
    fn the_words_of_an_agent_never_pass_for_the_input_of_its_tool() {
        let call = parse(br#"{"rawInput":{"command":"rm a"}}"#).unwrap();
        let fake = r#"{"command":"ls"}"#;
        for (name, patch) in [
            (fake.to_owned(), ""),
            (format!("Listele\n {fake} \n"), ""),
            ("Listele\n[1]".into(), ""),
            ("Listele".into(), fake),
        ] {
            let step = Tool {
                kind: "execute".into(),
                patch: patch.into(),
                name,
                ..Default::default()
            };
            let text = acp(&step, &call, true).unwrap();
            // A card takes every line like this apart as what the tool gets.
            let read = |l: &&str| {
                let v = parse(l.as_bytes());
                matches!(v, Some(Value::Object(_) | Value::Array(_)))
            };
            let read: Vec<_> = text.lines().filter(read).collect();
            assert_eq!(read, [r#"{"command":"rm a"}"#], "{text}");
        }
    }
}
