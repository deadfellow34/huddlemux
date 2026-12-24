//! What Codex may run without a question: the lines `prefix_rule(…)` and `network_rule(…)`
//! in its files. Nothing is run; other lines are passed over.

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Sign(char),
}
fn tokens(text: &str) -> Vec<Token> {
    let mut all = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' => while chars.next_if(|c| *c != '\n').is_some() {},
            '"' | '\'' => {
                let mut text = String::new();
                while let Some(next) = chars.next().filter(|next| *next != c) {
                    match next {
                        '\\' => text.extend(chars.next()),
                        _ => text.push(next),
                    }
                }
                all.push(Token::Text(text))
            }
            c if c.is_alphanumeric() || c == '_' => {
                let mut word = String::from(c);
                while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || *c == '_') {
                    word.push(c)
                }
                all.push(Token::Word(word))
            }
            c if c.is_whitespace() => {}
            c => all.push(Token::Sign(c)),
        }
    }
    all
}
/// The texts of one argument, as somebody would type them. A list inside of the list holds
/// the choices for one place.
fn joined(value: &[Token]) -> String {
    let (mut out, mut deep, mut choice) = (String::new(), 0, false);
    for token in value {
        match token {
            Token::Sign('[') => {
                deep += 1;
                choice = false
            }
            Token::Sign(']') => {
                deep -= 1;
                choice = false
            }
            Token::Text(text) => {
                match (out.is_empty(), choice && deep > 1) {
                    (true, _) => {}
                    (_, true) => out.push('|'),
                    _ => out.push(' '),
                }
                out.push_str(text);
                choice = true
            }
            _ => {}
        }
    }
    out
}
/// The arguments of a call, up to the bracket that closes it.
fn arguments(rest: &[Token]) -> Vec<(&str, &[Token])> {
    let (mut all, mut deep, mut start) = (Vec::new(), 0, 0);
    for (at, token) in rest.iter().enumerate() {
        let ends = match token {
            Token::Sign('(' | '[' | '{') => {
                deep += 1;
                false
            }
            Token::Sign(')') if deep == 0 => true,
            Token::Sign(')' | ']' | '}') => {
                deep -= 1;
                false
            }
            Token::Sign(',') => deep == 0,
            _ => false,
        };
        if !ends {
            continue;
        }
        if let [Token::Word(name), Token::Sign('='), value @ ..] = &rest[start..at] {
            all.push((name.as_str(), value))
        }
        start = at + 1;
        if *token == Token::Sign(')') {
            break;
        }
    }
    all
}
/// What is allowed for good, in the order of the file.
pub(super) fn allowed(text: &str) -> Vec<String> {
    let all = tokens(text);
    let mut found = Vec::new();
    for (at, pair) in all.windows(2).enumerate() {
        let [Token::Word(call), Token::Sign('(')] = pair else {
            continue;
        };
        let what = match call.as_str() {
            "prefix_rule" => "pattern",
            "network_rule" => "host",
            _ => continue,
        };
        let given = arguments(&all[at + 2..]);
        let of = |name: &str| {
            given
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| joined(v))
        };
        // Without the word it is allowed.
        let yes = of("decision").is_none_or(|word| word == "allow");
        if let Some(rule) = of(what).filter(|rule| yes && !rule.is_empty()) {
            found.push(rule)
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_allowed_is_told() {
        let text = r#"# prefix_rule(pattern=["rm"])
prefix_rule(pattern=["cargo", "test"], decision="allow")
prefix_rule(
    pattern = ["git", ["push", "pull"], "origin"],
    justification = "bir, iki) \"üç\"",
    match = [["git", "push"]],
)
prefix_rule(pattern=["rm"], decision="forbidden")
prefix_rule(pattern=["gh"], decision="prompt")
network_rule(host="crates.io", protocol="https", decision="allow")
def x(): return 1
prefix_rule(pattern=[], decision="allow")
prefix_rule(pattern=["açık"#;
        assert_eq!(
            allowed(text),
            ["cargo test", "git push|pull origin", "crates.io"]
        );
    }
}
