//! What a chat over SSH has used, from one message to the next.
use super::*;
use crate::{json::parse, model::Tokens};

/// One message as the worker serves it: the numbers at its start, then those at its end.
fn message(slot: &mut Slot, usage: impl FnOnce(&mut Hud)) -> [(u64, u64, Option<u64>); 2] {
    let told = |slot: &mut Slot| {
        let text = slot.poll(0, None).unwrap();
        let v = parse(text.as_bytes()).unwrap();
        let (sum, context) = (&v["stats"], &v["context"]);
        let number = |v: &Value<'_>| v.number().unwrap_or_default();
        (
            number(&sum["in"]),
            number(&sum["out"]),
            context["used"].number(),
        )
    };
    slot.progress = Shared::default();
    let mut out = Output {
        dir: slot.chat.cwd.clone(),
        hud: Hud::new(&slot.chat, &Default::default()),
        progress: slot.progress.clone(),
        asks: true,
        room: ROOM,
    };
    out.refresh();
    let start = told(slot);
    usage(&mut out.hud);
    out.refresh();
    settle(slot.chat.clone(), Ok(()), &assistant(), &mut out, &mut None);
    [start, told(slot)]
}

#[test]
fn the_next_message_counts_on_from_the_end_of_the_last_one() {
    // The numbers of a recorded chat with Claude, opened after its first answer.
    let mut chat = Chat::new(Provider::Claude, Some("haiku".into())).unwrap();
    let tokens = |input, output, read, write| Tokens {
        input,
        output,
        read,
        write,
        total: input + output,
        hour: 0,
    };
    chat.stats.record("haiku", tokens(25477, 166, 13573, 11902));
    let mut slot = Slot::new(chat);
    let [start, end] = message(&mut slot, |hud| {
        hud.record(tokens(73998, 103, 69988, 4006));
        hud.context = Some(38497);
    });
    assert_eq!(start, (25477, 166, None));
    assert_eq!(end, (99475, 269, Some(38497)));
    // One that is stopped before the assistant has told a number takes none away.
    assert_eq!(message(&mut slot, |_| ()), [end, end]);
    let [start, end] = message(&mut slot, |hud| hud.record(tokens(39768, 9, 38584, 1182)));
    assert_eq!(start, (99475, 269, Some(38497)));
    assert_eq!((end.0, end.1), (139_243, 278));
}

#[test]
fn codex_starts_the_next_message_at_the_sum_it_has_told() {
    let usage = |total: &str, last: &str| format!(r#"{{"total":{total},"last":{last}}}"#);
    let sum = |input: u64, output: u64, read: u64| {
        let total = input + output;
        format!(
            r#"{{"totalTokens":{total},"inputTokens":{input},"cachedInputTokens":{read},"outputTokens":{output}}}"#
        )
    };
    let mut slot = Slot::new(Chat::new(Provider::Codex, None).unwrap());
    let first = usage(&sum(244_927, 1135, 234_004), &sum(19719, 10, 19596));
    let [_, end] = message(&mut slot, |hud| {
        hud.codex_usage(&parse(first.as_bytes()).unwrap())
    });
    assert_eq!(end, (244_927, 1135, Some(19729)));
    let next = usage(&sum(284_663, 1250, 273_486), &sum(19967, 8, 19766));
    let [start, end] = message(&mut slot, |hud| {
        hud.codex_usage(&parse(next.as_bytes()).unwrap())
    });
    assert_eq!(start, (244_927, 1135, Some(19729)));
    assert_eq!(end, (284_663, 1250, Some(19975)));
}
