use super::*;
use crate::turn::Attempt;
use huddlemux_core::{archive::story, connection::Connection, stream::Tool};
use std::time::Instant;

#[test]
fn everything_is_shown_in_the_order_it_happened() {
    let mut answer = Doc::new(false, String::new());
    let turn = Attempt::queued(1, 1, Connection::Claude, String::new(), None, None);
    answer.attempt = Some(Box::new(turn));
    let step = |id: &str| {
        story::Part::Step(Box::new(Tool {
            id: id.into(),
            kind: "Bash".into(),
            ..Default::default()
        }))
    };
    let said = |text: &str| story::Part::Text(text.into());
    let all = [
        said("Bakıyorum"),
        step("a"),
        step("b"),
        story::Part::Thought("Belki".into()),
        step("c"),
        said("Bitti"),
    ];
    for part in &all {
        answer.told(part, Instant::now())
    }
    let mut task = Doc::new(true, "Görev".into());
    task.user = true;
    let docs = [task, answer];
    assert_eq!(
        parts(&docs),
        [
            Part::Asked(0),
            Part::Piece(1, 0),
            Part::Steps(1, 0..2),
            Part::Piece(1, 1),
            Part::Steps(1, 2..3),
            Part::Piece(1, 2),
        ]
    );
}
