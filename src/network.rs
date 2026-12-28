// SPDX-License-Identifier: MPL-2.0
//! A bare UNC host is a virtual folder. Rust only considers UNC paths with
//! both a host and a share absolute, so never join a host to the active drive.
use crate::model::wide;
use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::ERROR_MORE_DATA, NetworkManagement::NetManagement::NetApiBufferFree,
    Storage::FileSystem::*,
};

fn unc(p: &Path) -> bool {
    matches!(
        p.as_os_str().as_encoded_bytes(),
        [b'\\' | b'/', b'\\' | b'/', ..]
    )
}

pub fn server(p: &Path) -> Option<&OsStr> {
    if !unc(p) {
        return None;
    }
    let mut parts = p.components();
    let host = match parts.next()? {
        Component::RootDir => match parts.next()? {
            Component::Normal(name) if parts.next().is_none() => name,
            _ => return None,
        },
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::VerbatimUNC(name, share) if share.is_empty() => name,
            _ => return None,
        },
        _ => return None,
    };
    (!host.is_empty()
        && host != "."
        && host != ".."
        && !host
            .as_encoded_bytes()
            .iter()
            .any(|c| matches!(c, b'?' | b'*' | b':' | b'/' | b'\\' | 0)))
    .then_some(host)
}

pub fn share(p: &Path) -> Option<(&OsStr, &OsStr)> {
    if !unc(p) || p.parent().is_some() {
        return None;
    }
    let Component::Prefix(prefix) = p.components().next()? else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(host, name) | Prefix::VerbatimUNC(host, name) if !name.is_empty() => {
            Some((host, name))
        }
        _ => None,
    }
}

pub fn parent(p: &Path) -> Option<PathBuf> {
    if crate::model::this_pc(p) || server(p).is_some() {
        return None;
    }
    if let Some((host, _)) = share(p) {
        let mut path = OsString::from(r"\\");
        path.push(host);
        path.push(r"\");
        return Some(path.into());
    }
    p.parent().map(Path::to_owned)
}

pub fn resolve(base: Option<&Path>, input: &Path) -> io::Result<PathBuf> {
    if crate::model::this_pc(input)
        || (base.is_some() && input.as_os_str().eq_ignore_ascii_case("This PC"))
    {
        return Ok(crate::model::THIS_PC.into());
    }
    let path = match base {
        Some(dir) if !unc(input) && !input.is_absolute() => {
            if crate::model::this_pc(dir) {
                if input == Path::new(".") || input == Path::new("..") {
                    return Ok(dir.to_owned());
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Enter a full path or select a drive.",
                ));
            }
            if input == Path::new("..") && share(dir).is_some() {
                return Ok(parent(dir).unwrap());
            }
            if server(dir).is_some() && (input == Path::new("..") || input == Path::new(".")) {
                return Ok(dir.to_owned());
            }
            dir.join(input)
        }
        _ => input.to_owned(),
    };
    let path = std::path::absolute(path)?;
    if !path.is_absolute() && server(&path).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            r"Enter a folder, \\server or \\server\share.",
        ));
    }
    Ok(path)
}

// Keep only visible SMB disk shares. A returned name must be one component
// before it can be appended to the server path.
fn visible(kind: SHARE_TYPE, name: &OsStr) -> bool {
    kind & (STYPE_MASK | STYPE_SPECIAL) == STYPE_DISKTREE
        && !name.is_empty()
        && name != "."
        && name != ".."
        && !name.as_encoded_bytes().ends_with(b"$")
        && !name
            .as_encoded_bytes()
            .iter()
            .any(|b| matches!(b, b'\\' | b'/' | b':' | 0))
}

struct Page(*mut u8);
impl Drop for Page {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                NetApiBufferFree(self.0.cast());
            }
        }
    }
}

// Safety: each level-1 record must point to a NUL-terminated name that
// remains valid for this call, or contain a null pointer.
unsafe fn visit(records: &[SHARE_INFO_1], stop: &AtomicBool, mut emit: impl FnMut(OsString)) {
    for info in records {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if info.shi1_netname.is_null() {
            continue;
        }
        let name = windows::core::PCWSTR(info.shi1_netname);
        let name = OsString::from_wide(unsafe { name.as_wide() });
        if visible(info.shi1_type, &name) {
            emit(name);
        }
    }
}

#[cfg(test)]
pub(crate) static SHARE_READS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

// Called exclusively by the list and tree workers. NetShareEnum may block
// inside Windows. Dropping the active job detaches it from the UI immediately.
pub fn shares(host: &OsStr, stop: &AtomicBool, mut emit: impl FnMut(OsString)) -> io::Result<()> {
    #[cfg(test)]
    if host == "rivet-test.invalid" || host == "cancel-test.invalid" {
        if host == "rivet-test.invalid" {
            SHARE_READS.fetch_add(1, Ordering::Relaxed);
        }
        let mut names = ["Shared files", "資料", "private$", "printer"].map(wide);
        let records: Vec<_> = names
            .iter_mut()
            .enumerate()
            .map(|(i, name)| SHARE_INFO_1 {
                shi1_netname: name.as_mut_ptr(),
                shi1_type: if i == 3 { STYPE_PRINTQ } else { STYPE_DISKTREE },
                shi1_remark: null_mut(),
            })
            .collect();
        unsafe {
            visit(&records, stop, emit);
        }
        return Ok(());
    }
    let mut target = OsString::from(r"\\");
    target.push(host);
    let target = wide(target);
    let mut resume = 0;
    while !stop.load(Ordering::Relaxed) {
        let mut page = Page(null_mut());
        let (mut read, mut total) = (0, 0);
        let status = unsafe {
            NetShareEnum(
                target.as_ptr(),
                1,
                &mut page.0,
                64 * 1024,
                &mut read,
                &mut total,
                &mut resume,
            )
        };
        if status != 0 && status != ERROR_MORE_DATA {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        if (read != 0 && page.0.is_null()) || (read == 0 && status == ERROR_MORE_DATA) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Incomplete network share list",
            ));
        }
        if read != 0 {
            // NetShareEnum owns the records and strings until Page is dropped.
            unsafe {
                let records =
                    std::slice::from_raw_parts(page.0.cast::<SHARE_INFO_1>(), read as usize);
                visit(records, stop, &mut emit);
            }
        }
        if status == 0 {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Config, Shortcut, Tab, ext};
    #[test]
    fn unc_address_and_history() {
        let local = Path::new(r"C:\Downloads");
        for host in ["serenity.local", "NAS", "192.0.2.1", "夜"] {
            for input in [
                format!(r"\\{host}\"),
                format!(r"\\{host}"),
                format!("//{host}/"),
            ] {
                let p = resolve(Some(local), Path::new(&input)).unwrap();
                assert_eq!(server(&p), Some(OsStr::new(host)));
                assert!(parent(&p).is_none());
                assert_eq!(resolve(None, Path::new(&input)).unwrap(), p);
                let root = resolve(Some(&p), Path::new("Shared files")).unwrap();
                assert_eq!(
                    root.as_os_str(),
                    OsStr::new(&format!(r"\\{host}\Shared files"))
                );
                assert_eq!(resolve(Some(&root), Path::new("..")).unwrap(), p);
                assert_eq!(parent(&root).unwrap(), p);
                let mut t = Tab::new(local.to_owned());
                t.go(p.clone());
                t.go(root.clone());
                t.history(false);
                assert_eq!(t.path, p);
                t.history(true);
                assert_eq!(t.path, root);
            }
        }
        assert_eq!(
            resolve(Some(local), Path::new(r"..\Work")).unwrap(),
            Path::new(r"C:\Work")
        );
        assert_eq!(
            resolve(Some(local), Path::new(r"\Work")).unwrap(),
            Path::new(r"C:\Work")
        );
        for path in [
            r"\nas",
            r"C:\nas",
            r"\\nas\share",
            r"\\nas\share\folder",
            r"\\",
            r"\\?",
            r"\\.\C:",
            r"\\?\C:\",
        ] {
            assert_eq!(server(Path::new(path)), None);
        }
    }

    #[test]
    fn network_tabs_and_shortcuts_round_trip() {
        let root = PathBuf::from(r"\\nas\");
        let mut cfg = Config::default();
        cfg.tabs.push(Tab::new(root.clone()));
        cfg.favourites.push(Shortcut::folder(root.clone()));
        cfg.shortcuts.push(Shortcut::folder(root.clone()));
        let restored: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(
            restored.tabs.last().unwrap().path.as_os_str(),
            root.as_os_str()
        );
        assert_eq!(restored.favourites.last().unwrap().path, root);
        assert_eq!(restored.shortcuts.last().unwrap().path, root);
        assert!(
            serde_json::from_slice::<Tab>(
                &serde_json::to_vec(&Tab::new("relative".into())).unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn share_paths_and_long_unc() {
        let base = Path::new(r"D:\local");
        let root = Path::new(r"\\nas\Shared files");
        let path = root
            .join("資料")
            .join("z".repeat(160))
            .join("z".repeat(150));
        assert_eq!(
            resolve(Some(base), &path).unwrap().as_os_str(),
            path.as_os_str()
        );
        assert_eq!(parent(&path).unwrap(), path.parent().unwrap());
        assert_eq!(share(root).unwrap().1, "Shared files");
        assert_eq!(share(&ext(root)).unwrap().1, "Shared files");
        assert_eq!(server(&ext(root)), None);
        assert_eq!(server(Path::new(r"\\?\UNC\nas\")), Some(OsStr::new("nas")));
        assert_eq!(
            resolve(Some(base), &ext(&path)).unwrap().as_os_str(),
            ext(&path).as_os_str()
        );
        assert_eq!(
            parent(&ext(root)).unwrap().as_os_str(),
            OsStr::new(r"\\nas\")
        );
    }
    #[test]
    fn stop_between_share_rows() {
        let stop = AtomicBool::new(false);
        let mut count = 0;
        shares(OsStr::new("cancel-test.invalid"), &stop, |_| {
            count += 1;
            stop.store(true, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(count, 1);
    }
    #[test]
    fn only_visible_disk_shares() {
        assert!(visible(STYPE_DISKTREE, OsStr::new("Shared files")));
        assert!(visible(STYPE_TEMPORARY, OsStr::new("資料")));
        for ty in [STYPE_IPC, STYPE_DEVICE, STYPE_PRINTQ, STYPE_SPECIAL] {
            assert!(!visible(ty, OsStr::new("Other")));
        }
        for name in [
            "",
            "..",
            ".",
            "hidden$",
            r"\\another\share",
            "../other",
            r"A:\folder",
        ] {
            assert!(!visible(STYPE_DISKTREE, OsStr::new(name)));
        }
    }
}
