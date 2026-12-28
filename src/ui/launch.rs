// SPDX-License-Identifier: MPL-2.0
//! Route path launches to the frontmost main window of the same settings
//! profile. No command lines or file operations are accepted by the receiver.
use super::*;
use std::{cell::Cell, path::Path};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;

const PROPERTY: *const u16 = w!("Rivet.OpenTab.1");
const MAX_UNITS: usize = 32768;
thread_local! { pub(super) static PROFILE: Cell<usize> = const { Cell::new(0) }; }

pub(super) unsafe fn register(h: H) {
    let id = PROFILE.get();
    if id != 0 {
        SetPropW(h, PROPERTY, id as _);
    }
}

pub(super) unsafe fn unregister(h: H) {
    RemovePropW(h, PROPERTY);
}

fn decode(data: &[u16]) -> Option<PathBuf> {
    let path = data.strip_suffix(&[0])?;
    if path.is_empty() || path.contains(&0) || data.len() > MAX_UNITS {
        return None;
    }
    let path = PathBuf::from(os(path));
    (this_pc(&path) || path.is_absolute() || network::server(&path).is_some()).then_some(path)
}

// Windows owns the WM_COPYDATA buffer only until this callback returns.
pub(super) unsafe fn receive(h: H, l: isize) -> isize {
    if l == 0 || PROFILE.get() == 0 {
        return 0;
    }
    let data = &*(l as *const COPYDATASTRUCT);
    let bytes = data.cbData as usize;
    if data.dwData != PROFILE.get()
        || data.lpData.is_null()
        || !data.lpData.cast::<u16>().is_aligned()
        || !(4..=2 * MAX_UNITS).contains(&bytes)
        || !bytes.is_multiple_of(2)
    {
        return 0;
    }
    let Some(path) = decode(std::slice::from_raw_parts(data.lpData.cast(), bytes / 2)) else {
        return 0;
    };
    push(h, Event::OpenTab(path));
    PostMessageW(h, WM_NULL, 0, 0);
    1
}

pub(super) unsafe fn forward(profile: usize, path: &Path) -> bool {
    let mut text = wide(path);
    if text.len() > MAX_UNITS {
        return false;
    }
    let data = COPYDATASTRUCT {
        dwData: profile,
        cbData: (text.len() * 2) as u32,
        lpData: text.as_mut_ptr().cast(),
    };
    // The mutex may exist slightly before the first window is ready.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let mut h = null_mut();
        loop {
            h = FindWindowExW(null_mut(), h, CLASS, null());
            if h.is_null() {
                break;
            }
            if GetPropW(h, PROPERTY) as usize != profile {
                continue;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if pid == 0 {
                continue;
            }
            AllowSetForegroundWindow(pid);
            let mut accepted = 0;
            return SendMessageTimeoutW(
                h,
                WM_COPYDATA,
                0,
                ptr(&data),
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                2000,
                &mut accepted,
            ) != 0
                && accepted == 1;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_messages_only_carry_one_location() {
        for path in [r"C:\with spaces", r"\\server\share", r"\\server", THIS_PC] {
            assert_eq!(decode(&wide(path)), Some(path.into()));
        }
        for invalid in ["", "--portable", "relative", "This PC", "C:\\abc\0another"] {
            assert!(decode(&wide(invalid)).is_none());
        }
        assert!(decode(&[67, 58, 92]).is_none());
        assert!(decode(&wide(format!("C:\\{}", "x".repeat(MAX_UNITS)))).is_none());
    }
}
