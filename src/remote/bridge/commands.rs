//! What an assistant on this computer offers after "/". The client gets it with the end
//! of an answer. Whoever does not know the field leaves it out.
use crate::{
    json::{self, quote},
    stream::CommandInfo,
};

/// The word in the answer to hello.
pub const FEATURE: &str = "commands";

/// The field of a poll answer, with a comma behind it. Nothing where nothing is offered.
pub(super) fn field(list: &[CommandInfo]) -> String {
    if list.is_empty() {
        return String::new();
    }
    let row = |c: &CommandInfo| {
        format!(
            r#"{{"name":{},"description":{},"argumentHint":{}}}"#,
            quote(&c.name),
            quote(&c.description),
            quote(&c.hint)
        )
    };
    let rows: Vec<_> = list.iter().map(row).collect();
    format!(r#""{FEATURE}":[{}],"#, rows.join(","))
}
/// Reads the list of another computer, in the same bounds as one of this computer.
pub fn read(list: &str) -> Vec<CommandInfo> {
    json::parse(list.as_bytes()).map_or_else(Vec::new, |v| CommandInfo::list(&v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_arrives_as_it_was_and_nothing_else_does() {
        let list = [
            CommandInfo::told("compact", "Özetler ve \"yer\" açar", ""),
            CommandInfo::told("review", "", "[no]"),
        ];
        let field = field(&list);
        let rest = field.strip_prefix(r#""commands":"#).unwrap();
        assert_eq!(read(rest.strip_suffix(',').unwrap()), list);
        assert_eq!(super::field(&[]), "");
        for wrong in ["", "null", "{}", r#"[1,{"name":""}]"#, "nonsense"] {
            assert!(read(wrong).is_empty(), "{wrong}")
        }
        let long = format!(r#"[{{"name":"{}"}}]"#, "u".repeat(5000));
        assert_eq!(read(&long)[0].name.chars().count(), 80);
    }
}
