//! A handoff never runs a message. The source session and the new session
//! each change under their own existing queue version and lock.
use super::{BAD, CONFLICT, Queue, Value};

pub(super) fn apply(q: &mut Queue, v: &Value<'_>) -> Result<(), String> {
    let mut rows = Queue::decode(v)?;
    if rows.rows().is_empty() {
        return Err(BAD.into());
    }
    match v["change"].text() {
        "handoff" => {
            // Never clear a newer, hidden, reordered or partially read queue.
            let identity = |r: &crate::queue::Entry| (r.id, r.turn);
            if q.rows().len() != rows.rows().len()
                || q.rows().iter().zip(rows.rows()).any(|(a, b)| {
                    identity(a) != identity(b)
                        || a.text != b.text
                        || a.file_revision != b.file_revision
                        || a.expected_files
                            .is_some_and(|n| n != b.expected_files.unwrap_or(0))
                })
            {
                return Err(CONFLICT.into());
            }
            for row in rows.rows() {
                q.remove(row.id);
            }
            q.paused = false;
        }
        "import" => {
            // Only a fresh session has never issued a row ID. A lost reply
            // cannot be retried over a queue that was already imported.
            if q.serial != 0 || !v["version"].text().is_empty() {
                return Err(CONFLICT.into());
            }
            rows.paused = true;
            *q = rows;
        }
        _ => return Err(BAD.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn detach_requires_the_exact_queue_and_import_is_paused_once() {
        let mut source = Queue::default();
        source.add("one".into(), 7).unwrap();
        source.add("two".into(), 7).unwrap();
        let wire = r#"{"change":"handoff","serial":2,"rows":[{"id":2,"turn":7,"text":"two"},{"id":1,"turn":7,"text":"one"}]}"#;
        let detach = parse(wire.as_bytes()).unwrap();
        assert!(apply(&mut source, &detach).is_err());
        assert_eq!(source.rows().len(), 2);
        source.earlier(2);
        apply(&mut source, &detach).unwrap();
        assert!(source.rows().is_empty());
        assert_eq!(source.serial, 2);
        let wire = wire.replace("handoff", "import");
        let import = parse(wire.as_bytes()).unwrap();
        assert!(apply(&mut source, &import).is_err());
        let mut target = Queue::default();
        apply(&mut target, &import).unwrap();
        assert!(target.paused && target.next_after(true).is_none());
        assert!(apply(&mut target, &import).is_err());
        target.paused = false;
        assert_eq!(target.next_after(true).unwrap().text, "two");
        assert_eq!(target.next_after(true).unwrap().text, "one");
        assert!(apply(&mut target, &import).is_err());
    }
}
