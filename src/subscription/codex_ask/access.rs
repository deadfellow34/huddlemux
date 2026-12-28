//! What Codex wants to reach for the rest of a turn. Only a request of which
//! every part has a name here gets a card, because a yes grants all of it.
use super::{Rows, object, only, rest};
use crate::{
    json::{Value, quote},
    refusal::{PERMISSIONS, Why, card},
    stream::Ask,
};

#[derive(Default)]
struct Places {
    read: Vec<String>,
    write: Vec<String>,
    deny: Vec<String>,
}

pub(super) fn read(params: &Value<'_>) -> Result<Ask, Why> {
    let rows = rows(params).ok_or(PERMISSIONS)?;
    Ok(Ask::new("Ek izinler", &card(&object(&rows))?))
}
fn rows<'a>(params: &'a Value<'_>) -> Option<Rows<'a>> {
    let asked = &params["permissions"];
    if !only(asked, &["fileSystem", "network"]) || params["cwd"].text().is_empty() {
        return None;
    }
    let mut rows = vec![("Klasör", params["cwd"].encode())];
    // Codex can run a command on another computer that it is connected to.
    for (key, name) in [("reason", "Gerekçe"), ("environmentId", "Ortam")] {
        match &params[key] {
            Value::Null => {}
            Value::String(text) => rows.push((name, quote(text))),
            _ => return None,
        }
    }
    let before = rows.len();
    rows.extend(files(&asked["fileSystem"])?);
    rows.extend(network(&asked["network"])?);
    // Asking for nothing is nothing that a yes could mean.
    if rows.len() == before {
        return None;
    }
    rows.push(("Geçerlilik", quote("Bu tur bitene kadar")));
    // These only say who asks. The others have their rows above.
    let known = ["threadId", "turnId", "itemId", "startedAtMs"];
    let shown = ["cwd", "reason", "environmentId", "permissions"];
    rows.extend(rest(params, &[known, shown].concat()));
    Some(rows)
}
fn files(asked: &Value<'_>) -> Option<Rows<'static>> {
    if !asked.exists() {
        return Some(vec![]);
    }
    let places = places(asked)?;
    let mut rows = Vec::new();
    for (name, list) in [
        ("Okuma izni", places.read),
        ("Yazma izni", places.write),
        ("Kapalı kalacak", places.deny),
    ] {
        if !list.is_empty() {
            let list = list.iter().map(|p| quote(p)).collect::<Vec<_>>();
            rows.push((name, format!("[{}]", list.join(","))))
        }
    }
    let depth = &asked["globScanMaxDepth"];
    if depth.exists() {
        // It only limits the patterns above.
        (!rows.is_empty() && depth.number::<u64>().is_some()).then_some(())?;
        rows.push(("Kalıpların arama derinliği", depth.encode()))
    }
    Some(rows)
}
fn network(asked: &Value<'_>) -> Option<Rows<'static>> {
    if !asked.exists() {
        return Some(vec![]);
    }
    match &asked["enabled"] {
        Value::Bool(open) if only(asked, &["enabled"]) => {
            Some(vec![("Ağ erişimi", open.to_string())])
        }
        _ => None,
    }
}
fn places(files: &Value<'_>) -> Option<Places> {
    let mut places = Places::default();
    if !only(files, &["entries", "globScanMaxDepth", "read", "write"]) {
        return None;
    }
    for (key, list) in [("read", &mut places.read), ("write", &mut places.write)] {
        for path in entries(&files[key])? {
            list.push(named(path)?)
        }
    }
    for entry in entries(&files["entries"])? {
        if !only(entry, &["access", "path"]) {
            return None;
        }
        let list = match entry["access"].text() {
            "read" => &mut places.read,
            "write" => &mut places.write,
            "deny" => &mut places.deny,
            _ => return None,
        };
        list.push(place(&entry["path"])?)
    }
    Some(places)
}
fn entries<'a>(v: &'a Value<'_>) -> Option<&'a [Value<'a>]> {
    match v {
        Value::Null => Some(&[]),
        Value::Array(list) => Some(list),
        _ => None,
    }
}
fn named(v: &Value<'_>) -> Option<String> {
    let text = v.text();
    (!text.trim().is_empty()).then(|| text.to_owned())
}
fn place(path: &Value<'_>) -> Option<String> {
    match path["type"].text() {
        "path" if only(path, &["type", "path"]) => named(&path["path"]),
        "glob_pattern" if only(path, &["type", "pattern"]) => {
            Some(format!("{} (dosya kalıbı)", named(&path["pattern"])?))
        }
        "special" if only(path, &["type", "value"]) => special(&path["value"]),
        _ => None,
    }
}
/// "minimal" and "unknown" stand for places that Codex alone knows.
fn special(v: &Value<'_>) -> Option<String> {
    let below = v["kind"].text() == "project_roots";
    if !only(
        v,
        if below {
            &["kind", "subpath"]
        } else {
            &["kind"]
        },
    ) {
        return None;
    }
    Some(match (v["kind"].text(), &v["subpath"]) {
        ("root", _) => "Bütün dosya sistemi".into(),
        ("tmpdir", _) => "Geçici dosyalar klasörü".into(),
        ("slash_tmp", _) => "/tmp".into(),
        ("project_roots", Value::Null) => "Proje klasörü".into(),
        ("project_roots", sub) => format!("Proje klasörü/{}", named(sub)?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn ask(permissions: &str) -> Result<String, Why> {
        let params = format!(
            r#"{{"cwd":"/proje","itemId":"i","reason":"Test için","startedAtMs":1,"threadId":"t","turnId":"u","permissions":{permissions}}}"#
        );
        read(&parse(params.as_bytes()).unwrap()).map(|ask| ask.detail)
    }

    #[test]
    fn everything_that_is_asked_for_has_a_row() {
        let all = ask(
            r#"{"fileSystem":{"read":["/a"],"write":["/b"],"globScanMaxDepth":3,
            "entries":[{"access":"read","path":{"type":"path","path":"/c"}},
            {"access":"write","path":{"type":"glob_pattern","pattern":"/d/*.log"}},
            {"access":"deny","path":{"type":"path","path":"/e"}},
            {"access":"read","path":{"type":"special","value":{"kind":"root"}}},
            {"access":"write","path":{"type":"special","value":{"kind":"project_roots","subpath":"alt"}}},
            {"access":"write","path":{"type":"special","value":{"kind":"project_roots","subpath":null}}},
            {"access":"write","path":{"type":"special","value":{"kind":"tmpdir"}}},
            {"access":"write","path":{"type":"special","value":{"kind":"slash_tmp"}}}]},
            "network":{"enabled":true}}"#,
        );
        assert_eq!(
            all.unwrap(),
            concat!(
                r#"{"Klasör":"/proje","Gerekçe":"Test için","#,
                r#""Okuma izni":["/a","/c","Bütün dosya sistemi"],"#,
                r#""Yazma izni":["/b","/d/*.log (dosya kalıbı)","Proje klasörü/alt","#,
                r#""Proje klasörü","Geçici dosyalar klasörü","/tmp"],"#,
                r#""Kapalı kalacak":["/e"],"Kalıpların arama derinliği":3,"#,
                r#""Ağ erişimi":true,"Geçerlilik":"Bu tur bitene kadar"}"#
            )
        );
        let some = ask(r#"{"fileSystem":null,"network":{"enabled":true}}"#).unwrap();
        assert!(some.contains(r#""Ağ erişimi":true"#), "{some}");
        // So is what Codex may add to its request one day.
        let new = br#"{"cwd":"/a","scope":"session","permissions":{"network":{"enabled":true}}}"#;
        assert_eq!(
            read(&parse(new).unwrap()).unwrap().detail,
            r#"{"Klasör":"/a","Ağ erişimi":true,"Geçerlilik":"Bu tur bitene kadar","scope":"session"}"#
        );
        // Hidden characters of a path are written out.
        let path = ask(r#"{"fileSystem":{"write":["/a\u202e"]}}"#).unwrap();
        assert!(path.contains("/a<U+202E>"), "{path}");
    }

    #[test]
    fn a_part_without_a_name_refuses_all_of_it() {
        for asked in [
            "null",
            "{}",
            "[]",
            r#"{"fileSystem":{}}"#,
            r#"{"fileSystem":null,"network":null}"#,
            r#"{"network":{"enabled":null}}"#,
            r#"{"network":{"enabled":true},"camera":true}"#,
            r#"{"network":{"enabled":true,"hosts":["a"]}}"#,
            r#"{"network":true}"#,
            r#"{"network":{"enabled":"yes"}}"#,
            r#"{"fileSystem":{"globScanMaxDepth":3}}"#,
            r#"{"fileSystem":{"read":["/a"],"execute":["/b"]}}"#,
            r#"{"fileSystem":{"read":"/a"}}"#,
            r#"{"fileSystem":{"read":["/a",5]}}"#,
            r#"{"fileSystem":{"read":["/a"," "]}}"#,
            r#"{"fileSystem":{"read":["/a"],"read":["/b"]}}"#,
            r#"{"fileSystem":{"read":["/a"],"globScanMaxDepth":"x"}}"#,
            r#"{"fileSystem":{"entries":[{"access":"all","path":{"type":"path","path":"/c"}}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"path","path":"/c"},"also":1}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"path","path":"/c","also":1}}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"other","path":"/c"}}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"special","value":{"kind":"minimal"}}}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"special","value":{"kind":"unknown","path":":x"}}}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"special","value":{"kind":"root","subpath":"x"}}}]}}"#,
            r#"{"fileSystem":{"entries":[{"access":"read","path":{"type":"special","value":{"kind":"project_roots","subpath":7}}}]}}"#,
        ] {
            assert_eq!(ask(asked), Err(PERMISSIONS), "{asked}");
        }
        let long = format!(
            r#"{{"fileSystem":{{"read":[{}]}}}}"#,
            quote(&"x".repeat(crate::stream::ROOM))
        );
        assert_eq!(ask(&long), Err(crate::refusal::LONG));
        for rest in [
            "",
            r#""cwd":"/a","reason":5,"#,
            r#""cwd":"/a","environmentId":{},"#,
        ] {
            let text = format!(r#"{{{rest}"permissions":{{"network":{{"enabled":true}}}}}}"#);
            assert_eq!(read(&parse(text.as_bytes()).unwrap()), Err(PERMISSIONS));
        }
    }
}
