// SPDX-License-Identifier: MPL-2.0
//! Current-user shell actions only. Setup and Preferences use the same code.
//! Read live associations instead of persisting machine-specific choices in rivet.json.
use crate::model::wide;
#[cfg(test)]
#[path = "integration_tests.rs"]
mod tests;
use std::{
    io,
    path::{Path, PathBuf},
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
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const SHORTCUT: &str = "Rivet Win+E";
const HELPER: &str = "RivetShortcut.exe";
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
        // Only remove an empty key created for Rivet's own folder verb.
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
    fn apply(self, commit: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let mut applied = 0;
        let result = self
            .edits
            .iter()
            .try_for_each(|edit| {
                self.store.get(&edit.key, edit.name).and_then(|value| {
                    if value != edit.before {
                        return Err(conflict());
                    }
                    self.store
                        .set(&edit.key, edit.name, edit.after.as_deref())?;
                    applied += 1;
                    Ok(())
                })
            })
            .and_then(|_| commit());
        if result.is_err() {
            for prev in self.edits[..applied].iter().rev() {
                if self
                    .store
                    .get(&prev.key, prev.name)
                    .is_ok_and(|v| v == prev.after)
                {
                    let _ = self.store.set(&prev.key, prev.name, prev.before.as_deref());
                }
            }
        }
        for k in &self.cleanup {
            self.store.prune(k);
        }
        result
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
    helper: PathBuf,
    startup: String,
    browse: String,
}
impl Shell {
    fn new(exe: &str) -> Self {
        let launch = format!(r#""{exe}""#);
        // Quoting a bare drive root as "C:\" escapes the closing quote in argv.
        // A final dot keeps the closing quote intact for roots and other paths.
        let browse = format!(r#"{launch} "%1\.""#);
        let helper = Path::new(exe).with_file_name(HELPER);
        let startup = format!(r#""{}" --rivet-win-e"#, helper.display());
        Self {
            helper,
            startup,
            browse,
        }
    }
    pub fn installed() -> Option<Self> {
        Self::from_installation(false)
    }
    fn from_installation(helper: bool) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let location = User.get(UNINSTALL, "InstallLocation").ok()??;
        let installed = Path::new(&location).join("Rivet.exe");
        let expected = if helper {
            installed.with_file_name(HELPER)
        } else {
            installed.clone()
        };
        if expected.canonicalize().ok()? != exe.canonicalize().ok()? {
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
            win_e: store.get(RUN, SHORTCUT)?.as_ref() == Some(&self.startup),
        })
    }
    pub fn options(&self) -> io::Result<Options> {
        self.state(&User)
    }

    fn plan<'a, S: Store>(
        &self,
        store: &'a mut S,
        folders: Option<bool>,
        win_e: Option<bool>,
    ) -> io::Result<Plan<'a, S>> {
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
            let command = plan.store.get(RUN, SHORTCUT)?;
            if enable {
                if command.as_ref().is_some_and(|s| s != &self.startup) {
                    return Err(conflict());
                }
                if self.startup.encode_utf16().count() > 260 {
                    return Err(io::Error::other(
                        "The installation path is too long for Windows startup.",
                    ));
                }
                plan.change(RUN, SHORTCUT, Some(&self.startup))?;
            } else if command.as_ref() == Some(&self.startup) {
                plan.change(RUN, SHORTCUT, None)?;
            }
        }
        Ok(plan)
    }
    pub fn apply(&self, folders: Option<bool>, win_e: Option<bool>) -> io::Result<()> {
        self.plan(&mut User, folders, win_e)?
            .apply(|| match win_e {
                Some(true) => crate::shortcut::start(&self.helper),
                Some(false) => crate::shortcut::stop(),
                None => Ok(()),
            })?;
        if folders.is_some() {
            unsafe {
                SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_FLUSHNOWAIT, null(), null());
            }
        }
        Ok(())
    }
}

// Called synchronously by Setup. No arbitrary executable, path or key is accepted.
pub fn dispatch() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--rivet-win-e")) {
        let launched = Shell::from_installation(true).is_some_and(|shell| {
            args.next().is_none()
                && User.get(RUN, SHORTCUT).ok().flatten().as_ref() == Some(&shell.startup)
                && crate::shortcut::run(shell.helper.with_file_name("Rivet.exe")).is_ok()
        });
        std::process::exit(if launched { 0 } else { 1 });
    }
    if first.as_deref() != Some(std::ffi::OsStr::new("--rivet-shell")) {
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
