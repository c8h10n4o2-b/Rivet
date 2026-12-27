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
pub fn get(h: HWND) -> io::Result<(Vec<PathBuf>, bool, u32)> {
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
