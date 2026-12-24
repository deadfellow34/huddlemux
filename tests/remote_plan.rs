//! The preflight must never change Serve state, even on a busy machine.
#![cfg(unix)]

use huddlemux_core::remote::prepare;
use std::{env, fs, net::TcpListener, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn serve_preflight_is_read_only_and_reserves_a_free_port() {
    const CHILD: &str = "ORTAK_PLAN_FIXTURE";
    if env::var_os(CHILD).is_none() {
        let dir = env::temp_dir().join(format!("ortak-plan-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let bin = dir.join("bin");
        fs::create_dir(&bin).unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .current_dir(&dir)
            .env_clear()
            .env("HOME", &dir)
            .env("PATH", &bin)
            .env(CHILD, "1")
            .arg("--nocapture")
            .status();
        fs::remove_dir_all(&dir).unwrap();
        assert!(result.unwrap().success());
        return;
    }

    let dir = env::current_dir().unwrap();
    let project = dir.join("project");
    fs::create_dir(&project).unwrap();
    let check = || prepare(project.clone());
    if [
        "/usr/bin/tailscale",
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    ]
    .iter()
    .all(|p| !std::path::Path::new(p).exists())
    {
        assert!(check().err().unwrap().contains("bulunamadı"));
        println!("OK missing Tailscale");
    }
    let exe = dir.join("bin/tailscale");
    fs::write(
        &exe,
        r#"#!/bin/sh
case "$*" in
    "status --json") /bin/cat owner ;;
    "serve --help") echo "--https value" >&2 ;;
    "serve status --json") /bin/cat config ;;
    *) echo "unexpected" >> mutation; exit 2 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write("bin/owner", r#"{"BackendState":"NeedsLogin"}"#).unwrap();
    assert!(check().err().unwrap().contains("oturumu kapalı"));
    fs::write("bin/owner", r#"{"BackendState":"Running","Self":{"Online":true,"DNSName":"pc.lab.ts.net.","UserID":1},"User":{"1":{"LoginName":"me@example.test"}}}"#).unwrap();
    fs::write("bin/config", r#"{"Unknown":true}"#).unwrap();
    assert!(check().err().unwrap().contains("Bilinmeyen"));
    let busy = (8743..=8751)
        .map(|p| format!(r#""{p}":{{}}"#))
        .collect::<Vec<_>>()
        .join(",");
    fs::write("bin/config", format!(r#"{{"TCP":{{{busy}}}}}"#)).unwrap();
    assert!(check().err().unwrap().contains("Port kullanımda"));
    let conflict =
        r#"{"Foreground":{"other":{"TCP":{"8743":{}}}},"AllowFunnel":{"pc.lab.ts.net:8744":true}}"#;
    fs::write("bin/config", conflict).unwrap();
    let plan = check().unwrap();
    assert_eq!(plan.url, "https://pc.lab.ts.net:8745");
    let addr = ("127.0.0.1", plan.local);
    assert!(TcpListener::bind(addr).is_err());
    drop(plan);
    assert!(TcpListener::bind(addr).is_ok());
    assert_eq!(fs::read_to_string("bin/config").unwrap(), conflict);
    assert!(!dir.join("bin/mutation").exists());
    println!(
        "OK signed out, unknown config, busy range, existing Serve and Funnel, reservation and release"
    );
}
