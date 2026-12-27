// SPDX-License-Identifier: MPL-2.0
use crate::{model::*, search::Stop};
use std::{
    ffi::c_void,
    io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{System::Com::*, UI::Shell::*},
    core::PCWSTR,
};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, UI::Shell as sh};

pub enum Action {
    Open,
    Properties,
    With,
    Copy(PathBuf),
    Move(PathBuf),
    Recycle,
    Rename(String),
    New(String),
}
pub fn valid(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    !s.is_empty()
        && !s.ends_with([' ', '.'])
        && !s.chars().any(|c| c < ' ' || r#"\/:*?"<>|"#.contains(c))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n))
        })
}
fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn rename(p: &Path, to: &Path) -> io::Result<()> {
    check(unsafe {
        MoveFileExW(
            wide(ext(p)).as_ptr(),
            wide(ext(to)).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    })
}
unsafe extern "system" fn progress(
    _: i64,
    _: i64,
    _: i64,
    _: i64,
    _: u32,
    _: u32,
    _: HANDLE,
    _: HANDLE,
    data: *const c_void,
) -> u32 {
    if unsafe { &*data.cast::<AtomicBool>() }.load(Ordering::Relaxed) {
        PROGRESS_CANCEL
    } else {
        PROGRESS_CONTINUE
    }
}
fn copy(p: &Path, to: &Path, stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::other("Cancelled"));
    }
    check(unsafe {
        CopyFileExW(
            wide(ext(p)).as_ptr(),
            wide(ext(to)).as_ptr(),
            Some(progress),
            stop as *const _ as _,
            null_mut(),
            COPY_FILE_FAIL_IF_EXISTS,
        )
    })
}
// A new destination is required at every level. On interruption leave the
// original intact and report the partial copy. Never traverse a junction.
fn copy_tree(source: &Path, target: &Path, stop: &AtomicBool) -> io::Result<()> {
    let attrs = unsafe { GetFileAttributesW(wide(ext(source)).as_ptr()) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        return Err(io::Error::last_os_error());
    }
    if attrs & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return copy(source, target, stop);
    }
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(
            "Extended-path directory links or cloud roots require Shell support",
        ));
    }
    let from = std::fs::canonicalize(ext(source))?;
    let parent = std::fs::canonicalize(ext(target.parent().unwrap()))?;
    if parent
        .to_string_lossy()
        .to_lowercase()
        .starts_with(&format!("{}\\", from.to_string_lossy().to_lowercase()))
        || parent
            .to_string_lossy()
            .eq_ignore_ascii_case(&from.to_string_lossy())
    {
        return Err(io::Error::other("Cannot copy a directory inside itself"));
    }
    let mut pending = vec![(source.to_owned(), target.to_owned())];
    while let Some((src, dst)) = pending.pop() {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("Cancelled"));
        }
        std::fs::create_dir(ext(&dst))?;
        for entry in std::fs::read_dir(ext(&src))? {
            let e = entry?;
            let p = e.path();
            let d = dst.join(e.file_name());
            use std::os::windows::fs::MetadataExt;
            let a = e.metadata()?.file_attributes();
            if a & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(io::Error::other(
                    "Reparse point encountered. Use the Windows Shell for this tree.",
                ));
            }
            if a & FILE_ATTRIBUTE_DIRECTORY != 0 {
                pending.push((p, d))
            } else {
                copy(&p, &d, stop)?
            }
        }
    }
    Ok(())
}
fn item(p: &Path) -> windows::core::Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide(p).as_ptr()), None) }
}
fn shell(hwnd: usize, files: &[PathBuf], action: &Action) -> windows::core::Result<()> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        op.SetOwnerWindow(windows::Win32::Foundation::HWND(hwnd as _))?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOFX_SHOWELEVATIONPROMPT)?;
        let dest = match action {
            Action::Copy(d) | Action::Move(d) => Some(item(d)?),
            _ => None,
        };
        for p in files {
            let src = item(p)?;
            match action {
                Action::Copy(_) => {
                    op.CopyItem(&src, dest.as_ref().unwrap(), PCWSTR::null(), None)?
                }
                Action::Move(_) => {
                    op.MoveItem(&src, dest.as_ref().unwrap(), PCWSTR::null(), None)?
                }
                Action::Recycle => op.DeleteItem(&src, None)?,
                _ => unreachable!(),
            }
        }
        op.PerformOperations()?;
        if op.GetAnyOperationsAborted()?.as_bool() {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x800704c7u32 as i32),
                "Cancelled or skipped. Some items may already have changed.",
            ));
        }
        Ok(())
    }
}
pub fn run(
    hwnd: usize,
    files: Vec<PathBuf>,
    action: Action,
    stop: Stop,
    report: impl Fn(usize),
) -> Result<(), String> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?
    }
    let result = execute(hwnd, &files, action, &stop, report);
    unsafe { CoUninitialize() };
    result
}
fn execute(
    hwnd: usize,
    files: &[PathBuf],
    action: Action,
    stop: &AtomicBool,
    report: impl Fn(usize),
) -> Result<(), String> {
    let Some(p) = files.first() else {
        return Err("Select an item first".into());
    };
    // A share root is a valid destination for New Folder, never a source
    // item to rename, move or recycle.
    if files.iter().any(|f| {
        !f.is_absolute()
            || (f.file_name().is_none()
                && !(matches!(action, Action::New(_)) && crate::network::share(f).is_some()))
    }) {
        return Err("Expected absolute item paths".into());
    }
    let w = wide(p);
    let h = hwnd as HWND;
    match &action {
        Action::Open => {
            let code =
                unsafe { sh::ShellExecuteW(h, null(), w.as_ptr(), null(), null(), 1) } as isize;
            if code <= 32 {
                return Err(format!(
                    "Windows could not open this item (Shell {code}). Check path length and file association."
                ));
            }
        }
        Action::With => {
            let info = sh::OPENASINFO {
                pcszFile: w.as_ptr(),
                pcszClass: null(),
                oaifInFlags: sh::OAIF_EXEC | sh::OAIF_ALLOW_REGISTRATION,
            };
            let hr = unsafe { sh::SHOpenWithDialog(h, &info) };
            if hr < 0 {
                return Err(format!("Open With failed ({hr:#x})"));
            }
        }
        Action::Properties => check(unsafe {
            sh::SHObjectProperties(h, sh::SHOP_FILEPATH as u32, w.as_ptr(), null())
        })
        .map_err(|e| format!("Shell properties unavailable: {e}"))?,
        Action::New(name) => {
            if !valid(name) {
                return Err("Invalid folder name".into());
            }
            std::fs::create_dir(ext(&p.join(name))).map_err(|e| e.to_string())?
        }
        Action::Rename(name) => {
            if !valid(name) {
                return Err("Invalid name".into());
            }
            for (i, f) in files.iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    return Err(format!("Stopped after {i} items"));
                }
                let target = if files.len() == 1 {
                    f.with_file_name(name)
                } else {
                    let mut n = std::ffi::OsString::from(format!("{name} {:03}", i + 1));
                    if !ext(f).is_dir() {
                        if let Some(e) = f.extension() {
                            n.push(".");
                            n.push(e)
                        }
                    }
                    f.with_file_name(n)
                };
                if f != &target {
                    rename(f, &target).map_err(|e| format!("{i} completed. {}: {e}", label(f)))?
                }
                report(i + 1)
            }
        }
        Action::Copy(d) | Action::Move(d)
            if files.iter().any(|f| {
                wide(f)
                    .len()
                    .max(wide(&d.join(f.file_name().unwrap())).len())
                    >= 260
            }) =>
        {
            for (i, f) in files.iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    return Err(format!("Stopped after {i} items"));
                }
                let target = d.join(f.file_name().unwrap());
                if matches!(action, Action::Move(_)) {
                    rename(f, &target)
                } else {
                    copy_tree(f, &target, stop)
                }
                .map_err(|e| format!("{i} completed. Extended path • {}: {e}. A partial directory copy may remain.", label(f)))?;
                report(i + 1)
            }
        }
        _ => shell(hwnd, files, &action).map_err(|e| {
            format!("Windows Shell • {e}\nCheck permissions, connectivity and Shell path limits.")
        })?,
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for n in ["..", "file.", "COM1.log", "NUL", r"a\b", "x:y", ""] {
            assert!(!valid(n))
        }
        assert!(valid("旅 1.jpg"))
    }
    #[test]
    fn deep_lifecycle() {
        let root = std::env::temp_dir().join(format!("rivet-{}-deep", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut dir = root.clone();
        while wide(&dir).len() < 330 {
            dir.push("東京 🖖 abcdefghijklmnop");
            std::fs::create_dir(ext(&dir)).unwrap()
        }
        let f = dir.join("résumé.txt");
        let g = dir.join("夜.txt");
        let h = dir.join("moved.txt");
        std::fs::write(ext(&f), b"one").unwrap();
        let stop = AtomicBool::new(true);
        assert!(copy(&f, &g, &stop).is_err());
        assert!(!ext(&g).exists());
        stop.store(false, Ordering::Relaxed);
        copy(&f, &g, &stop).unwrap();
        std::fs::write(ext(&g), b"two").unwrap();
        assert!(copy(&f, &g, &stop).is_err());
        assert!(rename(&f, &g).is_err());
        rename(&g, &h).unwrap();
        assert_eq!(std::fs::read(ext(&h)).unwrap(), b"two");
        let job = crate::search::start(
            root.clone(),
            "résu ext:txt size>2".into(),
            true,
            0,
            false,
            None,
        );
        loop {
            if let crate::search::Update::Done(rows, _, _) = job.rx.recv().unwrap() {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].path, f);
                break;
            }
        }
        let dest = root.join("destination");
        std::fs::create_dir(&dest).unwrap();
        execute(0, &[dir.clone()], Action::Copy(dest.clone()), &stop, |_| {}).unwrap();
        let new = dest.join(dir.file_name().unwrap());
        assert_eq!(std::fs::read(ext(&new.join("moved.txt"))).unwrap(), b"two");
        assert!(copy_tree(&dir, &new, &stop).is_err());
        assert!(copy_tree(&dir, &dir.join("cycle"), &stop).is_err());
        execute(0, &[h.clone()], Action::Move(dest.clone()), &stop, |_| {}).unwrap();
        assert!(!ext(&h).exists());
        assert_eq!(std::fs::read(dest.join("moved.txt")).unwrap(), b"two");
        std::fs::remove_file(ext(&f)).unwrap();
        std::fs::remove_dir_all(ext(&root)).unwrap();
    }
}
#[cfg(test)]
#[test]
fn shell_transfer() {
    let base = std::env::temp_dir().join(format!("rivet-shell-{}", std::process::id()));
    let dest = base.join("in");
    let other = base.join("out");
    std::fs::create_dir(&base).unwrap();
    std::fs::create_dir(&dest).unwrap();
    std::fs::create_dir(&other).unwrap();
    let p = base.join("test.txt");
    std::fs::write(&p, "sample").unwrap();
    run(
        0,
        vec![p.clone()],
        Action::Copy(dest.clone()),
        Stop::default(),
        |_| {},
    )
    .unwrap();
    let q = dest.join("test.txt");
    assert_eq!(std::fs::read(&q).unwrap(), b"sample");
    run(
        0,
        vec![q.clone()],
        Action::Move(other.clone()),
        Stop::default(),
        |_| {},
    )
    .unwrap();
    assert!(!q.exists());
    assert!(p.exists());
    assert_eq!(std::fs::read(other.join("test.txt")).unwrap(), b"sample");
    std::fs::remove_dir_all(base).unwrap();
}
