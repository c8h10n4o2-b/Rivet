// SPDX-License-Identifier: MPL-2.0
use crate::model::{os, wide};
use std::{io, path::PathBuf, ptr::copy_nonoverlapping};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*},
    UI::Shell::DragQueryFileW,
};
struct Clip;
impl Drop for Clip {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
fn open(h: HWND) -> io::Result<Clip> {
    if unsafe { OpenClipboard(h) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(Clip)
    }
}
fn effect() -> u32 {
    unsafe { RegisterClipboardFormatW(wide("Preferred DropEffect").as_ptr()) }
}
pub fn paths(h: HANDLE) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0))
            .filter_map(|i| {
                let n = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                if n == 0 {
                    return None;
                }
                let mut s = vec![0; n as usize + 1];
                if DragQueryFileW(h, i, s.as_mut_ptr(), n + 1) != n {
                    return None;
                }
                Some(os(&s).into())
            })
            .collect()
    }
}
#[cfg(test)]
thread_local! {pub static FIXTURE:std::cell::RefCell<Option<(Vec<u8>,bool)>>=const{std::cell::RefCell::new(None)};}
pub fn get(h: HWND) -> io::Result<(Vec<PathBuf>, bool, u32)> {
    #[cfg(test)]
    if let Some((b, cut)) = FIXTURE.with_borrow(|x| x.clone()) {
        unsafe {
            let m = GlobalAlloc(GMEM_MOVEABLE, b.len());
            let p = GlobalLock(m);
            copy_nonoverlapping(b.as_ptr(), p.cast(), b.len());
            GlobalUnlock(m);
            let files = paths(m);
            GlobalFree(m);
            return Ok((files, cut, 0));
        }
    }

    let _guard = open(h)?;
    unsafe {
        let data = GetClipboardData(15);
        if data.is_null() {
            return Err(io::Error::other("Clipboard has no file selection"));
        }
        let files = paths(data);
        let e = GetClipboardData(effect());
        let mut cut = false;
        if !e.is_null() && GlobalSize(e) >= 4 {
            let p = GlobalLock(e);
            if !p.is_null() {
                cut = *p.cast::<u32>() == 2;
                GlobalUnlock(e);
            }
        }
        Ok((files, cut, GetClipboardSequenceNumber()))
    }
}
pub fn clear_cut(h: HWND, seq: u32) {
    if let Ok(_guard) = open(h) {
        unsafe {
            if seq != 0 && seq == GetClipboardSequenceNumber() {
                EmptyClipboard();
            }
        }
    }
}
fn put(format: u32, bytes: &[u8]) -> io::Result<()> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if mem.is_null() {
            return Err(io::Error::last_os_error());
        }
        let p = GlobalLock(mem);
        if p.is_null() {
            GlobalFree(mem);
            return Err(io::Error::last_os_error());
        }
        copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        GlobalUnlock(mem);
        if SetClipboardData(format, mem).is_null() {
            let e = io::Error::last_os_error();
            GlobalFree(mem);
            return Err(e);
        }
        Ok(())
    }
}
fn encode(files: &[PathBuf], text: bool) -> Vec<u8> {
    // DROPFILES header, pFiles=20, fWide=TRUE.
    let mut b = if text { vec![] } else { vec![0; 20] };
    if !text {
        b[0] = 20;
        b[16] = 1
    }
    for (i, f) in files.iter().enumerate() {
        if text && i > 0 {
            b.extend([13, 0, 10, 0])
        }
        let mut v = wide(f);
        if text {
            v.pop();
        }
        b.extend(v.into_iter().flat_map(u16::to_le_bytes))
    }
    b.extend([0, 0]);
    b
}
pub fn set(h: HWND, files: &[PathBuf], cut: bool, text: bool) -> io::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let b = encode(files, text);
    #[cfg(test)]
    if FIXTURE.with_borrow(|x| x.is_some()) {
        FIXTURE.set(Some((b, cut)));
        return Ok(());
    }
    let _guard = open(h)?;
    if unsafe { EmptyClipboard() } == 0 {
        return Err(io::Error::last_os_error());
    }
    if text {
        put(13, &b)
    } else {
        put(15, &b)?;
        put(effect(), &(if cut { 2u32 } else { 1 }).to_le_bytes())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dropfiles() {
        let files = vec![
            PathBuf::from(r"C:\夜\day.jpg"),
            PathBuf::from(r"\\host\share").join("🖖".repeat(150)),
        ];
        let b = encode(&files, false);
        unsafe {
            let m = GlobalAlloc(GMEM_MOVEABLE, b.len());
            let p = GlobalLock(m);
            copy_nonoverlapping(b.as_ptr(), p.cast(), b.len());
            GlobalUnlock(m);
            assert_eq!(paths(m), files);
            GlobalFree(m);
        }
    }
}

// Run only in a dedicated test process. Never empty the desktop clipboard.
#[cfg(test)]
#[test]
#[ignore = "requires a private, non-interactive Windows station and a dedicated test process"]
fn isolated_clipboard() {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{System::StationsAndDesktops::*, UI::WindowsAndMessaging::*};
    unsafe {
        let original = GetProcessWindowStation();
        let name = wide(format!(
            "RivetTest-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let station = CreateWindowStationW(name.as_ptr(), 1, 0x37f, null());
        assert!(
            !station.is_null() && station != original,
            "{}",
            io::Error::last_os_error()
        );
        assert_ne!(SetProcessWindowStation(station), 0);
        let desk = CreateDesktopW(wide("Fixture").as_ptr(), null(), null(), 0, 0x1ff, null());
        assert!(!desk.is_null(), "{}", io::Error::last_os_error());
        assert_ne!(SetThreadDesktop(desk), 0);
        assert_eq!(GetProcessWindowStation(), station);
        assert_eq!(CountClipboardFormats(), 0);
        let h = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!h.is_null());
        let files = vec![PathBuf::from(r"C:\test\夜.txt")];
        for cut in [false, true] {
            set(h, &files, cut, false).unwrap();
            let (paths, mv, seq) = get(h).unwrap();
            assert_eq!(paths, files);
            assert_eq!(mv, cut);
            clear_cut(h, seq);
        }
        DestroyWindow(h);
    }
}
