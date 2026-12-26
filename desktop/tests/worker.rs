use std::process::{Command, Stdio};
#[cfg(unix)]
use std::{fs, io::Write};
#[test]
fn worker_rejects_unknown_mode_and_acp_without_window() {
    for args in [["agy", "sub"], ["codex", "bogus"]] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_huddlemux-desktop"));
        let output = cmd
            .arg("__worker")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success());
    }
}
#[cfg(unix)]
#[test]
fn desktop_worker_is_a_single_readonly_protocol_peer() {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::temp_dir().join(format!("huddlemux-masaüstü-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let dir = home.join("Türkçe proje");
    fs::create_dir(&dir).unwrap();
    let bin = home.join("bin");
    fs::create_dir(&bin).unwrap();
    let exe = bin.join("codex");
    fs::write(&exe, include_bytes!("../../tests/fixtures/test_peer.py")).unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_huddlemux-desktop"))
        .args(["__worker", "codex", "sub"])
        .env_clear()
        .current_dir(&dir)
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("İncele".as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let wire = fs::read_to_string(home.join("capture")).unwrap();
    assert!(
        wire.contains("read-only") && wire.contains("never") && !wire.contains("thread/resume")
    );
    assert_eq!(wire.matches("\"method\": \"thread/start\"").count(), 2);
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Değişiklik özeti")
    );
    fs::remove_dir_all(home).unwrap()
}

#[cfg(windows)]
#[test]
fn userprofile_and_manual_executable_with_spaces() {
    use huddlemux_core::{model::Provider, system};
    if std::env::var_os("HUDDLEMUX_TEST_HOME_CHILD").is_some() {
        let base = std::env::current_dir().unwrap();
        assert_eq!(system::own().unwrap(), base.join(".huddlemux"));
        let executable = base.join("iş aracı.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        assert!(system::choose(Provider::Codex, &executable).is_ok());
        assert_eq!(system::resolve(Provider::Codex, &base).unwrap(), executable);
        for name in ["codex.cmd", "codex.bat"] {
            let p = base.join(name);
            std::fs::write(&p, []).unwrap();
            assert!(system::choose(Provider::Codex, &p).is_err());
        }
        return;
    }
    let base = std::env::temp_dir().join(format!("Huddlemux Türkçe {}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "userprofile_and_manual_executable_with_spaces"])
        .current_dir(&base)
        .env_remove("HOME")
        .env_remove("HUDDLEMUX_HOME")
        .env_remove("ORTAK_HOME")
        .env("USERPROFILE", &base)
        .env("HUDDLEMUX_TEST_HOME_CHILD", "1")
        .status()
        .unwrap();
    std::fs::remove_dir_all(&base).unwrap();
    assert!(result.success());
}
