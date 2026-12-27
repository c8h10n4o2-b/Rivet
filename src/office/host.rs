// SPDX-License-Identifier: MPL-2.0
//! Native preview broker. This code runs only in a private copy of Rivet.
//! Office controls the renderer. Rivet never automates Word, Excel or PowerPoint.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use crate::model::{ext, wide};
use std::{
    ffi::OsString,
    io::{Read, Write},
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    ptr::null_mut,
};
use windows::{
    Win32::{
        Foundation::{E_NOTIMPL, HWND, RECT},
        System::{Com::*, Ole::*},
        UI::{
            Shell::{PropertiesSystem::*, *},
            WindowsAndMessaging::MSG,
        },
    },
    core::{GUID, Interface, PCWSTR, implement},
};
use windows_sys::Win32::{
    Storage::FileSystem::*, System::Registry::*, UI::WindowsAndMessaging as wm,
};

#[implement(IPreviewHandlerFrame)]
struct Frame;
impl IPreviewHandlerFrame_Impl for Frame_Impl {
    fn GetWindowContext(&self) -> windows::core::Result<PREVIEWHANDLERFRAMEINFO> {
        Err(E_NOTIMPL.into())
    }
    fn TranslateAccelerator(&self, _: *const MSG) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

unsafe fn registered(kind: &str, id: &str) -> bool {
    let key = format!(
        r".{}\shellex\{{8895b1c6-b41f-4c1c-a562-0d564250836f}}",
        kind
    );
    let mut value = [0u16; 64];
    let mut bytes = size_of_val(&value) as u32;
    if RegGetValueW(
        HKEY_CLASSES_ROOT,
        wide(key).as_ptr(),
        std::ptr::null(),
        RRF_RT_REG_SZ,
        null_mut(),
        value.as_mut_ptr().cast(),
        &mut bytes,
    ) != 0
        || !crate::model::os(&value)
            .to_string_lossy()
            .eq_ignore_ascii_case(id)
    {
        return false;
    }
    let has = |root, key: &str| {
        let mut len = 0;
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(id).as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            &mut len,
        ) == 0
    };
    let blocked = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if has(root, blocked) {
            return false;
        }
        for name in ["NoReadingPane", "NoPreviewPane"] {
            let mut val = 0u32;
            let mut bytes = 4;
            if RegGetValueW(
                root,
                wide(r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer").as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut val as *mut u32).cast(),
                &mut bytes,
            ) == 0
                && val != 0
            {
                return false;
            }
        }
    }
    has(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\PreviewHandlers",
    )
}

unsafe fn eligible(path: &Path) -> Result<(), i32> {
    use Urlmon::*;
    let m = std::fs::symlink_metadata(ext(path)).map_err(|_| MISSING)?;
    let a = m.file_attributes();
    if crate::search::cloud(a, 0) == "Online only" {
        return Err(OFFLINE);
    }
    if !m.is_file() || m.file_type().is_symlink() || a & FILE_ATTRIBUTE_ENCRYPTED != 0 {
        return Err(BLOCKED);
    }
    if a & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        let mut d = WIN32_FIND_DATAW::default();
        let f = FindFirstFileW(wide(ext(path)).as_ptr(), &mut d);
        if f == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return Err(BLOCKED);
        }
        FindClose(f);
        if d.dwReserved0 & 0xffff0fff != 0x9000001a {
            return Err(BLOCKED);
        }
    }
    if m.len() > 64 * 1024 * 1024 {
        return Err(LARGE);
    }
    // Preserve the original path and its origin. Never unblock a file or
    // copy it to a temporary location to work around a handler restriction.
    let mut security = None;
    CoInternetCreateSecurityManager(None, &mut security, 0).map_err(|_| BLOCKED)?;
    let mut zone = u32::MAX;
    security
        .ok_or(BLOCKED)?
        .MapUrlToZone(
            PCWSTR(wide(path).as_ptr()),
            &mut zone,
            MUTZ_ISFILE | MUTZ_REQUIRESAVEDFILECHECK | MUTZ_DONT_USE_CACHE,
        )
        .map_err(|_| BLOCKED)?;
    if zone > 2 {
        return Err(BLOCKED);
    }
    Ok(())
}

struct Renderer {
    handler: IPreviewHandler,
    initialized: bool,
    site: Option<IObjectWithSite>,
}
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if self.initialized {
                let _ = self.handler.Unload();
            }
            if let Some(site) = &self.site {
                let _ = site.SetSite(None);
            }
        }
    }
}

unsafe fn render(path: &Path, window: usize, pid: u32) -> Result<(), i32> {
    let host = HWND(window as _);
    let valid = || {
        let mut owner = 0;
        wm::GetWindowThreadProcessId(host.0, &mut owner);
        owner == pid && wm::GetDlgCtrlID(host.0) == 35
    };
    let mut class = [0u16; 64];
    if !valid()
        || !path.is_absolute()
        || wm::GetClassNameW(wm::GetParent(host.0), class.as_mut_ptr(), class.len() as _) == 0
        || crate::model::os(&class) != "Rivet.Main.1"
    {
        return Err(MISSING);
    }
    let kind = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_uppercase();
    let (id, cls) = handler(&kind).ok_or(UNAVAILABLE)?;
    if !registered(&kind, id) {
        return Err(UNAVAILABLE);
    }
    eligible(path)?;
    if !connected() || !valid() {
        return Ok(());
    }
    let preview: IPreviewHandler =
        CoCreateInstance(&GUID::from_u128(cls), None, CLSCTX_LOCAL_SERVER).map_err(|e| {
            if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
                DENIED
            } else {
                ACTIVATE
            }
        })?;
    let mut instance = Renderer {
        site: preview.cast().ok(),
        handler: preview,
        initialized: false,
    };
    let preview = &instance.handler;
    let frame: IPreviewHandlerFrame = Frame.into();
    if let Some(site) = &instance.site {
        site.SetSite(&frame).map_err(|_| SITE)?;
    }
    if !connected() || !valid() {
        return Ok(());
    }
    eligible(path)?;
    let filename = wide(path);
    let name = PCWSTR(filename.as_ptr());
    // Prefer the original file so Office can apply its own Trust Center rules.
    if let Ok(file) = preview.cast::<IInitializeWithFile>() {
        file.Initialize(name, STGM_READ.0).map_err(|_| INIT)?;
    } else if let Ok(item) = preview.cast::<IInitializeWithItem>() {
        let shell: IShellItem = SHCreateItemFromParsingName(name, None).map_err(|_| INIT)?;
        item.Initialize(&shell, STGM_READ.0).map_err(|_| INIT)?;
    } else {
        let init = preview.cast::<IInitializeWithStream>().map_err(|_| INIT)?;
        let stream =
            SHCreateStreamOnFileEx(name, (STGM_READ | STGM_SHARE_DENY_NONE).0, 0, false, None)
                .map_err(|_| INIT)?;
        init.Initialize(&stream, STGM_READ.0).map_err(|_| INIT)?;
    }
    instance.initialized = true;
    let area = || {
        let mut r = windows_sys::Win32::Foundation::RECT::default();
        windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(host.0, &mut r);
        RECT {
            left: 0,
            top: 0,
            right: r.right,
            bottom: r.bottom,
        }
    };
    if !valid() || !connected() {
        return Ok(());
    }
    let mut bounds = area();
    preview.SetWindow(host, &bounds).map_err(|_| WINDOW)?;
    preview.DoPreview().map_err(|_| RENDER)?;
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut msg = wm::MSG::default();
    while connected() && valid() {
        for _ in 0..64 {
            if wm::PeekMessageW(&mut msg, null_mut(), 0, 0, wm::PM_REMOVE) == 0 {
                break;
            }
            if msg.message == wm::WM_QUIT {
                return Ok(());
            }
            wm::TranslateMessage(&msg);
            wm::DispatchMessageW(&msg);
        }
        let next = area();
        if next != bounds && next.right > 0 && next.bottom > 0 {
            preview.SetRect(&next).map_err(|_| WINDOW)?;
            bounds = next;
        }
        if last.elapsed() >= Duration::from_millis(250) {
            let child = wm::GetWindow(host.0, wm::GW_CHILD);
            if !child.is_null() && wm::IsWindowVisible(child) != 0 {
                let mut out = std::io::stdout().lock();
                if out.write_all(b"+").and_then(|_| out.flush()).is_err() {
                    break;
                }
                last = Instant::now();
            }
        }
        wm::MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 50, wm::QS_ALLINPUT);
    }
    Ok(())
}
fn connected() -> bool {
    pipe_open(&std::io::stdin()).is_some()
}
fn request() -> std::io::Result<(PathBuf, usize, u32)> {
    let mut input = std::io::stdin().lock();
    let mut header = [0; 16];
    input.read_exact(&mut header)?;
    let window = u64::from_le_bytes(header[..8].try_into().unwrap()) as usize;
    let pid = u32::from_le_bytes(header[8..12].try_into().unwrap());
    let len = u32::from_le_bytes(header[12..].try_into().unwrap()) as usize;
    if len == 0 || len > 32767 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut buf = vec![0; len * 2];
    input.read_exact(&mut buf)?;
    let words = buf
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    if words.contains(&0) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok((OsString::from_wide(&words).into(), window, pid))
}
pub(super) fn main() -> i32 {
    let Ok((path, h, pid)) = request() else {
        return MISSING;
    };
    unsafe {
        if OleInitialize(None).is_err() {
            return ACTIVATE;
        }
        let result = render(&path, h, pid);
        OleUninitialize();
        result.err().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn checks_zone_size_and_existence_before_opening_office() {
        // Temporary Internet Files and some system temp folders can be
        // assigned to the Internet zone even without a zone stream.
        let path = std::env::current_dir()
            .unwrap()
            .join(format!("Rivet α {}.docx", std::process::id()));
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let file = fs::File::create_new(&path).unwrap();
        file.set_len(64 * 1024 * 1024 + 1).unwrap();
        unsafe {
            OleInitialize(None).unwrap();
            assert_eq!(eligible(&path), Err(LARGE));
            file.set_len(10).unwrap();
            drop(file);
            let local = eligible(&path);
            fs::write(stream, b"[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
            let internet = eligible(&path);
            fs::remove_file(&path).unwrap();
            let missing = eligible(&path);
            OleUninitialize();
            assert_eq!(local, Ok(()));
            assert_eq!(internet, Err(BLOCKED));
            assert_eq!(missing, Err(MISSING));
        }
    }
}
