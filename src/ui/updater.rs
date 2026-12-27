//! The main message pump owns one check across all windows. Only an explicit
//! command opens the modal review, which polls the same worker while open.
use super::*;
use crate::updates::{self, INSTALLED, Outcome};
use std::sync::mpsc::TryRecvError;

pub(super) struct Checker {
    primary: bool,
    next: Instant,
    pending: Option<Receiver<Outcome>>,
    result: Outcome,
    changed: bool,
}
impl Checker {
    pub(super) fn new(primary: bool) -> Self {
        Self {
            primary,
            next: Instant::now() + Duration::from_secs(if cfg!(test) { 0 } else { 12 }),
            pending: None,
            result: Ok(None),
            changed: false,
        }
    }
    fn start(&mut self) {
        if self.pending.is_some() {
            return;
        }
        self.next = Instant::now() + Duration::from_secs(24 * 3600);
        let (tx, rx) = channel();
        self.pending = Some(rx);
        let _ = std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let _ = tx.send(fetch());
            });
    }
    fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        self.result = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                Err("The update check was interrupted. Please try again.")
            }
        };
        self.pending = None;
        self.changed = true;
        true
    }
    pub(super) unsafe fn tick(&mut self, apps: &mut [App]) {
        if self.primary && apps[0].cfg.preferences.updates && Instant::now() >= self.next {
            self.start();
        }
        self.poll();
        for a in apps {
            if self.changed && !a.view.badge.is_null() {
                DestroyWindow(a.view.badge);
                a.view.badge = null_mut();
            }
            if let Ok(Some(release)) = &self.result
                && a.view.badge.is_null()
            {
                a.view.badge = badge(a.h, &release.tag);
            }
        }
        self.changed = false;
    }
    pub(super) unsafe fn review(&mut self, owner: H, mode: u8, manual: bool) {
        if manual {
            self.start();
        }
        let mut state = Dialog {
            checker: self,
            mode,
            dark: false,
            heading: null_mut(),
        };
        let r = DialogBoxParamW(
            GetModuleHandleW(null()),
            202 as _,
            owner,
            Some(dialog),
            &mut state as *mut _ as _,
        );
        if !state.heading.is_null() {
            DeleteObject(state.heading);
        }
        if r < 0 {
            error(owner, std::io::Error::last_os_error());
        }
    }
}

fn fetch() -> Outcome {
    #[cfg(test)]
    if std::env::var_os("RIVET_QA_UPDATES").is_some() {
        return updates::sample();
    }
    updates::check()
}

struct Dialog {
    checker: *mut Checker,
    mode: u8,
    dark: bool,
    heading: HFONT,
}

unsafe fn display(h: H, checker: &Checker) {
    let mut installed = format!("Installed v{INSTALLED}");
    let mut download = false;
    let busy = checker.pending.is_some();
    let (title, notes, hint) = if busy {
        (
            "Checking for updates…".into(),
            "Contacting GitHub…",
            "You can close this window while Rivet checks.",
        )
    } else {
        match &checker.result {
            Ok(Some(r)) => {
                installed.push_str(&format!("    →    Available {}", r.tag));
                download = r.download.is_some();
                (
                    format!("Rivet {} is available", r.tag),
                    r.notes.as_str(),
                    if download {
                        "Download opens in your browser. Close Rivet before replacing the executable."
                    } else {
                        "This release has no Rivet.exe download. Check the release page for details."
                    },
                )
            }
            Ok(None) => (
                "Rivet is up to date".into(),
                "You have the latest stable version or newer.",
                "",
            ),
            Err(e) => (
                "Couldn’t check for updates".into(),
                *e,
                "You can check again from the main menu.",
            ),
        }
    };
    set(GetDlgItem(h, 211), title);
    set(GetDlgItem(h, 212), installed);
    set(
        GetDlgItem(h, 213),
        if !busy && matches!(checker.result, Ok(Some(_))) {
            "What’s new"
        } else {
            "Update status"
        },
    );
    let edit = GetDlgItem(h, 214);
    set(edit, notes);
    send(edit, EM_SETSEL, 0, 0);
    set(GetDlgItem(h, 215), hint);
    EnableWindow(GetDlgItem(h, 217), download as _);
    EnableWindow(GetDlgItem(h, 216), (!busy) as _);
    set(
        GetDlgItem(h, IDCANCEL),
        if download { "Cancel" } else { "Close" },
    );
}

unsafe extern "system" fn dialog(h: H, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l);
        let state = l as *mut Dialog;
        (*state).dark = preferences::appearance(h, (*state).mode);
        let title = GetDlgItem(h, 211);
        let mut lf = LOGFONTW::default();
        if GetObjectW(
            send(title, WM_GETFONT, 0, 0) as _,
            size_of::<LOGFONTW>() as _,
            &mut lf as *mut _ as _,
        ) != 0
        {
            lf.lfWeight = 600;
            lf.lfHeight = lf.lfHeight * 4 / 3;
            (*state).heading = CreateFontIndirectW(&lf);
            send(title, WM_SETFONT, (*state).heading as _, 1);
        }
        let edit = GetDlgItem(h, 214);
        let mut inset = rect(edit);
        let pad = (GetDpiForWindow(h) as i32 * 10 + 48) / 96;
        InflateRect(&mut inset, -pad, -pad);
        send(edit, EM_SETRECT, 0, ptr(&inset));
        display(h, &*(*state).checker);
        if (*(*state).checker).pending.is_some() {
            SetTimer(h, 1, 100, None);
        }
        SetFocus(GetDlgItem(h, IDCANCEL));
        return 0;
    }
    let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
    if state.is_null() {
        return 0;
    }
    match m {
        WM_CLOSE => {
            EndDialog(h, 0);
        }
        WM_DRAWITEM if w == 210 => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let size = item.rcItem.right.min(item.rcItem.bottom);
            let icon = send(GetWindow(h, GW_OWNER), WM_GETICON, ICON_BIG as _, 0) as HICON;
            let brush = if (*state).dark {
                SetDCBrushColor(item.hDC, 0x211e1c);
                GetStockObject(DC_BRUSH)
            } else {
                GetSysColorBrush(COLOR_3DFACE)
            };
            FillRect(item.hDC, &item.rcItem, brush);
            DrawIconEx(item.hDC, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL);
        }
        WM_TIMER if w == 1 => {
            if (*(*state).checker).poll() {
                KillTimer(h, 1);
                display(h, &*(*state).checker);
            }
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            (*state).dark = preferences::appearance(h, (*state).mode);
            return 0;
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT if (*state).dark => {
            return preferences::dark_brush(w as _, l as H == GetDlgItem(h, 214));
        }
        WM_COMMAND => match (w & 65535) as i32 {
            IDCANCEL => {
                EndDialog(h, 0);
            }
            id @ (216 | 217) if w >> 16 == 0 => {
                let checker = &*(*state).checker;
                if checker.pending.is_some() {
                    return 1;
                }
                let release = checker.result.as_ref().ok().and_then(|r| r.as_ref());
                let url = if id == 216 {
                    updates::page(release)
                } else if let Some(u) = release.and_then(|r| r.download.clone()) {
                    u
                } else {
                    return 1;
                };
                if ShellExecuteW(
                    h,
                    w!("open"),
                    wide(url).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                ) as isize
                    <= 32
                {
                    error(
                        h,
                        "Couldn’t open the browser. Check your default browser settings.",
                    );
                }
            }
            _ => return 0,
        },
        _ => return 0,
    }
    1
}

// A non-activating, owned button leaves DWM in charge of the frame, snap
// layouts and system buttons. It is never topmost or a separate taskbar item.
unsafe fn badge(owner: H, tag: &str) -> H {
    let b = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        w!("BUTTON"),
        wide(format!("Update {tag}")).as_ptr(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        owner,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if !b.is_null() {
        if SetWindowSubclass(b, Some(button), 1, owner as _) == 0
            || SetLayeredWindowAttributes(b, 0xff00ff, 255, LWA_COLORKEY) == 0
        {
            DestroyWindow(b);
            return null_mut();
        }
        position(owner, b);
    }
    b
}
pub(super) unsafe fn position(owner: H, b: H) {
    if IsIconic(owner) != 0 || IsWindowVisible(owner) == 0 {
        ShowWindow(b, SW_HIDE);
        return;
    }
    let dpi = GetDpiForWindow(owner) as i32;
    let px = |v: i32| (v * dpi + 48) / 96;
    let mut frame = RECT::default();
    GetWindowRect(owner, &mut frame);
    let mut bounds = RECT::default();
    let mut origin = POINT::default();
    ClientToScreen(owner, &mut origin);
    let left = if DwmGetWindowAttribute(
        owner,
        DWMWA_CAPTION_BUTTON_BOUNDS as _,
        &mut bounds as *mut _ as _,
        size_of::<RECT>() as _,
    ) >= 0
        && bounds.left > 0
        && bounds.bottom > bounds.top
        && bounds.right <= frame.right - frame.left
    {
        frame.left + bounds.left
    } else {
        origin.x + rect(owner).right - px(3 * 46)
    };
    // Maximised frames extend above the screen. Anchor vertically to the
    // visible client edge even while DWM still reports pre-resize bounds.
    let maximised = IsZoomed(owner) != 0;
    let mid = origin.y - px(if maximised { 12 } else { 16 });
    let width = px(112);
    let height = px(if maximised { 19 } else { 22 });
    SetWindowPos(
        b,
        HWND_TOP,
        left - width - px(7),
        mid - height / 2,
        width,
        height,
        SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
    );
}

unsafe fn draw(b: H, dc: HDC, owner: H) {
    let view = GetWindowLongPtrW(owner, GWLP_USERDATA) as *const View;
    if view.is_null() {
        return;
    }
    let dark = (*view).dark;
    let mut r = rect(b);
    let dpi = GetDpiForWindow(owner) as i32;
    let px = |v: i32| (v * dpi + 48) / 96;
    let pressed = GetCapture() == b;
    let mut cursor = pos();
    ScreenToClient(b, &mut cursor);
    let hot = PtInRect(&r, cursor) != 0;
    let (bg, fg) = if pressed {
        (0x7ec9ee, 0x25211c)
    } else if dark {
        (if hot { 0x34465d } else { 0x273342 }, 0x8ed3f4)
    } else {
        (if hot { 0xb4defa } else { 0xd5edfc }, 0x154670)
    };
    let brush = GetStockObject(DC_BRUSH);
    let old = SelectObject(dc, brush);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    SetDCBrushColor(dc, 0xff00ff);
    FillRect(dc, &r, brush);
    SetDCBrushColor(dc, bg);
    RoundRect(dc, 0, 0, r.right + 1, r.bottom + 1, px(10), px(10));
    SelectObject(dc, old);
    SelectObject(dc, pen);
    SetTextColor(dc, fg);
    SetBkMode(dc, TRANSPARENT as _);
    let font = CreateFontW(
        -px(12),
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        CLEARTYPE_QUALITY as _,
        0,
        w!("Segoe UI"),
    );
    let old = SelectObject(dc, font);
    let label = wide(read(b));
    DrawTextW(
        dc,
        label.as_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}

unsafe extern "system" fn button(
    b: H,
    m: u32,
    w: usize,
    l: isize,
    _: usize,
    owner: usize,
) -> isize {
    let owner = owner as H;
    match m {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as _,
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_PRINTCLIENT => draw(b, w as _, owner),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(b, &mut ps);
            draw(b, dc, owner);
            EndPaint(b, &ps);
        }
        WM_LBUTTONDOWN => {
            if IsWindowEnabled(owner) != 0 {
                SetCapture(b);
                redraw(b);
            }
        }
        WM_MOUSEMOVE => {
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: b,
                dwHoverTime: 0,
            });
            redraw(b);
        }
        WM_MOUSELEAVE | WM_CAPTURECHANGED => redraw(b),
        BM_CLICK | WM_LBUTTONUP => {
            let (x, y) = point(l);
            let clicked =
                m == BM_CLICK || (GetCapture() == b && PtInRect(&rect(b), POINT { x, y }) != 0);
            if GetCapture() == b {
                ReleaseCapture();
            }
            if clicked && IsWindowEnabled(owner) != 0 {
                PostMessageW(owner, WM_COMMAND, REVIEW_UPDATE, 0);
            }
        }
        _ => return DefSubclassProc(b, m, w, l),
    }
    0
}

#[cfg(test)]
#[test]
#[ignore = "interactive Windows fixture for tests/updates.ps1"]
fn update_review_fixture() {
    assert!(std::env::var_os("RIVET_QA_UPDATES").is_some());
    super::run();
}
