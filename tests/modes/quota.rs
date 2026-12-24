//! A message that meets a used-up quota of Claude: the window hears why it failed and
//! when the quota is there again, which is what "Yenilenince gönder" needs.
use super::*;

const RENEWED: i64 = 4_102_444_800;

fn event(status: &str) -> String {
    format!(
        r#"{{"type":"rate_limit_event","session_id":"$session","rate_limit_info":{{"status":"{status}","rateLimitType":"five_hour","resetsAt":{RENEWED}}}}}"#
    )
}
fn failed(words: &str) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","is_error":true,"session_id":"$session","result":"{words}"}}"#
    )
}

#[test]
fn a_used_up_quota_is_told_with_its_renewal() {
    let name = "quota::a_used_up_quota_is_told_with_its_renewal";
    let scene = |lines: &[String]| {
        let init = r#"{"init":{"model":"claude-x"}}"#;
        format!("[{init},{}]", lines.join(","))
    };
    let scenes = [
        scene(&[event("rejected"), failed("Bilinmeyen sözler")]),
        // Nothing has changed since then, so only the words say it.
        scene(&[failed("You've hit your limit · resets 3pm")]),
        scene(&[event("allowed"), failed("API Error: 500")]),
    ];
    let play = format!(r#"{{"scenes":[{}]}}"#, scenes.join(","));
    let Some(mut stage) = Stage::new(name, Connection::Claude, &play) else {
        return;
    };
    assert!(stage.send("dene").is_err());
    assert_eq!(stage.window.told, ["failure quota"]);
    let limits = &stage.window.hud.as_ref().unwrap().limits;
    let window = &limits[0].windows[0];
    assert_eq!((window.remaining, window.reset), (Some(0.), Some(RENEWED)));
    assert!(stage.send("yeniden").is_err());
    assert_eq!(stage.window.told, ["failure quota"]);
    assert!(stage.send("yeniden").is_err());
    assert_eq!(stage.window.told, ["failure request_failed"]);
}
