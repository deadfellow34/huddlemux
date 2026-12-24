//! Whether Windows starts Ortak with the session. The registry of this user alone knows
//! it: the task manager and the settings of Windows change the same entry.
#[cfg(any(windows, test))]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// What the task manager says to the entries of `RUN`.
#[cfg(any(windows, test))]
const SAID: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(any(windows, test))]
const NAME: &str = "Huddlemux";

#[cfg(windows)]
mod registry {
    use super::NAME;
    use windows::{
        Win32::{
            Foundation::ERROR_FILE_NOT_FOUND,
            System::Registry::{
                HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
                RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
            },
        },
        core::{HSTRING, Result},
    };

    /// The two keys below HKEY_CURRENT_USER.
    pub struct Keys {
        pub run: HSTRING,
        pub said: HSTRING,
    }
    fn command() -> String {
        let program = std::env::current_exe().unwrap_or_default();
        format!("\"{}\" {}", program.display(), crate::arrive::STARTUP)
    }
    fn read(key: &HSTRING, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u16>> {
        let name = HSTRING::from(NAME);
        let mut data = [0u16; 1024];
        let mut size = size_of_val(&data) as u32;
        let place = Some(data.as_mut_ptr().cast());
        // SAFETY: `size` says how many bytes `data` has room for.
        let found = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                &name,
                kind,
                None,
                place,
                Some(&mut size),
            )
        };
        found.ok().ok()?;
        Some(data[..(size as usize).div_ceil(2)].to_vec())
    }
    fn forget(key: &HSTRING) -> Result<()> {
        // SAFETY: the texts live through the call.
        let gone = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(NAME)) };
        match gone == ERROR_FILE_NOT_FOUND {
            true => Ok(()),
            false => gone.ok(),
        }
    }
    impl Keys {
        pub fn on(&self) -> bool {
            let line = read(&self.run, RRF_RT_REG_SZ);
            let line = line.and_then(|line| String::from_utf16(&line).ok());
            let line = line.is_some_and(|line| line.trim_end_matches('\0') == command());
            // An odd first byte means switched off.
            let said = read(&self.said, RRF_RT_REG_BINARY).unwrap_or_default();
            line && said.first().is_none_or(|n| n & 1 == 0)
        }
        pub fn set(&self, on: bool) -> Result<()> {
            forget(&self.said)?;
            if !on {
                return forget(&self.run);
            }
            let line = HSTRING::from(command());
            let size = (line.len() as u32 + 1) * 2;
            let data = Some(line.as_ptr().cast());
            let name = HSTRING::from(NAME);
            // SAFETY: the texts live through the call, and `size` counts the NUL.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.run, &name, REG_SZ.0, data, size) }
                .ok()
        }
    }
}
#[cfg(windows)]
fn keys() -> registry::Keys {
    let (run, said) = (RUN.into(), SAID.into());
    registry::Keys { run, said }
}
#[cfg(windows)]
pub fn on() -> bool {
    keys().on()
}
/// What is true afterwards.
#[cfg(windows)]
pub fn set(on: bool) -> Result<bool, String> {
    let done = keys().set(on);
    done.map_err(|e| format!("Windows bunu kaydetmedi (0x{:08X}).", e.code().0))?;
    Ok(keys().on())
}
#[cfg(not(windows))]
pub fn on() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set(on: bool) -> Result<bool, String> {
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The installer is another program and names the same places.
    #[test]
    fn the_installer_takes_the_entry_away() {
        let installer = include_str!("../../installer/src/install.rs");
        for name in [RUN, SAID] {
            assert!(installer.contains(&format!("r\"{name}\"")), "{name}");
        }
        assert!(installer.contains(&format!("STARTUP_NAME: &str = \"{NAME}\"")));
    }
    #[cfg(windows)]
    #[test]
    fn the_entry_comes_goes_and_can_be_switched_off_elsewhere() {
        use windows::{
            Win32::System::Registry::{
                HKEY_CURRENT_USER, REG_BINARY, RegDeleteTreeW, RegSetKeyValueW,
            },
            core::HSTRING,
        };
        // A place of this test alone.
        let place = format!(r"Software\Ortak-Test-{}", std::process::id());
        let keys = registry::Keys {
            run: format!(r"{place}\Run").into(),
            said: format!(r"{place}\Said").into(),
        };
        assert!(!keys.on());
        keys.set(true).unwrap();
        let on = keys.on();
        let off = [3u8, 0, 0, 0];
        let (name, data) = (HSTRING::from(NAME), Some(off.as_ptr().cast()));
        // SAFETY: `off` has four bytes.
        let said =
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &keys.said, &name, REG_BINARY.0, data, 4) };
        let switched = keys.on();
        keys.set(true).unwrap();
        let again = keys.on();
        keys.set(false).unwrap();
        let gone = keys.on();
        // SAFETY: only what this test made.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(place)) };
        assert!(said.is_ok() && on && !switched && again && !gone);
    }
}
