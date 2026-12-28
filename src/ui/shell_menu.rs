// SPDX-License-Identifier: MPL-2.0
//! Host the classic Windows Shell menu on the UI's OLE apartment.
use super::*;
use windows::{
    Win32::{
        Foundation as foundation,
        System::Com::CoTaskMemFree,
        UI::{Shell as shell, WindowsAndMessaging as wm},
    },
    core::{Interface, PCSTR, PCWSTR, PSTR, Result},
};

const FIRST: u32 = 1;
const LAST: u32 = 0x6fff;
const LOCAL: usize = 0x7000;

pub(super) fn anchor(list: H) -> POINT {
    let idx = send(list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as _);
    let mut r = RECT::default();
    let mut p = POINT { x: 12, y: 12 };
    if idx >= 0 && send(list, LVM_GETITEMRECT, idx as _, &mut r as *mut _ as _) != 0 {
        p.x += r.left;
        p.y = r.bottom;
    }
    unsafe {
        ClientToScreen(list, &mut p);
    }
    p
}

struct Pidl(*mut shell::Common::ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}
struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

// GetUIObjectOf needs child IDs relative to the *same* parent. Keep the
// absolute IDs alive until the Shell has consumed every borrowed child ID.
fn context(h: H, files: &[PathBuf]) -> Option<shell::IContextMenu> {
    let parent = files.first()?.parent()?;
    if files.iter().any(|p| p.parent() != Some(parent)) {
        return None;
    }
    unsafe {
        let mut ids = Vec::with_capacity(files.len());
        for file in files {
            let mut id = Pidl(null_mut());
            shell::SHParseDisplayName(PCWSTR(wide(file).as_ptr()), None, &mut id.0, 0, None)
                .ok()?;
            if id.0.is_null() {
                return None;
            }
            ids.push(id);
        }
        let folder: shell::IShellFolder = shell::SHBindToParent(ids[0].0, None).ok()?;
        let children: Vec<_> = ids
            .iter()
            .map(|id| shell::ILFindLastID(id.0).cast_const())
            .collect();
        folder
            .GetUIObjectOf(foundation::HWND(h), &children, None)
            .ok()
    }
}

// Shell extensions populate submenus on demand and may draw their own items.
// This subclass is installed only during the synchronous popup loop.
struct Handler {
    v3: Option<shell::IContextMenu3>,
    v2: Option<shell::IContextMenu2>,
}
unsafe extern "system" fn forward(
    h: H,
    m: u32,
    w: usize,
    l: isize,
    _: usize,
    data: usize,
) -> isize {
    if m == WM_INITMENUPOPUP
        || m == WM_MENUCHAR
        || (w == 0 && matches!(m, WM_DRAWITEM | WM_MEASUREITEM))
    {
        let handler = &*(data as *const Handler);
        let wp = foundation::WPARAM(w);
        let lp = foundation::LPARAM(l);
        let mut result = foundation::LRESULT(0);
        if let Some(v3) = &handler.v3 {
            if v3.HandleMenuMsg2(m, wp, lp, Some(&mut result)).is_ok() {
                return result.0;
            }
        } else if m != WM_MENUCHAR
            && handler
                .v2
                .as_ref()
                .is_some_and(|v| v.HandleMenuMsg(m, wp, lp).is_ok())
        {
            return 0;
        }
        if m == WM_DRAWITEM {
            return DefWindowProcW(h, m, w, l);
        }
    }
    DefSubclassProc(h, m, w, l)
}

fn verb(ctx: &shell::IContextMenu, offset: usize) -> String {
    let mut name = [0u8; 256];
    unsafe {
        if ctx
            .GetCommandString(
                offset,
                shell::GCS_VERBA,
                None,
                PSTR(name.as_mut_ptr()),
                name.len() as _,
            )
            .is_err()
        {
            return String::new();
        }
    }
    let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    String::from_utf8_lossy(&name[..len]).to_ascii_lowercase()
}

fn invoke(
    ctx: &shell::IContextMenu,
    h: H,
    offset: usize,
    p: POINT,
    dir: &std::path::Path,
) -> Result<()> {
    let dir = wide(dir);
    let mut mask = shell::SEE_MASK_UNICODE | shell::CMIC_MASK_PTINVOKE;
    if key(VK_SHIFT) {
        mask |= shell::CMIC_MASK_SHIFT_DOWN;
    }
    if key(VK_CONTROL) {
        mask |= shell::CMIC_MASK_CONTROL_DOWN;
    }
    let info = shell::CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<shell::CMINVOKECOMMANDINFOEX>() as _,
        fMask: mask,
        hwnd: foundation::HWND(h),
        lpVerb: PCSTR(offset as _),
        lpVerbW: PCWSTR(offset as _),
        lpDirectoryW: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL,
        ptInvoke: foundation::POINT { x: p.x, y: p.y },
        ..Default::default()
    };
    unsafe { ctx.InvokeCommand((&raw const info).cast()) }
}

pub(super) fn show(h: H, files: &[PathBuf], folder: bool, p: POINT) -> bool {
    let Some(ctx) = context(h, files) else {
        return false;
    };
    let Some(dir) = files[0].parent() else {
        return false;
    };
    unsafe {
        let menu = Popup(CreatePopupMenu());
        let flags = shell::CMF_CANRENAME
            | if key(VK_SHIFT) {
                shell::CMF_EXTENDEDVERBS
            } else {
                0
            };
        if menu.0.is_null()
            || ctx
                .QueryContextMenu(wm::HMENU(menu.0), 0, FIRST, LAST, flags)
                .is_err()
            || GetMenuItemCount(menu.0) <= 0
        {
            return false;
        }
        AppendMenuW(menu.0, MF_SEPARATOR, 0, null());
        if folder {
            AppendMenuW(
                menu.0,
                MF_STRING,
                LOCAL + NEWTAB,
                w!("Open in new Rivet tab"),
            );
        }
        if files.len() > 1 {
            AppendMenuW(
                menu.0,
                MF_STRING,
                LOCAL + RENAME,
                w!("Rename selection in Rivet…\tF2"),
            );
        }
        AppendMenuW(
            menu.0,
            MF_STRING,
            LOCAL + PATH,
            w!("Copy path\tCtrl+Shift+C"),
        );
        let handler = Handler {
            v3: ctx.cast().ok(),
            v2: ctx.cast().ok(),
        };
        if SetWindowSubclass(h, Some(forward), 1, ptr(&handler) as _) == 0 {
            return false;
        }
        let id = TrackPopupMenu(
            menu.0,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            h,
            null(),
        ) as u32;
        RemoveWindowSubclass(h, Some(forward), 1);
        if (FIRST..=LAST).contains(&id) {
            let offset = (id - FIRST) as usize;
            match verb(&ctx, offset).as_str() {
                "open" if folder => push(h, Event::Cmd(OPEN)),
                "rename" => push(h, Event::Cmd(RENAME)),
                "delete" => push(h, Event::Cmd(DELETE)),
                _ => match crate::office::pause() {
                    Err(e) => error(h, e),
                    Ok(_guard) => {
                        if let Err(e) = invoke(&ctx, h, offset, p, dir)
                            && e.code() != windows::Win32::Foundation::ERROR_CANCELLED.to_hresult()
                        {
                            error(h, e);
                        }
                    }
                },
            }
        } else if let Some(cmd @ (NEWTAB | RENAME | PATH)) = (id as usize).checked_sub(LOCAL) {
            push(h, Event::Cmd(cmd));
        }
        true
    }
}
