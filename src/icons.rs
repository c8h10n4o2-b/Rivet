// SPDX-License-Identifier: MPL-2.0
//! The Shell only sees synthetic leaf names. Never ask a handler to open a listed item.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::{model::wide, search::Row};
use std::{
    cell::RefCell,
    collections::HashMap,
    mem::size_of,
    sync::mpsc::{self, Receiver, SyncSender},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::FileSystem::*,
    UI::{Controls::*, HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
const LIMIT: usize = 256;

struct Icon {
    key: String,
    handle: usize,
    large: usize,
    system: i32,
}
impl Drop for Icon {
    fn drop(&mut self) {
        if self.large != 0 {
            unsafe {
                DestroyIcon(self.large as _);
            }
        }
        if self.handle != 0 {
            unsafe {
                DestroyIcon(self.handle as _);
            }
        }
    }
}
fn resolve(key: String) -> Icon {
    let directory = key == "/";
    let drive = match key.as_str() {
        "/local" => Some(SIID_DRIVEFIXED),
        "/network" => Some(SIID_DRIVENET),
        "/removable" => Some(SIID_DRIVEREMOVE),
        "/optical" => Some(SIID_DRIVECD),
        _ => None,
    };
    let name = if directory || key.is_empty() {
        "Rivet".to_string()
    } else {
        format!("Rivet.{key}")
    };
    let mut fi = SHFILEINFOW::default();
    unsafe {
        if let Some(id) = drive {
            let mut info = SHSTOCKICONINFO {
                cbSize: size_of::<SHSTOCKICONINFO>() as _,
                ..Default::default()
            };
            if SHGetStockIconInfo(
                id,
                SHGSI_ICON | SHGSI_SMALLICON | SHGSI_SYSICONINDEX,
                &mut info,
            ) >= 0
            {
                fi.hIcon = info.hIcon;
                fi.iIcon = info.iSysImageIndex;
            }
        } else {
            SHGetFileInfoW(
                wide(&name).as_ptr(),
                if directory {
                    FILE_ATTRIBUTE_DIRECTORY
                } else {
                    FILE_ATTRIBUTE_NORMAL
                },
                &mut fi,
                size_of::<SHFILEINFOW>() as _,
                SHGFI_ICON | SHGFI_SMALLICON | SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
            );
        }
    }
    // Reuse the association index from the synthetic-name lookup. Only the
    // shared folder and drive slots need jumbo bitmaps. Bound file types at 48px.
    let large = unsafe {
        use windows::Win32::UI::{Controls::IImageList, Shell::SHGetImageList};
        let size = if directory || drive.is_some() {
            SHIL_JUMBO
        } else {
            SHIL_EXTRALARGE
        };
        SHGetImageList::<IImageList>(size as i32)
            .and_then(|list| list.GetIcon(fi.iIcon, ILD_TRANSPARENT))
            .map_or(0, |icon| icon.0 as usize)
    };
    Icon {
        large,
        key,
        handle: fi.hIcon as _,
        system: fi.iIcon,
    }
}
struct Entries {
    slots: HashMap<String, i32>,
    large: HashMap<i32, Icon>,
    next: i32,
    base: Option<i32>,
}
pub struct Types {
    pub clouds: crate::art::Images,
    tx: SyncSender<String>,
    rx: Receiver<Icon>,
    data: RefCell<Entries>,
}
impl Default for Types {
    fn default() -> Self {
        let (request, requests) = mpsc::sync_channel::<String>(64);
        let (send, rx) = mpsc::channel();
        std::thread::spawn(move || {
            use windows::Win32::System::Com::*;
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            for key in [String::new(), "/".into()].into_iter().chain(requests) {
                if send.send(resolve(key)).is_err() {
                    break;
                }
            }
            if init {
                unsafe { CoUninitialize() }
            }
        });
        Self {
            clouds: Default::default(),
            tx: request,
            rx,
            data: RefCell::new(Entries {
                slots: HashMap::new(),
                large: HashMap::new(),
                next: 2,
                base: None,
            }),
        }
    }
}
impl Types {
    pub fn lookup(&self, row: &Row) -> i32 {
        let key = if row.dir {
            if !crate::model::drive_root(&row.path) {
                return 1;
            }
            match row.kind.as_str() {
                "Network drive" => "/network",
                "Removable drive" => "/removable",
                "Optical drive" => "/optical",
                _ => "/local",
            }
        } else {
            let key = row.kind.as_str();
            if row.path.extension().is_none()
                || key.len() > 48
                || key.contains(['\\', '/', ':', '*', '?'])
            {
                return 0;
            }
            key
        };
        let mut data = self.data.borrow_mut();
        if let Some(&slot) = data.slots.get(key) {
            return slot.max(0);
        }
        if self.tx.try_send(key.to_owned()).is_ok() {
            data.slots.insert(key.to_owned(), -1);
        }
        0
    }
    pub fn drain(&self, list: HWND) -> bool {
        unsafe {
            let images = SendMessageW(list, LVM_GETIMAGELIST, LVSIL_SMALL as _, 0) as HIMAGELIST;
            let mut changed = false;
            for icon in self.rx.try_iter().take(32) {
                let mut d = self.data.borrow_mut();
                let slot = if icon.key.is_empty() {
                    d.base = Some(icon.system);
                    0
                } else if icon.key == "/" {
                    1
                } else {
                    let n = d.next;
                    d.next = if n >= LIMIT as i32 + 1 { 2 } else { n + 1 };
                    d.slots.retain(|_, v| v.abs() != n);
                    d.large.remove(&n);
                    let fallback = icon.handle == 0 || Some(icon.system) == d.base;
                    d.slots
                        .insert(icon.key.clone(), if fallback { -n } else { n });
                    if fallback {
                        changed = true;
                        continue;
                    }
                    n
                };
                drop(d);
                if icon.handle != 0 {
                    ImageList_ReplaceIcon(images, slot, icon.handle as _);
                }
                self.data.borrow_mut().large.insert(slot, icon);
                changed = true;
            }
            changed
        }
    }
    pub fn attach(&mut self, list: HWND, px: i32) {
        self.clouds = crate::art::Images::clouds((px * 22 + 8) / 16);
        unsafe {
            let images = ImageList_Create(px, px, ILC_COLOR32 | ILC_MASK, (LIMIT + 2) as _, 8);
            if images != 0 {
                ImageList_SetImageCount(images, (LIMIT + 2) as _);
                let prev = SendMessageW(list, LVM_SETIMAGELIST, LVSIL_SMALL as _, images as _);
                if prev != 0 {
                    ImageList_Destroy(prev);
                }
            }
        }
    }
    pub unsafe fn draw_large(&self, dc: HDC, row: &Row, r: RECT) {
        let slot = self.lookup(row);
        let d = self.data.borrow();
        if let Some(icon) = d.large.get(&slot) {
            let handle = if icon.large != 0 {
                icon.large
            } else {
                icon.handle
            };
            if handle != 0 {
                DrawIconEx(
                    dc,
                    r.left,
                    r.top,
                    handle as _,
                    r.right - r.left,
                    r.bottom - r.top,
                    0,
                    std::ptr::null_mut(),
                    DI_NORMAL,
                );
            }
        }
        if self.fallback(row) {
            badge(dc, r, &row.kind);
        }
    }
    pub fn fallback(&self, row: &Row) -> bool {
        !row.dir
            && self
                .data
                .borrow()
                .slots
                .get(&row.kind)
                .is_some_and(|v| *v <= -2)
    }
}
pub unsafe fn badge(dc: HDC, mut r: RECT, kind: &str) {
    let (letter, color) = match kind {
        "XLS" | "XLSX" | "XLSM" | "CSV" | "ODS" => ("X", 0x437c19),
        "DOC" | "DOCX" | "DOCM" | "RTF" | "ODT" => ("W", 0xad5321),
        "PPT" | "PPTX" | "PPTM" | "ODP" => ("P", 0x244bc0),
        "PDF" => ("A", 0x3433cf),
        "PNG" | "JPG" | "JPEG" | "WEBP" | "BMP" | "GIF" | "TIF" | "TIFF" => ("▧", 0x9b4686),
        "TXT" | "MD" | "LOG" => ("T", 0x86624e),
        "ZIP" | "RAR" | "7Z" => ("Z", 0x276aae),
        "URL" | "HTM" | "HTML" => ("@", 0xab6c08),
        _ => return,
    };
    let s = SaveDC(dc);
    let size = (r.right - r.left).min(r.bottom - r.top);
    r.top += (r.bottom - r.top - size) / 2;
    r.bottom = r.top + size;
    r.right = r.left + size;
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
    SetTextColor(dc, 0xffffff);
    SetBkMode(dc, TRANSPARENT as _);
    let font = CreateFontW(
        -size * 3 / 4,
        0,
        0,
        0,
        700,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        CLEARTYPE_QUALITY as _,
        0,
        windows_sys::core::w!("Segoe UI"),
    );
    SelectObject(dc, font);
    DrawTextW(
        dc,
        wide(letter).as_mut_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    RestoreDC(dc, s);
    DeleteObject(font);
}
unsafe fn availability(
    clouds: &crate::art::Images,
    dc: HDC,
    r: RECT,
    status: &str,
    dark: bool,
    dpi: i32,
) {
    if status == "Online only" {
        clouds.draw_cloud(dc, r, dark);
        return;
    }
    if status.is_empty() || r.right - r.left < 10 {
        return;
    }
    let saved = SaveDC(dc);
    IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
    let x = (r.left + r.right) / 2;
    let y = (r.top + r.bottom) / 2;
    let unit = |n: i32| (n * dpi + 48) / 96;
    let radius = unit(7).min((r.bottom - r.top) / 2 - 1).max(4);
    let pinned = status == "Pinned";
    let color = if dark && !pinned { 0x89d575 } else { 0x398424 };
    let pen = CreatePen(PS_SOLID, unit(1).max(1), color);
    let brush = CreateSolidBrush(color);
    SelectObject(dc, pen);
    SelectObject(
        dc,
        if pinned {
            brush
        } else {
            GetStockObject(HOLLOW_BRUSH)
        },
    );
    {
        Ellipse(dc, x - radius, y - radius, x + radius + 1, y + radius + 1);
        let tick = CreatePen(PS_SOLID, unit(2), if pinned { 0xffffff } else { color });
        SelectObject(dc, tick);
        MoveToEx(dc, x - radius / 2, y, std::ptr::null_mut());
        LineTo(dc, x - radius / 8, y + radius / 3);
        LineTo(dc, x + radius / 2, y - radius / 3);
        SelectObject(dc, pen);
        DeleteObject(tick);
    }
    RestoreDC(dc, saved);
    DeleteObject(pen);
    DeleteObject(brush);
}
pub unsafe fn draw(
    view: &Types,
    rows: &[std::sync::Arc<Row>],
    dark: bool,
    d: &NMCUSTOMDRAW,
    details: bool,
) -> isize {
    match d.dwDrawStage {
        CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW as _,
        CDDS_ITEMPREPAINT => CDRF_NOTIFYPOSTPAINT as _,
        CDDS_ITEMPOSTPAINT => {
            let list = d.hdr.hwndFrom;
            let i = d.dwItemSpec;
            if let Some(row) = rows.get(i) {
                if details && !row.cloud.is_empty() {
                    let mut r = RECT {
                        top: 4,
                        ..Default::default()
                    };
                    if SendMessageW(list, LVM_GETSUBITEMRECT, i, &mut r as *mut _ as _) != 0 {
                        availability(
                            &view.clouds,
                            d.hdc,
                            r,
                            row.cloud,
                            dark,
                            GetDpiForWindow(list) as _,
                        )
                    }
                }
                if view.fallback(row) {
                    let mut r = RECT {
                        left: LVIR_ICON as _,
                        ..Default::default()
                    };
                    if SendMessageW(list, LVM_GETITEMRECT, i, &mut r as *mut _ as _) != 0 {
                        badge(d.hdc, r, &row.kind)
                    }
                }
            }
            0
        }
        _ => 0,
    }
}
