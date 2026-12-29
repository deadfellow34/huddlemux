//! A browser on this computer that can draw pages without a window. Every Windows has
//! Edge; Chrome and Brave are taken when it is missing or does not start. Nothing of the
//! profile of the user is read: the browser gets a folder of its own (launch.rs).
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: &'static str,
    pub exe: PathBuf,
}
/// Its name, its file and where that lies below the folders for programs.
struct Known {
    name: &'static str,
    file: &'static str,
    below: &'static str,
}
#[cfg(any(windows, test))]
const KNOWN: [Known; 4] = [
    Known {
        name: "Edge",
        file: "msedge.exe",
        below: r"Microsoft\Edge\Application",
    },
    Known {
        name: "Chrome",
        file: "chrome.exe",
        below: r"Google\Chrome\Application",
    },
    Known {
        name: "Brave",
        file: "brave.exe",
        below: r"BraveSoftware\Brave-Browser\Application",
    },
    Known {
        name: "Chromium",
        file: "chrome.exe",
        below: r"Chromium\Application",
    },
];
/// A path that the registry or the environment names must be a program with the expected
/// name on a drive of this computer.
#[cfg(any(windows, test))]
fn sound(path: &Path, file: &str) -> bool {
    let text = path.to_string_lossy();
    let drive = text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && matches!(text.as_bytes().get(1..3), Some([b':', b'\\' | b'/']));
    let up = text.split(['\\', '/']).any(|part| part == "..");
    let name = text.rsplit(['\\', '/']).next().unwrap_or_default();
    drive && !up && name.eq_ignore_ascii_case(file)
}
/// Below a folder for programs. What the registry names elsewhere may lie where another
/// user of this computer can write.
#[cfg(any(windows, test))]
fn below(path: &Path, root: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().replace('/', r"\").to_lowercase();
    let (path, root) = (plain(path), plain(root));
    let root = root.trim_end_matches('\\');
    let rest = path.strip_prefix(root).filter(|_| root.len() > 2);
    rest.is_some_and(|rest| rest.starts_with('\\'))
}
#[cfg(windows)]
mod windows {
    use super::{Found, KNOWN, below, sound};
    use std::path::{Path, PathBuf};
    use windows::{
        Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
        },
        core::{HSTRING, PCWSTR},
    };

    /// Where Windows finds the program when somebody types its name.
    fn told(root: HKEY, file: &str) -> Option<PathBuf> {
        let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{file}");
        let mut data = [0u16; 1024];
        let mut size = size_of_val(&data) as u32;
        // SAFETY: the key lives through the call and `size` says how many bytes there are.
        let found = unsafe {
            RegGetValueW(
                root,
                &HSTRING::from(key),
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        found.ok().ok()?;
        let end = data.iter().position(|c| *c == 0)?;
        let path = String::from_utf16(&data[..end]).ok()?;
        Some(PathBuf::from(path.trim_matches('"')))
    }
    pub fn all() -> Vec<Found> {
        let roots = [
            "ProgramFiles(x86)",
            "ProgramFiles",
            "ProgramW6432",
            "LOCALAPPDATA",
        ];
        let roots: Vec<_> = roots.iter().filter_map(std::env::var_os).collect();
        let mut all: Vec<Found> = Vec::new();
        for known in KNOWN {
            let usual = roots
                .iter()
                .map(|root| PathBuf::from(root).join(known.below).join(known.file));
            // Chrome and Chromium share the name of their file.
            let own = (known.name != "Chromium").then_some([HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]);
            let told = own
                .into_iter()
                .flatten()
                .filter_map(|root| told(root, known.file));
            let told = told.filter(|exe| roots.iter().any(|root| below(exe, Path::new(root))));
            let exe = usual
                .chain(told)
                .find(|exe| sound(exe, known.file) && huddlemux_core::system::valid(exe));
            if let Some(exe) = exe.filter(|exe| all.iter().all(|found| found.exe != *exe)) {
                all.push(Found {
                    name: known.name,
                    exe,
                })
            }
        }
        all
    }
}
#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
pub fn all() -> Vec<Found> {
    windows::all()
}
/// The window is made for Windows. Elsewhere it is only built for tests.
#[cfg(not(windows))]
#[cfg_attr(test, allow(dead_code))]
pub fn all() -> Vec<Found> {
    const PLACES: [Known; 5] = [
        Known {
            name: "Chrome",
            file: "Google Chrome",
            below: "/Applications/Google Chrome.app/Contents/MacOS",
        },
        Known {
            name: "Edge",
            file: "Microsoft Edge",
            below: "/Applications/Microsoft Edge.app/Contents/MacOS",
        },
        Known {
            name: "Brave",
            file: "Brave Browser",
            below: "/Applications/Brave Browser.app/Contents/MacOS",
        },
        Known {
            name: "Chrome",
            file: "google-chrome",
            below: "/usr/bin",
        },
        Known {
            name: "Chromium",
            file: "chromium",
            below: "/usr/bin",
        },
    ];
    let found = |known: Known| {
        let exe = Path::new(known.below).join(known.file);
        huddlemux_core::system::valid(&exe).then_some(Found {
            name: known.name,
            exe,
        })
    };
    PLACES.into_iter().filter_map(found).collect()
}
/// A browser for the tests that need one: named by hand, or the one Playwright keeps.
#[cfg(any(test, feature = "visual-test"))]
pub fn for_tests() -> Option<Found> {
    let named = std::env::var_os("HUDDLEMUX_TEST_BROWSER").map(PathBuf::from);
    let home = PathBuf::from(std::env::var_os("HOME").or(std::env::var_os("USERPROFILE"))?);
    let kept = home.join("Library/Caches/ms-playwright");
    let kept = std::fs::read_dir(kept).into_iter().flatten().flatten();
    let kept = kept.map(|entry| {
        let own = entry.path().join("chrome-headless-shell-mac-arm64");
        own.join("chrome-headless-shell")
    });
    let exe = named.into_iter().chain(kept).find(|exe| exe.is_file())?;
    Some(Found { name: "Test", exe })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_leads_only_to_folders_for_programs() {
        let own = |path: &str, root: &str| below(Path::new(path), Path::new(root));
        let exe = r"c:\program files\Google\Chrome\Application\chrome.exe";
        assert!(own(exe, r"C:\Program Files") && own(exe, r"C:\Program Files\"));
        assert!(!own(exe, r"C:\Program Files (x86)") && !own(exe, "") && !own(exe, r"C:\"));
        assert!(!own(r"C:\Program Files2\chrome.exe", r"C:\Program Files"));
        assert!(!own(r"D:\ortak\chrome.exe", r"C:\Program Files"));
    }

    #[test]
    fn only_the_expected_program_on_an_own_drive_is_taken() {
        let edge = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
        assert!(sound(Path::new(edge), "msedge.exe"));
        for path in [
            r"\\server\share\msedge.exe",
            r"msedge.exe",
            r"\msedge.exe",
            r"C:msedge.exe",
            r"C:\Temp\other.exe",
            r"C:\Program Files\..\Temp\msedge.exe",
            "",
        ] {
            assert!(!sound(Path::new(path), "msedge.exe"), "{path}");
        }
        assert!(
            KNOWN
                .iter()
                .all(|k| !k.name.is_empty() && !k.below.ends_with('\\'))
        );
    }
}
