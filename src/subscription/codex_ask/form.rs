//! A form of an MCP server as questions, and the answers as its content. Every
//! kind of field that the MCP standard allows has a place here. A form with
//! anything else in it is refused as a whole.
use super::only;
use crate::{
    json::{Value, quote},
    refusal::{FORM, Why},
    stream::{Ask, Choice, Question},
    time,
};

enum Field<'a> {
    Text,
    Number,
    Whole,
    Flag,
    /// The value and the name of every choice.
    One(Vec<(&'a str, &'a str)>),
    Many(Vec<(&'a str, &'a str)>),
}
/// The lowest and the highest value, length or count.
type Limits = [Option<f64>; 2];

pub(super) fn read(params: &Value<'_>) -> Result<Ask, Why> {
    let ask = Ask::with_questions("Soru", questions(params).ok_or(FORM)?);
    if ask.fits() { Ok(ask) } else { Err(FORM) }
}
fn questions(params: &Value<'_>) -> Option<Vec<Question>> {
    let (schema, server) = (&params["requestedSchema"], params["serverName"].text());
    let fields = fields(schema)?;
    // Codex marks its own requests. What a yes to an unknown one means is not said.
    let marked = |(key, _): &(_, _)| AsRef::<str>::as_ref(key).starts_with("codex_");
    if params["mode"].text() != "form"
        || server.trim().is_empty()
        || matches!(&params["_meta"], Value::Object(meta) if meta.iter().any(marked))
        || !names(schema)
            .iter()
            .all(|r| fields.iter().any(|(name, _)| name == r.text()))
    {
        return None;
    }
    let message = params["message"].text();
    let mut intro = format!("“{server}” adlı MCP sunucusu senden bilgi istiyor.\n{message}\n\n");
    fields
        .iter()
        .map(|(name, f)| {
            let about = std::mem::take(&mut intro) + f["description"].text();
            let title = f["title"].text();
            let title = if title.is_empty() { name } else { title };
            let field = Field::read(f)?;
            let rules = field.rules(f, asked(schema, name))?;
            let q = Question::new(name, title, &format!("{about}\n{}", rules.join(" ")));
            Some(field.question(q))
        })
        .collect()
}
/// The answers as the content of the form, when they keep its rules.
pub(super) fn content(params: &Value<'_>, ask: &Ask, rows: &[Vec<String>]) -> Option<String> {
    let schema = &params["requestedSchema"];
    let mut parts = Vec::new();
    for (((name, f), q), row) in fields(schema)?.iter().zip(&ask.questions).zip(rows) {
        if !row.is_empty() {
            let value = Field::read(f)?.value(f, q, row)?;
            parts.push(format!("{}:{value}", quote(name)))
        } else if asked(schema, name) {
            return None;
        }
    }
    Some(format!("{{{}}}", parts.join(",")))
}

fn fields<'a>(schema: &'a Value<'a>) -> Option<&'a [(std::borrow::Cow<'a, str>, Value<'a>)]> {
    let known = only(schema, &["$schema", "type", "properties", "required"]);
    match &schema["properties"] {
        Value::Object(fields) if known && schema["type"].text() == "object" => Some(fields),
        _ => None,
    }
}
fn names<'a>(schema: &'a Value<'a>) -> &'a [Value<'a>] {
    schema["required"].items()
}
/// Whether the server insists on an answer to this field.
fn asked(schema: &Value<'_>, name: &str) -> bool {
    names(schema).iter().any(|r| r.text() == name)
}
fn string<'a>(v: &'a Value<'a>) -> Option<&'a str> {
    match v {
        Value::String(s) => Some(s),
        _ => None,
    }
}
/// Plain values, values with a list of names beside them, or pairs of both.
fn offered<'a>(f: &'a Value<'a>, pairs: &str) -> Option<Vec<(&'a str, &'a str)>> {
    match (&f["enum"], &f[pairs]) {
        (Value::Array(values), Value::Null) => {
            let names = match &f["enumNames"] {
                Value::Null => values,
                Value::Array(names) if names.len() == values.len() => names,
                _ => return None,
            };
            let pair = |(v, n)| Some((string(v)?, string(n)?));
            values.iter().zip(names).map(pair).collect()
        }
        (Value::Null, Value::Array(list)) => {
            let pair = |o: &'a Value<'a>| {
                only(o, &["const", "title"]).then_some(())?;
                Some((string(&o["const"])?, string(&o["title"])?))
            };
            list.iter().map(pair).collect()
        }
        _ => None,
    }
}

impl<'a> Field<'a> {
    fn read(f: &'a Value<'a>) -> Option<Self> {
        let (field, keys): (_, &[&str]) = match f["type"].text() {
            "boolean" => (Self::Flag, &[]),
            "number" => (Self::Number, &["minimum", "maximum"]),
            "integer" => (Self::Whole, &["minimum", "maximum"]),
            "string" if f["enum"].exists() || f["oneOf"].exists() => (
                Self::One(offered(f, "oneOf")?),
                &["enum", "enumNames", "oneOf"],
            ),
            "string" => (Self::Text, &["format", "minLength", "maxLength"]),
            "array" if only(&f["items"], &["type", "enum", "anyOf"]) => (
                Self::Many(offered(&f["items"], "anyOf")?),
                &["items", "minItems", "maxItems"],
            ),
            _ => return None,
        };
        let known = ["type", "title", "description", "default"];
        only(f, &[&known, keys].concat()).then_some(field)
    }
    fn question(&self, q: Question) -> Question {
        let choices = |names: &[&str]| names.iter().map(|n| Choice::new(n, "")).collect();
        let names = |list: &[(&str, &'a str)]| list.iter().map(|(_, n)| *n).collect::<Vec<_>>();
        match self {
            Self::Text | Self::Number | Self::Whole => Question { free: true, ..q },
            Self::Flag => Question {
                options: choices(&["Evet", "Hayır"]),
                ..q
            },
            Self::One(list) => Question {
                options: choices(&names(list)),
                ..q
            },
            Self::Many(list) => Question {
                options: choices(&names(list)),
                many: true,
                ..q
            },
        }
    }
    /// None when a limit cannot be read.
    fn limits(&self, f: &Value<'_>) -> Option<Limits> {
        let keys = match self {
            Self::Text => ["minLength", "maxLength"],
            Self::Number | Self::Whole => ["minimum", "maximum"],
            Self::Many(_) => ["minItems", "maxItems"],
            Self::Flag | Self::One(_) => return Some([None; 2]),
        };
        let mut limits = [None; 2];
        for (limit, key) in limits.iter_mut().zip(keys) {
            if f[key].exists() {
                *limit = Some(f[key].number::<f64>().filter(|n| n.is_finite())?)
            }
        }
        Some(limits)
    }
    /// What an answer has to look like, in words for the user.
    fn rules(&self, f: &Value<'_>, asked: bool) -> Option<Vec<String>> {
        let mut rules = Vec::new();
        let unit = match self {
            Self::Text => {
                match f["format"].text() {
                    "" if !f["format"].exists() => {}
                    "email" => rules.push("E-posta adresi yaz.".to_owned()),
                    "uri" => rules.push("Adresi https://ornek.com gibi yaz.".into()),
                    "date" => rules.push("Tarihi 2026-12-22 gibi yaz.".into()),
                    "date-time" => {
                        rules.push("Tarih ve saati 2026-12-22T14:30:00+03:00 gibi yaz.".into())
                    }
                    _ => return None,
                }
                " karakter"
            }
            Self::Number => {
                rules.push("Sayıyı 1500 ya da 2,5 gibi yaz.".into());
                ""
            }
            Self::Whole => {
                rules.push("Tam sayı yaz.".into());
                ""
            }
            _ => " seçim",
        };
        for (limit, word) in self.limits(f)?.iter().zip(["En az", "En çok"]) {
            if let Some(n) = limit {
                rules.push(format!("{word} {n}{unit}."))
            }
        }
        if f["default"].exists() {
            rules.push(format!("Önerilen: {}.", self.suggested(&f["default"])?))
        }
        if !asked {
            rules.push("İsteğe bağlı, boş bırakabilirsin.".into())
        }
        Some(rules)
    }
    fn suggested(&self, v: &Value<'_>) -> Option<String> {
        let name = |list: &[(&str, &'a str)], v: &Value<'_>| {
            let value = string(v)?;
            let found = list.iter().find(|(known, _)| *known == value)?;
            Some(found.1.to_owned())
        };
        match (self, v) {
            (Self::Text, Value::String(s)) => Some(s.to_string()),
            (Self::Number | Self::Whole, Value::Number(n)) => Some((*n).to_owned()),
            (Self::Flag, Value::Bool(yes)) => Some(if *yes { "Evet" } else { "Hayır" }.into()),
            (Self::One(list), v) => name(list, v),
            (Self::Many(list), Value::Array(items)) => {
                let names = items.iter().map(|v| name(list, v));
                Some(names.collect::<Option<Vec<_>>>()?.join(", "))
            }
            _ => None,
        }
    }
    /// The answer as JSON, when it keeps the rules.
    fn value(&self, f: &Value<'_>, q: &Question, row: &[String]) -> Option<String> {
        let [min, max] = self.limits(f)?;
        let within = |n: f64| min.is_none_or(|m| n >= m) && max.is_none_or(|m| n <= m);
        let picked = |s: &String| q.options.iter().position(|o| o.label == *s);
        match (self, row) {
            (Self::Text, [text]) => (within(text.chars().count() as f64)
                && shaped(f["format"].text(), text))
            .then(|| quote(text)),
            (Self::Whole, [text]) => {
                let n: i64 = text.trim().parse().ok()?;
                within(n as f64).then(|| n.to_string())
            }
            (Self::Number, [text]) => {
                let n = number(text.trim())?;
                (n.is_finite() && within(n)).then(|| n.to_string())
            }
            (Self::Flag, [text]) => Some((picked(text)? == 0).to_string()),
            (Self::One(list), [text]) => Some(quote(list.get(picked(text)?)?.0)),
            (Self::Many(list), row) => {
                let value = |s| Some(quote(list.get(picked(s)?)?.0));
                let values = row.iter().map(value).collect::<Option<Vec<_>>>()?;
                within(values.len() as f64).then(|| format!("[{}]", values.join(",")))
            }
            _ => None,
        }
    }
}
/// "1.500" is fifteen hundred to one reader and one and a half to another. The
/// server would never learn which one was meant, so it is no number.
fn number(text: &str) -> Option<f64> {
    let digits = text.trim_start_matches(['-', '+']);
    let grouped = digits.split_once(['.', ',']).is_some_and(|(whole, part)| {
        !whole.starts_with('0')
            && (1..=3).contains(&whole.len())
            && part.len() == 3
            && part.bytes().all(|b| b.is_ascii_digit())
    });
    if grouped {
        return None;
    }
    text.replace(',', ".").parse().ok()
}
fn shaped(format: &str, text: &str) -> bool {
    let whole = !text.contains(char::is_whitespace);
    let halves = |mark| {
        text.split_once(mark)
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
    };
    match format {
        "email" => whole && halves('@'),
        "uri" => whole && halves(':'),
        "date" => text.len() == 10 && time::parse(&format!("{text}T00:00:00Z")).is_some(),
        "date-time" => whole && time::parse(text).is_some(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{json::parse, stream::Answer};

    fn form(properties: &str, required: &str) -> String {
        format!(
            r#"{{"serverName":"depo","mode":"form","message":"Kime gönderilsin?","_meta":null,"requestedSchema":{{"type":"object","properties":{{{properties}}},"required":{required}}}}}"#
        )
    }
    /// The questions of a form with one field, and what an answer becomes.
    fn one(field: &str, answer: &[&str]) -> (Question, Option<String>) {
        let text = form(&format!(r#""alan":{field}"#), r#"["alan"]"#);
        let params = parse(text.as_bytes()).unwrap();
        let ask = read(&params).unwrap_or_else(|why| panic!("{field}: {why}"));
        let row = answer.iter().map(|s| (*s).to_owned()).collect();
        let rows = match ask.settle(Answer::Choices(vec![row])) {
            Answer::Choices(rows) => rows,
            other => panic!("{field}: {other:?}"),
        };
        let content = content(&params, &ask, &rows);
        let value = |c: String| Some(c.strip_prefix(r#"{"alan":"#)?.strip_suffix('}')?.into());
        (ask.questions[0].clone(), content.and_then(value))
    }

    #[test]
    fn a_form_becomes_questions_and_the_answers_its_content() {
        let text = form(
            r#""ad":{"type":"string","title":"Alıcı","description":"Tam adı","minLength":2},
            "adet":{"type":"integer","minimum":1,"maximum":10,"default":3},
            "acil":{"type":"boolean"}"#,
            r#"["ad","acil"]"#,
        );
        let params = parse(text.as_bytes()).unwrap();
        let ask = read(&params).unwrap();
        assert_eq!((ask.action.as_str(), ask.detail.as_str()), ("Soru", ""));
        let titles: Vec<_> = ask.questions.iter().map(|q| (&*q.id, &*q.title)).collect();
        assert_eq!(
            titles,
            [("ad", "Alıcı"), ("adet", "adet"), ("acil", "acil")]
        );
        let texts: Vec<_> = ask.questions.iter().map(|q| q.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "“depo” adlı MCP sunucusu senden bilgi istiyor.\nKime gönderilsin?\n\nTam adı\nEn az 2 karakter.",
                "Tam sayı yaz. En az 1. En çok 10. Önerilen: 3. İsteğe bağlı, boş bırakabilirsin.",
                "",
            ]
        );
        let fill = |rows: [&[&str]; 3]| {
            let own = |r: &[&str]| r.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
            content(&params, &ask, &rows.map(own))
        };
        assert_eq!(
            fill([&["Ayşe \"Ş\""], &["7"], &["Hayır"]]).unwrap(),
            r#"{"ad":"Ayşe \"Ş\"","adet":7,"acil":false}"#
        );
        // What may stay open is left out. What may not makes the form unusable.
        assert_eq!(
            fill([&["Ayşe"], &[], &["Evet"]]).unwrap(),
            r#"{"ad":"Ayşe","acil":true}"#
        );
        assert_eq!(fill([&[], &["7"], &["Evet"]]), None);
        assert_eq!(fill([&["A"], &["7"], &["Evet"]]), None);
        assert_eq!(fill([&["Ayşe"], &["11"], &["Evet"]]), None);
    }

    #[test]
    fn every_kind_of_field_takes_only_what_it_allows() {
        for (field, answer, content) in [
            (r#"{"type":"string"}"#, "a\nb", Some(r#""a\nb""#)),
            (r#"{"type":"string","maxLength":2}"#, "şşş", None),
            (
                r#"{"type":"string","maxLength":3}"#,
                "şşş",
                Some(r#""şşş""#),
            ),
            (
                r#"{"type":"string","format":"email"}"#,
                "a@b.c",
                Some(r#""a@b.c""#),
            ),
            (r#"{"type":"string","format":"email"}"#, "a b@c", None),
            (r#"{"type":"string","format":"email"}"#, "abc", None),
            (
                r#"{"type":"string","format":"uri"}"#,
                "https://a.b",
                Some(r#""https://a.b""#),
            ),
            (r#"{"type":"string","format":"uri"}"#, "a.b", None),
            (
                r#"{"type":"string","format":"date"}"#,
                "2026-12-22",
                Some(r#""2026-12-22""#),
            ),
            (r#"{"type":"string","format":"date"}"#, "22.12.2026", None),
            (r#"{"type":"string","format":"date"}"#, "2026-13-22", None),
            (
                r#"{"type":"string","format":"date-time"}"#,
                "2026-12-22T14:30:00+03:00",
                Some(r#""2026-12-22T14:30:00+03:00""#),
            ),
            (r#"{"type":"string","format":"date-time"}"#, "yarın", None),
            (r#"{"type":"integer"}"#, " 12 ", Some("12")),
            (r#"{"type":"integer"}"#, "1.5", None),
            (r#"{"type":"integer","minimum":-2}"#, "-3", None),
            (r#"{"type":"number"}"#, "2,5", Some("2.5")),
            (r#"{"type":"number"}"#, "1e3", Some("1000")),
            (r#"{"type":"number"}"#, "-1234.5", Some("-1234.5")),
            (r#"{"type":"number"}"#, "0.125", Some("0.125")),
            (r#"{"type":"number"}"#, "1.5e3", Some("1500")),
            (r#"{"type":"number"}"#, "1500,250", Some("1500.25")),
            // Fifteen hundred to one reader, one and a half to the other.
            (r#"{"type":"number"}"#, "1.500", None),
            (r#"{"type":"number"}"#, "-12,000", None),
            (r#"{"type":"number"}"#, "1.500,25", None),
            (r#"{"type":"number"}"#, "NaN", None),
            (r#"{"type":"number"}"#, "inf", None),
            (r#"{"type":"number"}"#, "1}", None),
            (r#"{"type":"number","maximum":2.5}"#, "2.6", None),
            (r#"{"type":"boolean","default":true}"#, "Evet", Some("true")),
            (r#"{"type":"string","enum":["a","b"]}"#, "b", Some(r#""b""#)),
            (
                r#"{"type":"string","enum":["a","b"],"enumNames":["Bir","İki"],"default":"b"}"#,
                "İki",
                Some(r#""b""#),
            ),
            (
                r#"{"type":"string","oneOf":[{"const":"tr","title":"Türkçe"},{"const":"en","title":"İngilizce"}]}"#,
                "Türkçe",
                Some(r#""tr""#),
            ),
        ] {
            let (_, got) = one(field, &[answer]);
            assert_eq!(got.as_deref(), content, "{field} {answer}");
        }
        let many = r#"{"type":"array","minItems":1,"maxItems":2,"items":{"anyOf":[{"const":"a","title":"Bir"},{"const":"b","title":"İki"},{"const":"c","title":"Üç"}]},"default":["a","c"]}"#;
        let (q, got) = one(many, &["Üç", "Bir"]);
        assert!(q.many && !q.free);
        assert!(
            q.text
                .ends_with("En az 1 seçim. En çok 2 seçim. Önerilen: Bir, Üç.")
        );
        assert_eq!(got.unwrap(), r#"["c","a"]"#);
        assert_eq!(one(many, &["Üç", "Bir", "İki"]).1, None);
        let plain = r#"{"type":"array","items":{"type":"string","enum":["a","b"]}}"#;
        assert_eq!(one(plain, &["b"]).1.unwrap(), r#"["b"]"#);
    }

    #[test]
    fn a_form_with_an_unknown_part_is_refused_as_a_whole() {
        let ok = r#""ad":{"type":"string"}"#;
        assert!(read(&parse(form(ok, "null").as_bytes()).unwrap()).is_ok());
        let fields = [
            r#""a":{"type":"object"}"#,
            r#""a":{"type":"string","pattern":"^a"}"#,
            r#""a":{"type":"string","format":"password"}"#,
            r#""a":{"type":"string","minLength":"x"}"#,
            r#""a":{"type":"string","enum":["a",5]}"#,
            r#""a":{"type":"string","enum":["a","b"],"enumNames":["Bir"]}"#,
            r#""a":{"type":"string","enum":["a","a"]}"#,
            r#""a":{"type":"string","enum":["a"],"oneOf":[{"const":"a","title":"A"}]}"#,
            r#""a":{"type":"string","enum":["a"],"default":"z"}"#,
            r#""a":{"type":"string","oneOf":[{"const":"a","title":"A","also":1}]}"#,
            r#""a":{"type":"string","enum":[]}"#,
            r#""a":{"type":"array","items":{"type":"string"}}"#,
            r#""a":{"type":"array","items":{"type":"string","enum":["a"],"also":1}}"#,
            r#""a":{"type":"boolean","default":"evet"}"#,
            r#""a":{"type":"string"},"a":{"type":"string"}"#,
            r#""a":"string""#,
            "",
        ];
        for field in fields {
            let both = if field.is_empty() {
                String::new()
            } else {
                format!("{ok},{field}")
            };
            let text = form(&both, "[]");
            let ask = read(&parse(text.as_bytes()).unwrap());
            assert_eq!(ask.unwrap_err(), FORM, "{field}");
        }
        for (from, to) in [
            (r#""mode":"form""#, r#""mode":"openai/form""#),
            (r#""mode":"form""#, r#""mode":"url""#),
            (r#""serverName":"depo""#, r#""serverName":" ""#),
            (
                r#""type":"object""#,
                r#""type":"object","additionalProperties":true"#,
            ),
            (
                r#""_meta":null"#,
                r#""_meta":{"codex_approval_kind":"tool_suggestion"}"#,
            ),
            (r#""required":[]"#, r#""required":["yok"]"#),
        ] {
            let text = form(ok, "[]").replace(from, to);
            let ask = read(&parse(text.as_bytes()).unwrap());
            assert_eq!(ask.unwrap_err(), FORM, "{to}");
        }
        let names: Vec<_> = (0..9)
            .map(|n| format!(r#""a{n}":{{"type":"string"}}"#))
            .collect();
        let text = form(&names.join(","), "[]");
        assert_eq!(read(&parse(text.as_bytes()).unwrap()).unwrap_err(), FORM);
    }
}
