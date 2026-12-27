// SPDX-License-Identifier: MPL-2.0
//! Dedicated child so a drag can never start on the tree's scrollbar.
use super::*;

pub(super) const WIDTH: i32 = 10;
pub(super) fn limit(width: i32, preview: i32) -> i32 {
    (width - preview - WIDTH - 230).max(100)
}

unsafe fn paint(h: H, dc: HDC, v: &View) {
    let r = rect(h);
    FillRect(dc, &r, v.bg);
    let x = r.right / 2;
    let y = r.bottom / 2;
    let dragging = GetCapture() == h;
    let px = |n: i32| (n * GetDpiForWindow(h) as i32 + 48) / 96;
    let line = CreateSolidBrush(if dragging {
        0x509fd8
    } else if v.dark {
        0x46413b
    } else {
        0xd9d6d2
    });
    FillRect(
        dc,
        &RECT {
            left: x,
            top: 0,
            right: x + px(1),
            bottom: r.bottom,
        },
        line,
    );
    DeleteObject(line);
    let grip = CreateSolidBrush(if dragging {
        0x60b9ef
    } else if v.dark {
        0xb4aaa1
    } else {
        0x817970
    });
    FillRect(
        dc,
        &RECT {
            left: 0,
            top: y - px(19),
            right: r.right,
            bottom: y + px(19),
        },
        v.bg,
    );
    for n in -2..=2 {
        let top = y + n * px(7) - px(1);
        FillRect(
            dc,
            &RECT {
                left: x - px(2),
                top,
                right: x + px(2),
                bottom: top + px(3),
            },
            grip,
        );
    }
    DeleteObject(grip);
}

pub(super) unsafe extern "system" fn procedure(
    h: H,
    m: u32,
    w: usize,
    l: isize,
    _: usize,
    parent: usize,
) -> isize {
    let owner = parent as H;
    let v = GetWindowLongPtrW(owner, GWLP_USERDATA) as *const View;
    if v.is_null() {
        return DefSubclassProc(h, m, w, l);
    }
    let right = GetDlgCtrlID(h) as usize == PANE_DIVIDER;
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            paint(h, dc, &*v);
            EndPaint(h, &ps);
        }
        WM_PRINTCLIENT => paint(h, w as _, &*v),
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            return 1;
        }
        WM_LBUTTONDBLCLK => {
            push(owner, Event::Width(right, None));
        }
        WM_LBUTTONDOWN => {
            SetWindowLongPtrW(h, GWLP_USERDATA, point(l).0 as isize);
            SetCapture(h);
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            redraw(h);
        }
        WM_MOUSEMOVE | WM_LBUTTONUP if GetCapture() == h => {
            let mut pt = POINT {
                x: point(l).0 - GetWindowLongPtrW(h, GWLP_USERDATA) as i32,
                y: 0,
            };
            ClientToScreen(h, &mut pt);
            ScreenToClient(owner, &mut pt);
            push(owner, Event::Width(right, Some(pt.x)));
            if m == WM_LBUTTONUP {
                ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED => redraw(h),
        WM_CANCELMODE => {
            if GetCapture() == h {
                ReleaseCapture();
            }
        }
        _ => return DefSubclassProc(h, m, w, l),
    }
    0
}
