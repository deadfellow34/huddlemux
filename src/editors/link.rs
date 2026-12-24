//! Links that open a project on an SSH host in an editor on this computer.
use super::{Editor, Family, plain};
use std::net::Ipv6Addr;

/// The link that opens the folder `path` on an SSH host, or `file` in it, which
/// is relative to `path` or absolute. `path` can be from a Windows host.
///
/// `None` if the editor has no such links, or if they cannot say what is asked:
///
/// - A port other than 22 is only known to have a place in Zed's links.
/// - JetBrains only opens folders. Zed opens files, but the line is left out.
/// - For VS Code a number after a colon is a line, so a file with a colon in
///   its path cannot be named.
///
/// A link holds one target, so with a file it does not open the project.
pub fn remote_link(
    editor: &Editor,
    user_host: &str,
    port: Option<&str>,
    path: &str,
    file: Option<(&str, Option<u32>)>,
) -> Option<String> {
    let host = Host::new(user_host, port)?;
    let root = rooted(path)?;
    let target = match file {
        Some((file, _)) => within(&root, file)?,
        None => root,
    };
    match editor.family {
        Family::Code(scheme) => {
            let line = file.map(|(_, line)| line.unwrap_or(1).max(1));
            host.code(scheme?, &target, line)
        }
        Family::Zed => host.zed(&target),
        Family::JetBrains(_) if file.is_some() => None,
        Family::JetBrains(product) => host.gateway(product, &target),
    }
}

struct Host<'a> {
    user: Option<&'a str>,
    name: &'a str,
    /// A colon is part of its address.
    v6: bool,
    /// Any port but 22.
    port: Option<u16>,
}
impl<'a> Host<'a> {
    fn new(user_host: &'a str, port: Option<&str>) -> Option<Self> {
        let (user, name) = match user_host.rsplit_once('@') {
            Some((user, name)) => (Some(user), name),
            None => (None, user_host),
        };
        let v6 = name.parse::<Ipv6Addr>().is_ok();
        // As in the saved SSH devices, so nothing here has to be encoded.
        let valid = |s: &str| {
            !s.is_empty()
                && !s.starts_with('-')
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        };
        if !(v6 || valid(name)) || !user.is_none_or(valid) {
            return None;
        }
        let port = match port {
            Some(port) => port.parse().ok().filter(|&port| port != 0)?,
            None => 22,
        };
        Some(Self {
            user,
            name,
            v6,
            port: (port != 22).then_some(port),
        })
    }

    /// `/iş:12` is line 12 of a file, `/iş` is a folder.
    fn code(&self, scheme: &str, path: &str, line: Option<u32>) -> Option<String> {
        if self.v6 || self.port.is_some() {
            return None;
        }
        let end = match line {
            Some(_) if path[drive_end(path)..].contains(':') => return None,
            Some(line) => format!(":{line}"),
            None if ends_in_number(path) => return None,
            // Or it takes the place of the project in another window.
            None => "?windowId=_blank".into(),
        };
        let user = self.user.map_or(String::new(), |user| format!("{user}%40"));
        let path = encode(path, b"/");
        Some(format!(
            "{scheme}://vscode-remote/ssh-remote+{user}{}{path}{end}",
            self.name
        ))
    }

    fn zed(&self, path: &str) -> Option<String> {
        // It has no way to name a drive, paths begin on that of the system.
        let path = match drive_end(path) {
            0 => path,
            end if path[..end].eq_ignore_ascii_case("/c:") => &path[end..],
            _ => return None,
        };
        let user = self.user.map_or(String::new(), |user| format!("{user}@"));
        let name = if self.v6 {
            format!("[{}]", self.name)
        } else {
            self.name.into()
        };
        let port = self.port.map_or(String::new(), |port| format!(":{port}"));
        let path = encode(path, b"/");
        Some(format!("zed://ssh/{user}{name}{port}{path}"))
    }

    /// For JetBrains Gateway and Toolbox.
    fn gateway(&self, product: &str, path: &str) -> Option<String> {
        if self.port.is_some() {
            return None;
        }
        let path = if drive_end(path) > 0 {
            &path[1..]
        } else {
            path
        };
        let user = self.user.map_or(String::new(), |user| format!("&u={user}"));
        Some(format!(
            "jetbrains://gateway/ssh/environment?h={}&launchIde=true&ideHint={product}&projectHint={}{user}",
            encode(self.name, b""),
            encode(path, b"")
        ))
    }
}

/// `C:\iş` or `C:/iş`.
pub(super) fn drive(path: &str) -> bool {
    let path = path.as_bytes();
    path.first().is_some_and(u8::is_ascii_alphabetic)
        && path.get(1) == Some(&b':')
        && matches!(path.get(2), None | Some(b'/' | b'\\'))
}
/// Where the drive ends in a path from `rooted`, 0 if it has none.
fn drive_end(path: &str) -> usize {
    if path.get(1..).is_some_and(drive) {
        3
    } else {
        0
    }
}

/// An absolute path the way links write it, with `C:\iş` as `/C:/iş`.
fn rooted(path: &str) -> Option<String> {
    let path = plain(path);
    if path.chars().any(char::is_control) {
        return None;
    }
    if drive(&path) {
        return Some(format!("/{}", path.replace('\\', "/")));
    }
    // Two slashes would begin the name of a server.
    (path.starts_with('/') && !path.starts_with("//")).then_some(path)
}

fn within(root: &str, file: &str) -> Option<String> {
    if file.is_empty() {
        return None;
    }
    if file.starts_with('/') || drive(&plain(file)) {
        return rooted(file);
    }
    let file = if drive_end(root) > 0 {
        file.replace('\\', "/")
    } else {
        file.into()
    };
    rooted(&format!("{}/{file}", root.trim_end_matches('/')))
}

fn ends_in_number(path: &str) -> bool {
    path.rsplit_once(':')
        .is_some_and(|(_, end)| !end.is_empty() && end.bytes().all(|c| c.is_ascii_digit()))
}

/// Percent encoding for everything but plain letters, digits, `-._~` and what
/// is to be kept.
fn encode(text: &str, keep: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
            out.push(byte.into());
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{super::KINDS, *};

    fn link(
        id: &str,
        host: &str,
        port: Option<&str>,
        path: &str,
        file: Option<(&str, Option<u32>)>,
    ) -> Option<String> {
        let kind = KINDS.iter().find(|kind| kind.id == id).unwrap();
        let editor = Editor {
            id: kind.id,
            name: kind.name,
            family: kind.family,
            program: "/uygulama".into(),
        };
        remote_link(&editor, host, port, path, file)
    }

    #[test]
    fn a_folder_opens_in_every_editor_that_knows_ssh() {
        let folder = |id: &str, host: &str, path: &str| link(id, host, Some("22"), path, None);
        for (id, scheme) in [
            ("vscode", "vscode"),
            ("vscode-insiders", "vscode-insiders"),
            ("vscodium", "vscodium"),
            ("cursor", "cursor"),
        ] {
            assert_eq!(
                folder(id, "ali@kutu.local", "/ev/iş yeri").unwrap(),
                format!(
                    "{scheme}://vscode-remote/ssh-remote+ali%40kutu.local/ev/i%C5%9F%20yeri?windowId=_blank"
                )
            );
        }
        assert_eq!(
            folder("zed", "ali@kutu", "/ev/a?b#c%d+e\"f'").unwrap(),
            "zed://ssh/ali@kutu/ev/a%3Fb%23c%25d%2Be%22f%27"
        );
        assert_eq!(
            folder("idea", "ali@kutu", "/ev/iş yeri").unwrap(),
            "jetbrains://gateway/ssh/environment?h=kutu&launchIde=true&ideHint=IU&projectHint=%2Fev%2Fi%C5%9F%20yeri&u=ali"
        );
        // The user can come from the SSH settings.
        assert_eq!(
            folder("vscode", "kutu", "/").unwrap(),
            "vscode://vscode-remote/ssh-remote+kutu/?windowId=_blank"
        );
        assert_eq!(folder("zed", "kutu", "/ev").unwrap(), "zed://ssh/kutu/ev");
        assert!(!folder("goland", "kutu", "/ev").unwrap().contains("&u="));
        for id in ["antigravity", "kiro", "trae", "devin"] {
            assert_eq!(folder(id, "kutu", "/ev"), None);
        }
    }

    #[test]
    fn a_file_opens_at_its_line_where_links_can_say_so() {
        let file = |id: &str, root: &str, file: &str, line| {
            link(id, "ali@kutu", None, root, Some((file, line)))
        };
        let code = "vscode://vscode-remote/ssh-remote+ali%40kutu";
        for (path, line, end) in [
            ("src/-tire ö.rs", Some(12), "/ev/src/-tire%20%C3%B6.rs:12"),
            ("/başka/a.rs", None, "/ba%C5%9Fka/a.rs:1"),
            ("a.rs", Some(0), "/ev/a.rs:1"),
        ] {
            assert_eq!(
                file("vscode", "/ev/", path, line).unwrap(),
                format!("{code}{end}")
            );
        }
        assert_eq!(
            file("zed", "/ev", "a b.rs", Some(12)).unwrap(),
            "zed://ssh/ali@kutu/ev/a%20b.rs"
        );
        assert_eq!(file("idea", "/ev", "a.rs", Some(12)), None);
        assert_eq!(file("vscode", "/ev", "", None), None);
        // VS Code would open "/ev/saat" at line 12.
        assert_eq!(file("vscode", "/ev", "saat:12.txt", Some(3)), None);
        assert_eq!(file("vscode", "/ev:5", "a.txt", Some(3)), None);
        assert_eq!(link("vscode", "kutu", None, "/ev/saat:12", None), None);
        assert!(link("vscode", "kutu", None, "/ev/saat:12a", None).is_some());
        assert!(link("zed", "kutu", None, "/ev/saat:12", None).is_some());
    }

    #[test]
    fn a_port_that_does_not_fit_gives_no_link() {
        let at = |id: &str, host: &str, port: &str| link(id, host, Some(port), "/ev", None);
        assert_eq!(
            at("zed", "ali@kutu", "2222").unwrap(),
            "zed://ssh/ali@kutu:2222/ev"
        );
        assert_eq!(
            at("zed", "ali@fe80::1", "2222").unwrap(),
            "zed://ssh/ali@[fe80::1]:2222/ev"
        );
        for id in ["vscode", "vscode-insiders", "vscodium", "cursor", "idea"] {
            assert_eq!(at(id, "ali@kutu", "2222"), None);
            assert!(at(id, "ali@kutu", "22").is_some());
        }
        // The colons could be read as a port.
        assert_eq!(at("vscode", "ali@fe80::1", "22"), None);
        assert!(at("idea", "::1", "22").unwrap().contains("?h=%3A%3A1&"));
        for port in ["", "0", "65536", "yirmi", "22/x"] {
            assert_eq!(at("zed", "kutu", port), None);
        }
    }

    #[test]
    fn paths_of_a_windows_host_become_link_paths() {
        let open = |id: &str, root: &str, file| link(id, "kutu", None, root, file);
        let code = "vscode://vscode-remote/ssh-remote+kutu";
        for root in [r"C:\iş\proje", r"\\?\C:\iş\proje", "C:/iş/proje"] {
            assert_eq!(
                open("vscode", root, None).unwrap(),
                format!("{code}/C%3A/i%C5%9F/proje?windowId=_blank")
            );
            assert_eq!(
                open("vscode", root, Some((r"src\a.rs", Some(7)))).unwrap(),
                format!("{code}/C%3A/i%C5%9F/proje/src/a.rs:7")
            );
            assert_eq!(
                open("zed", root, None).unwrap(),
                "zed://ssh/kutu/i%C5%9F/proje"
            );
            assert!(
                open("rider", root, None)
                    .unwrap()
                    .contains("&projectHint=C%3A%2Fi%C5%9F%2Fproje")
            );
        }
        let other = open("vscode", r"C:\iş", Some((r"D:\not.txt", None)));
        assert_eq!(other.unwrap(), format!("{code}/D%3A/not.txt:1"));
        assert_eq!(open("zed", r"D:\iş", None), None);
        assert_eq!(open("zed", "c:/", None).unwrap(), "zed://ssh/kutu/");
        // On other systems a backslash is a letter like any other.
        assert_eq!(
            open("zed", "/ev", Some((r"a\b", None))).unwrap(),
            "zed://ssh/kutu/ev/a%5Cb"
        );
    }

    #[test]
    fn nothing_else_gets_into_a_link() {
        for host in [
            "",
            "@kutu",
            "ali@",
            "-oProxyCommand=x",
            "ali@-kutu",
            "ali@kutu/x",
            "a b@kutu",
            "ali:gizli@kutu",
            "ali@kutu:22",
            "ali@kutu?x",
            "şule@kutu",
            "a@b@kutu",
        ] {
            assert_eq!(link("vscode", host, None, "/ev", None), None, "{host}");
            assert_eq!(link("zed", host, None, "/ev", None), None, "{host}");
        }
        for path in [
            "",
            "ev",
            "~/ev",
            "./ev",
            "//sunucu/ev",
            r"\\sunucu\ev",
            r"\\?\UNC\sunucu\ev",
            "C:ev",
            "/ev\n",
            "/ev\0",
        ] {
            assert_eq!(link("vscode", "kutu", None, path, None), None, "{path:?}");
        }
        assert_eq!(link("zed", "kutu", None, "/ev", Some(("a\nb", None))), None);
    }
}
