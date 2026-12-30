//! Opening Murmur when the user signs in to Windows, if they ask for it.
//!
//! The entry in Windows' own list of startup programs is the setting: nothing
//! about it is stored anywhere else, so Settings always shows what Windows will
//! do, including when it was switched off in Task Manager. The entry is named
//! after the app, which is the name the uninstaller removes. An update keeps
//! the program where it was, so the entry keeps working.
//!
//! Only the installed app may add it. A development, trial or loose copy would
//! put itself where the installed one belongs.

use serde::Serialize;

/// Added to the startup command to open out of the way, on the taskbar.
const MINIMIZED: &str = "--minimized";
/// Added when the app is opened again after an update, which repeats the first
/// start's arguments: the user has just pressed Install and is watching.
pub const SHOW: &str = "--show";

/// Whether this start should leave the window on the taskbar.
pub fn start_minimized<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut minimized = false;
    for arg in args {
        if arg.as_ref() == SHOW {
            return false;
        }
        minimized |= arg.as_ref() == MINIMIZED;
    }
    minimized
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Startup {
    /// False where there is no such setting (not Windows).
    supported: bool,
    /// Whether this copy of Murmur may change it.
    installed: bool,
    on: bool,
    minimized: bool,
}

#[cfg(windows)]
mod system {
    use std::path::{Path, PathBuf};

    use windows_registry::{Type, CURRENT_USER};

    use super::{Startup, MINIMIZED};
    use crate::backend::TRIAL;

    /// The programs Windows opens at sign-in, and which of them the user has
    /// switched off in Task Manager or in Windows Settings.
    pub struct Keys<'a> {
        pub run: &'a str,
        pub approved: &'a str,
    }

    const KEYS: Keys = Keys {
        run: r"Software\Microsoft\Windows\CurrentVersion\Run",
        approved: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    };

    fn command(exe: &Path, minimized: bool) -> String {
        let flag = if minimized {
            format!(" {MINIMIZED}")
        } else {
            String::new()
        };
        format!("\"{}\"{flag}", exe.display())
    }

    /// What Windows will do about this program. An entry for another copy of
    /// Murmur, or one switched off outside the app, counts as off.
    pub fn read(keys: &Keys, name: &str, exe: &Path) -> (bool, bool) {
        let Ok(entry) = CURRENT_USER.open(keys.run).and_then(|k| k.get_string(name)) else {
            return (false, false);
        };
        let ours = [false, true]
            .into_iter()
            .find(|&m| entry.eq_ignore_ascii_case(&command(exe, m)));
        // Twelve bytes, of which the first is odd when the entry is off.
        let switched_off = CURRENT_USER
            .open(keys.approved)
            .and_then(|k| k.get_value(name))
            .is_ok_and(|v| v.first().is_some_and(|b| b & 1 == 1));
        match ours {
            Some(minimized) if !switched_off => (true, minimized),
            _ => (false, false),
        }
    }

    pub fn write(
        keys: &Keys,
        name: &str,
        exe: &Path,
        on: bool,
        minimized: bool,
    ) -> windows_registry::Result<()> {
        let run = CURRENT_USER.create(keys.run)?;
        if on {
            run.set_string(name, command(exe, minimized))?;
        } else if run.get_type(name).is_ok() {
            run.remove_value(name)?;
        }
        // An earlier "off" from Task Manager would outlast the new choice.
        if let Ok(approved) = CURRENT_USER.create(keys.approved) {
            if matches!(approved.get_type(name), Ok(Type::Bytes)) {
                approved.remove_value(name)?;
            }
        }
        Ok(())
    }

    /// The installed app is the one with its uninstaller beside it.
    fn installed_exe() -> Option<PathBuf> {
        if cfg!(debug_assertions) || TRIAL {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        exe.parent()?.join("uninstall.exe").is_file().then_some(exe)
    }

    pub fn state(name: &str) -> Startup {
        let exe = installed_exe();
        let (on, minimized) = exe
            .as_deref()
            .map_or((false, false), |exe| read(&KEYS, name, exe));
        Startup {
            supported: true,
            installed: exe.is_some(),
            on,
            minimized,
        }
    }

    pub fn set(name: &str, on: bool, minimized: bool) -> Result<(), String> {
        let exe = installed_exe().ok_or("Only the installed Murmur can open at sign-in.")?;
        write(&KEYS, name, &exe, on, minimized)
            .map_err(|e| format!("Windows didn't save the setting: {e}"))
    }

    #[cfg(test)]
    mod tests {
        use std::path::Path;

        use windows_registry::{Type, CURRENT_USER};

        use super::{read, write, Keys};

        #[test]
        fn the_entry_is_the_setting() {
            // Scratch keys: the real startup list is never touched.
            let keys = Keys {
                run: r"Software\MurmurTest\Run",
                approved: r"Software\MurmurTest\Approved",
            };
            let exe = Path::new(r"C:\Users\A B\AppData\Local\Murmur\murmur-app.exe");
            let entry = || {
                CURRENT_USER
                    .open(keys.run)
                    .and_then(|k| k.get_string("Murmur"))
            };
            assert_eq!(read(&keys, "Murmur", exe), (false, false));

            write(&keys, "Murmur", exe, true, false).unwrap();
            assert_eq!(entry().unwrap(), format!("\"{}\"", exe.display()));
            assert_eq!(read(&keys, "Murmur", exe), (true, false));

            write(&keys, "Murmur", exe, true, true).unwrap();
            assert_eq!(read(&keys, "Murmur", exe), (true, true));
            assert_eq!(
                read(&keys, "Murmur", Path::new(r"D:\other.exe")),
                (false, false)
            );

            // Switched off in Task Manager, then on again in Murmur.
            let off = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            CURRENT_USER
                .create(keys.approved)
                .unwrap()
                .set_bytes("Murmur", Type::Bytes, &off)
                .unwrap();
            assert_eq!(read(&keys, "Murmur", exe), (false, false));
            write(&keys, "Murmur", exe, true, true).unwrap();
            assert_eq!(read(&keys, "Murmur", exe), (true, true));

            write(&keys, "Murmur", exe, false, true).unwrap();
            assert!(entry().is_err());
            // Off twice is fine.
            write(&keys, "Murmur", exe, false, false).unwrap();
            CURRENT_USER.remove_tree(r"Software\MurmurTest").unwrap();
        }
    }
}

#[cfg(windows)]
#[tauri::command]
pub fn startup_state(app: tauri::AppHandle) -> Startup {
    system::state(&app.package_info().name)
}

#[cfg(windows)]
#[tauri::command]
pub fn set_startup(app: tauri::AppHandle, on: bool, minimized: bool) -> Result<Startup, String> {
    let name = &app.package_info().name;
    system::set(name, on, minimized)?;
    Ok(system::state(name))
}

#[cfg(not(windows))]
#[tauri::command]
pub fn startup_state() -> Startup {
    Startup {
        supported: false,
        installed: false,
        on: false,
        minimized: false,
    }
}

#[cfg(not(windows))]
#[tauri::command]
pub fn set_startup(on: bool, minimized: bool) -> Result<Startup, String> {
    let _ = (on, minimized);
    Err("Opening at sign-in is only on Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::start_minimized;

    #[test]
    fn minimized_only_when_asked_and_not_after_an_update() {
        assert!(!start_minimized(["murmur"]));
        assert!(start_minimized(["murmur", "--minimized"]));
        assert!(!start_minimized(["murmur", "--minimized", "--show"]));
    }
}
