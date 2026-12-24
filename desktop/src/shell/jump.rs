//! The menu of the icon on the task bar: a new chat and the last projects.
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::MAX_PATH,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::{IPropertyStore, PROPERTYKEY},
            ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface, PROPVARIANT, Result, w},
};

/// What a row of the menu is called: PKEY_Title.
const TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};
/// A folder, as the Explorer draws it, among the pictures of shell32.dll.
const FOLDER: i32 = 3;

/// One argument, as programs of Windows read it: a sign \ before the last quote would
/// belong to that. No name of a file has a quote.
fn quoted(word: &str) -> String {
    let end = word.len() - word.trim_end_matches('\\').len();
    format!("\"{word}{}\"", "\\".repeat(end))
}
fn row(title: &str, hint: &str, argument: &str, folder: bool) -> Result<IShellLinkW> {
    let program = HSTRING::from(std::env::current_exe().unwrap_or_default().as_path());
    // SAFETY: the thread uses COM, and the texts live through the calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&program)?;
        link.SetArguments(&HSTRING::from(argument))?;
        link.SetDescription(&HSTRING::from(hint))?;
        match folder {
            true => link.SetIconLocation(w!(r"%SystemRoot%\System32\shell32.dll"), FOLDER)?,
            false => link.SetIconLocation(&program, 0)?,
        }
        let words: IPropertyStore = link.cast()?;
        words.SetValue(&TITLE, &PROPVARIANT::from(title))?;
        words.Commit()?;
        Ok(link)
    }
}
fn rows(links: &[IShellLinkW]) -> Result<IObjectArray> {
    // SAFETY: the thread uses COM.
    unsafe {
        let all: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for link in links {
            all.AddObject(link)?
        }
        all.cast()
    }
}
/// What the user took out of the menu. Windows refuses a list that still has it.
fn taken_out(removed: &IObjectArray) -> Vec<String> {
    let argument = |i| {
        let mut text = [0u16; 2 * MAX_PATH as usize];
        // SAFETY: the array belongs to this call, and `text` says how long it is.
        unsafe {
            let link: IShellLinkW = removed.GetAt(i).ok()?;
            link.GetArguments(&mut text).ok()?
        }
        let end = text.iter().position(|c| *c == 0)?;
        String::from_utf16(&text[..end]).ok()
    };
    // SAFETY: as above.
    let count = unsafe { removed.GetCount() }.unwrap_or(0);
    (0..count).filter_map(argument).collect()
}
pub fn show(projects: &[PathBuf]) -> Result<()> {
    // SAFETY: the thread uses COM, and the list is given up when a step fails.
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut room = 0;
        let removed: IObjectArray = list.BeginList(&mut room)?;
        let removed = taken_out(&removed);
        let project = |dir: &PathBuf| {
            let path = dir.to_str()?;
            let argument = quoted(path);
            let name = dir.file_name().map_or(path.into(), |n| n.to_string_lossy());
            let fits = argument.len() < MAX_PATH as usize && !removed.contains(&argument);
            // Ortak takes no other folders from outside.
            let near = crate::arrive::near(path);
            (fits && near).then(|| row(&name, path, &argument, true).ok())?
        };
        let links: Vec<_> = projects.iter().filter_map(project).collect();
        // A user can switch the last things off in Windows. Then this one fails.
        if !links.is_empty() {
            let _ = list.AppendCategory(
                &HSTRING::from(&*crate::lang::say("Projeler")),
                &rows(&links)?,
            );
        }
        let new = row(
            &crate::lang::say("Yeni sohbet"),
            &crate::lang::say("Huddlemux’ta yeni sohbet başlatır"),
            "--new",
            false,
        )?;
        list.AddUserTasks(&rows(&[new])?)?;
        list.CommitList()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_one_argument() {
        assert_eq!(quoted(r"C:\Şule Ak\proje"), r#""C:\Şule Ak\proje""#);
        assert_eq!(quoted(r"D:\"), r#""D:\\""#);
    }
}
