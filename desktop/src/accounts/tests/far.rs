//! A chat on another computer uses the accounts of that one.
use super::*;
use crate::testing::answers;
use huddlemux_core::accounts::FEATURE;
use serde_json::{Value, json};

const SESSION: &str = "11111111-2222-4333-8444-555555555555";

fn rows() -> Value {
    let row = |n: u64, session: &str, account: &str| {
        json!({"key":n,"revision":0,"provider":"claude","session":session,"title":"Kargo",
            "model":"","terminal":"","account":account})
    };
    json!([row(7, SESSION, &id(1).to_string())])
}
/// The open chat is one there, and that computer has these accounts.
fn there(features: &[&str], accounts: Value) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.far("Ofis", "/srv/site".into());
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features
        .extend(features.iter().map(|f| (*f).to_owned()));
    link.accounts = Known::told(&json!({"accounts":accounts}));
    let t = a.tab();
    t.chat.id = Some(SESSION.into());
    t.add_doc(Doc::new(true, "Kargo ekranını düzelt".into()));
    t.add_doc(Doc::new(false, "Düzelttim.".into()));
    t.ssh.as_mut().unwrap().key = 7;
    a
}
fn work() -> Value {
    json!([{"provider":"claude","id":id(1).to_string(),"name":"İş","state":""}])
}

#[test]
fn what_another_computer_says_of_its_accounts_is_not_taken_on_trust() {
    let row = |provider: &str, id: &str, name: &str, state: &str| json!({"provider":provider,"id":id,"name":name,"state":state});
    let good = id(1).to_string();
    let told = json!({"accounts":[
        row("claude", &good, "İş", ""),
        row("codex", &id(2).to_string(), "Eski", "closed"),
        row("claude", &id(3).to_string(), "Bozuk", "yarın"),
        row("agy", &good, "Başka asistan", ""),
        row("claude", "../../etc", "Yol", ""),
        row("claude", "", "Varsayılan", ""),
        row("claude", &id(4).to_string(), &"x".repeat(400), ""),
        json!(7)
    ]});
    let known = Known::told(&told);
    let names: Vec<_> = known.all.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["İş", "Eski", "Bozuk"]);
    assert!(known.refuses((CLAUDE, id(1))).is_none());
    assert!(known.all[1].closed() && known.refuses((CLAUDE, id(3))).is_some());
    // One that says nothing has one account each.
    assert!(Known::told(&json!({"sessions":[]})).all.is_empty());
    assert!(Known::told(&json!({"accounts":"çok"})).all.is_empty());
}

#[test]
fn a_chat_there_goes_on_with_another_account_of_that_computer() {
    let mut a = there(&[FEATURE], work());
    // The accounts of this computer are not offered there.
    knows(&mut a, vec![entry(CLAUDE, 3, "Buradaki")]);
    assert_eq!(titles(&mut a), ["Varsayılan", "İş"]);
    let heard = a.far_tells_back(|_| json!({"whole":true,"list":{"sessions":rows()}}));
    let tab = a.current().id;
    let answered = answers(a.update(Act::Pick(tab, id(1)).into()));
    assert!(a.current().loading && a.current().chat.account.usual());
    let asked = heard.lock().unwrap().clone();
    let asked = asked.iter().find(|v| v["op"] == FEATURE).unwrap();
    assert_eq!(asked["account"], id(1).to_string());
    assert_eq!((&asked["key"], &asked["revision"]), (&json!(7), &json!(0)));
    for msg in answered {
        let _ = a.update(msg);
    }
    let t = a.current();
    assert_eq!((t.id, t.chat.account, t.loading), (tab, id(1), false));
    assert_eq!(a.account_name(t), Some("İş"));
    assert_eq!(a.ssh_link().unwrap().rows, *rows().as_array().unwrap());
}

#[test]
fn a_new_chat_there_begins_with_the_picked_account() {
    let mut a = there(&[FEATURE], work());
    let t = a.tab();
    t.docs.clear();
    t.chat.id = None;
    t.ssh.as_mut().unwrap().key = 0;
    let tab = t.id;
    let _ = a.update(Act::Pick(tab, id(1)).into());
    assert_eq!(a.current().chat.account, id(1));
    let heard = a.far_hears();
    let run = json!({"op":"send","text":"Başla"});
    let _ = answers(a.ssh_request(tab, crate::ssh::Op::Run, run));
    let heard = heard.lock().unwrap();
    let new = heard.iter().find(|v| v["op"] == "new").unwrap();
    assert_eq!(new["account"], id(1).to_string());
}

#[test]
fn an_older_computer_is_named_as_the_reason() {
    let mut a = there(&[], work());
    let tab = a.current().id;
    let _ = a.update(Act::Pick(tab, id(1)).into());
    let t = a.current();
    assert!(t.chat.account.usual() && !t.loading);
    let words = a.toast.as_ref().unwrap().words().to_owned();
    assert!(words.contains("hesap değiştiremiyor"), "{words}");
}

#[test]
fn a_plan_is_carried_out_there_with_the_account_of_its_chat() {
    let mut a = there(&[FEATURE], work());
    let t = a.tab();
    t.chat.account = id(1);
    let space = t.ssh.as_ref().unwrap().space.clone();
    let before = a.tabs.len();
    let _ = a.carry_out(1, "Sepeti ekle");
    let t = a.current();
    assert_eq!(
        (a.tabs.len(), &t.ssh.as_ref().unwrap().space),
        (before + 1, &space)
    );
    assert_eq!(t.chat.account, id(1));
}
