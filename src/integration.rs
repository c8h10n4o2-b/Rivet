// SPDX-License-Identifier: MPL-2.0
//! Current-user shell actions only. Setup and Preferences use the same code.
//! Read live associations instead of persisting machine-specific choices in rivet.json.
use crate::model::wide;
#[cfg(test)]
#[path = "integration_tests.rs"]
mod tests;
use std::{
    io,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::*,
    UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_FLUSHNOWAIT, SHChangeNotify},
};

const UNINSTALL: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ProjectRivet.Rivet_is1";
const FOLDERS: [&str; 2] = [
    r"Software\Classes\Directory\shell",
    r"Software\Classes\Drive\shell",
];
const VERB: &str = "ProjectRivet.Open";
const LABEL: &str = "Open in Rivet";
const PREVIOUS: &str = "PreviousVerb";
// Explorer's 'open new window' shell action. Do not change the COM server or keyboard settings.
const WIN_E: &str =
    r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command";
const DELEGATE: &str = "DelegateExecute";

trait Store {
    fn get(&self, key: &str, name: &str) -> io::Result<Option<String>>;
    fn set(&mut self, key: &str, name: &str, value: Option<&str>) -> io::Result<()>;
    fn prune(&self, _key: &str) {}
}

struct User;
fn status(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}
impl Store for User {
    fn get(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        // Reject non-string, excessively long or malformed values rather than rewriting them.
        let mut buf = vec![0u16; 32768];
        let mut bytes = (2 * buf.len()) as u32;
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        status(code)?;
        buf.truncate(bytes as usize / 2);
        if buf.last() == Some(&0) {
            buf.pop();
        }
        if buf.contains(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        String::from_utf16(&buf)
            .map(Some)
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }

    fn set(&mut self, key: &str, name: &str, value: Option<&str>) -> io::Result<()> {
        let (key, name) = (wide(key), wide(name));
        unsafe {
            if let Some(value) = value {
                let data = wide(value);
                status(RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (2 * data.len()) as u32,
                ))
            } else {
                status(RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                ))
            }
        }
    }

    fn prune(&self, key: &str) {
        // Empty per-user CLSID keys can still mask the machine's Explorer action.
        let key = wide(key);
        unsafe {
            let mut handle = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_READ, &mut handle)
                != ERROR_SUCCESS
            {
                return;
            }
            let (mut subkeys, mut values) = (0, 0);
            let rc = RegQueryInfoKeyW(
                handle,
                null_mut(),
                null_mut(),
                null(),
                &mut subkeys,
                null_mut(),
                null_mut(),
                &mut values,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            RegCloseKey(handle);
            if rc == ERROR_SUCCESS && subkeys == 0 && values == 0 {
                RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr());
            }
        }
    }
}

struct Edit {
    key: String,
    name: &'static str,
    before: Option<String>,
    after: Option<String>,
}
struct Plan<'a, S> {
    store: &'a mut S,
    edits: Vec<Edit>,
    cleanup: Vec<String>,
}
impl<S: Store> Plan<'_, S> {
    fn change(&mut self, key: &str, name: &'static str, after: Option<&str>) -> io::Result<()> {
        let before = self.store.get(key, name)?;
        if before.as_deref() != after {
            self.edits.push(Edit {
                key: key.into(),
                name,
                before,
                after: after.map(str::to_owned),
            });
        }
        Ok(())
    }
    fn apply(self) -> io::Result<()> {
        for (n, edit) in self.edits.iter().enumerate() {
            let write = self.store.get(&edit.key, edit.name).and_then(|value| {
                if value != edit.before {
                    return Err(conflict());
                }
                self.store.set(&edit.key, edit.name, edit.after.as_deref())
            });
            if let Err(err) = write {
                for prev in self.edits[..n].iter().rev() {
                    if self
                        .store
                        .get(&prev.key, prev.name)
                        .is_ok_and(|v| v == prev.after)
                    {
                        let _ = self.store.set(&prev.key, prev.name, prev.before.as_deref());
                    }
                }
                for k in &self.cleanup {
                    self.store.prune(k);
                }
                return Err(err);
            }
        }
        for k in &self.cleanup {
            self.store.prune(k);
        }
        Ok(())
    }
}
fn conflict() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Another application controls this action. Remove its override first.",
    )
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Options {
    pub folders: bool,
    pub win_e: bool,
}

pub struct Shell {
    launch: String,
    browse: String,
}
impl Shell {
    fn new(exe: &str) -> Self {
        let launch = format!(r#""{exe}""#);
        // Quoting a bare drive root as "C:\" escapes the closing quote in argv.
        // A final dot keeps the closing quote intact for roots and other paths.
        let browse = format!(r#"{launch} "%1\.""#);
        Self { launch, browse }
    }
    pub fn installed() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let location = User.get(UNINSTALL, "InstallLocation").ok()??;
        let installed = Path::new(&location).join("Rivet.exe");
        if installed.canonicalize().ok()? != exe.canonicalize().ok()? {
            return None;
        }
        Some(Self::new(installed.to_str()?))
    }
    fn state(&self, store: &impl Store) -> io::Result<Options> {
        let mut folders = false;
        for base in FOLDERS {
            let key = format!(r"{base}\{VERB}\command");
            folders |= store.get(base, "")?.as_deref() == Some(VERB)
                && store.get(&key, "")?.as_ref() == Some(&self.browse);
        }
        Ok(Options {
            folders,
            win_e: store.get(WIN_E, "")?.as_ref() == Some(&self.launch),
        })
    }
    pub fn options(&self) -> io::Result<Options> {
        self.state(&User)
    }

    fn update(
        &self,
        store: &mut impl Store,
        folders: Option<bool>,
        win_e: Option<bool>,
    ) -> io::Result<()> {
        let mut plan = Plan {
            store,
            edits: Vec::new(),
            cleanup: Vec::new(),
        };
        if let Some(enable) = folders {
            for base in FOLDERS {
                let verb = format!(r"{base}\{VERB}");
                let command = format!(r"{verb}\command");
                let ours = plan.store.get(&command, "")?;
                let current = plan.store.get(base, "")?;
                let selected = current.as_deref() == Some(VERB);
                let previous = plan.store.get(&verb, PREVIOUS)?;
                let label = plan.store.get(&verb, "")?;
                if enable {
                    if ours.as_ref().is_some_and(|c| c != &self.browse)
                        || label.as_deref().is_some_and(|l| l != LABEL)
                        || plan.store.get(&command, DELEGATE)?.is_some()
                    {
                        return Err(conflict());
                    }
                    if !selected {
                        plan.change(&verb, PREVIOUS, current.as_deref())?;
                    }
                    plan.change(&verb, "", Some(LABEL))?;
                    plan.change(&command, "", Some(&self.browse))?;
                    plan.change(base, "", Some(VERB))?;
                } else if ours.as_ref() == Some(&self.browse) {
                    // Only restore a default that is still ours. Never undo a later choice.
                    if selected {
                        plan.change(base, "", previous.as_deref())?;
                    }
                    plan.change(&command, "", None)?;
                    if label.as_deref() == Some(LABEL) {
                        plan.change(&verb, "", None)?;
                    }
                    plan.change(&verb, PREVIOUS, None)?;
                } else {
                    continue;
                }
                plan.cleanup.extend([command, verb]);
            }
        }
        if let Some(enable) = win_e {
            let command = plan.store.get(WIN_E, "")?;
            let delegate = plan.store.get(WIN_E, DELEGATE)?;
            if enable {
                if command.as_ref() != Some(&self.launch)
                    && (command.is_some() || delegate.is_some())
                    || delegate.as_deref().is_some_and(|d| !d.is_empty())
                {
                    return Err(conflict());
                }
                plan.change(WIN_E, "", Some(&self.launch))?;
                plan.change(WIN_E, DELEGATE, Some(""))?;
            } else if command.as_ref() == Some(&self.launch) {
                if delegate.as_deref() == Some("") {
                    plan.change(WIN_E, DELEGATE, None)?;
                }
                plan.change(WIN_E, "", None)?;
            }
            if enable || command.as_ref() == Some(&self.launch) {
                let mut k = WIN_E;
                for _ in 0..4 {
                    plan.cleanup.push(k.to_owned());
                    k = k.rsplit_once('\\').unwrap().0;
                }
            }
        }
        plan.apply()
    }
    pub fn apply(&self, folders: Option<bool>, win_e: Option<bool>) -> io::Result<()> {
        let result = self.update(&mut User, folders, win_e);
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_FLUSHNOWAIT, null(), null());
        }
        result
    }
}

// Called synchronously by Setup. No arbitrary executable, path or key is accepted.
pub fn dispatch() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--rivet-shell")) {
        return;
    }
    let action = args.next();
    if args.next().is_some() {
        std::process::exit(2);
    }
    let Some(shell) = Shell::installed() else {
        std::process::exit(3)
    };
    let result = match action.as_deref().and_then(|a| a.to_str()) {
        Some("folders") => shell.apply(Some(true), None),
        Some("win-e") => shell.apply(None, Some(true)),
        _ => std::process::exit(2),
    };
    std::process::exit(if result.is_ok() { 0 } else { 1 });
}
