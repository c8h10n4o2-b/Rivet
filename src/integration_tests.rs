// SPDX-License-Identifier: MPL-2.0
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
struct Memory {
    values: BTreeMap<(String, String), String>,
    fail_on: Option<usize>,
    writes: usize,
}
impl Store for Memory {
    fn get(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        Ok(self.values.get(&(key.into(), name.into())).cloned())
    }
    fn set(&mut self, key: &str, name: &str, value: Option<&str>) -> io::Result<()> {
        self.writes += 1;
        if self.fail_on == Some(self.writes) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let k = (key.into(), name.into());
        if let Some(s) = value {
            self.values.insert(k, s.to_owned());
        } else {
            self.values.remove(&k);
        }
        Ok(())
    }
}

fn app() -> Shell {
    Shell::new(r"C:\Users\Test Account\AppData\Local\Programs\Rivet\Rivet.exe")
}
impl Shell {
    fn update(
        &self,
        store: &mut Memory,
        folders: Option<bool>,
        win_e: Option<bool>,
    ) -> io::Result<()> {
        self.plan(store, folders, win_e)?.apply(|| Ok(()))
    }
}

#[test]
fn independent_actions_preserve_prior_defaults_across_reinstall() {
    let mut s = Memory::default();
    s.set(FOLDERS[0], "", Some("old.manager")).unwrap();
    s.set(FOLDERS[1], "", Some("")).unwrap();
    let original = s.values.clone();
    let app = app();
    for _ in 0..2 {
        app.update(&mut s, Some(true), None).unwrap();
        assert_eq!(
            app.state(&s).unwrap(),
            Options {
                folders: true,
                win_e: false
            }
        );
        assert_eq!(s.get(FOLDERS[0], "").unwrap().as_deref(), Some(VERB));
        assert_eq!(s.get(FOLDERS[1], "").unwrap().as_deref(), Some(VERB));
    }
    app.update(&mut s, None, Some(true)).unwrap();
    assert_eq!(
        s.get(RUN, SHORTCUT).unwrap().as_deref(),
        Some(
            r#""C:\Users\Test Account\AppData\Local\Programs\Rivet\RivetShortcut.exe" --rivet-win-e"#
        )
    );
    app.update(&mut s, Some(false), None).unwrap();
    assert_eq!(
        app.state(&s).unwrap(),
        Options {
            folders: false,
            win_e: true
        }
    );
    app.update(&mut s, None, Some(false)).unwrap();
    assert_eq!(s.values, original);
}

#[test]
fn another_file_managers_newer_choice_wins() {
    let mut s = Memory::default();
    let app = app();
    app.update(&mut s, Some(true), Some(true)).unwrap();
    s.set(FOLDERS[0], "", Some("other")).unwrap();
    s.set(RUN, SHORTCUT, Some("other.exe")).unwrap();
    app.update(&mut s, Some(false), Some(false)).unwrap();
    assert_eq!(s.get(FOLDERS[0], "").unwrap().as_deref(), Some("other"));
    assert_eq!(s.get(RUN, SHORTCUT).unwrap().as_deref(), Some("other.exe"));
    assert_eq!(s.values.len(), 2);
}

#[test]
fn preexisting_startup_entry_is_left_alone() {
    let mut s = Memory::default();
    s.set(RUN, SHORTCUT, Some("existing")).unwrap();
    let original = s.values.clone();
    assert!(app().update(&mut s, Some(true), Some(true)).is_err());
    assert_eq!(s.values, original);
}

#[test]
fn helper_error_reverts_all_pending_actions() {
    let mut s = Memory::default();
    for enable in [true, false] {
        if !enable {
            app().update(&mut s, Some(true), Some(true)).unwrap();
        }
        let before = s.values.clone();
        let result = app()
            .plan(&mut s, Some(enable), Some(enable))
            .unwrap()
            .apply(|| Err(io::Error::other("helper unavailable")));
        assert!(result.is_err());
        assert_eq!(s.values, before);
    }
}

#[test]
fn rollback_each_failed_write_in_both_directions() {
    for enable in [true, false] {
        let mut s = Memory::default();
        let app = app();
        s.set(FOLDERS[1], "", Some("none")).unwrap();
        if !enable {
            app.update(&mut s, Some(true), Some(true)).unwrap();
        }
        let original = s.values.clone();
        for pos in 1..=9 {
            s.writes = 0;
            s.fail_on = Some(pos);
            let result = app.update(&mut s, Some(enable), Some(enable));
            if pos == 9 {
                result.unwrap();
                break;
            }
            assert!(result.is_err());
            assert_eq!(s.values, original);
        }
    }
}

#[test]
fn shell_command_round_trips_roots_and_spaces() {
    use windows_sys::Win32::{Foundation::LocalFree, UI::Shell::CommandLineToArgvW};
    let app = app();
    for input in [
        r"C:\",
        r"C:\My Files\山",
        r"\\server\share name\",
        r"C:\My Files\",
    ] {
        let cmd = wide(app.browse.replace("%1", input));
        let mut count = 0;
        unsafe {
            let args = CommandLineToArgvW(cmd.as_ptr(), &mut count);
            assert!(!args.is_null());
            assert_eq!(count, 2);
            let arg = windows_core::PCWSTR(*args.add(1)).to_string().unwrap();
            LocalFree(args.cast());
            assert_eq!(
                crate::network::resolve(None, Path::new(&arg)).unwrap(),
                Path::new(input)
            );
        }
    }
}
