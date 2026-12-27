// SPDX-License-Identifier: MPL-2.0
//! The executable can be copied on its own, so it carries both notices.
use super::*;

const LICENCE: &str = include_str!("../../LICENSE");
const NOTICES: &str = include_str!("../../THIRD-PARTY-NOTICES.txt");

struct Appearance {
    mode: u8,
    dark: bool,
}

pub(super) fn show(owner: H, mode: u8) {
    let mut state = Appearance { mode, dark: false };
    unsafe {
        if DialogBoxParamW(
            GetModuleHandleW(null()),
            203 as _,
            owner,
            Some(dialog),
            &raw mut state as isize,
        ) < 0
        {
            error(owner, std::io::Error::last_os_error());
        }
    }
}

unsafe fn display(h: H, text: &str) {
    let edit = GetDlgItem(h, 222);
    set(edit, text.replace("\r\n", "\n").replace('\n', "\r\n"));
    send(edit, EM_SETSEL, 0, 0);
    send(edit, EM_SCROLLCARET, 0, 0);
}

unsafe extern "system" fn dialog(h: H, m: u32, w: usize, l: isize) -> isize {
    let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Appearance;
    match m {
        WM_INITDIALOG => {
            SetWindowLongPtrW(h, GWLP_USERDATA, l);
            set(
                GetDlgItem(h, 220),
                concat!(
                    "Rivet ",
                    env!("CARGO_PKG_VERSION"),
                    "    © 2026 Project Rivet"
                ),
            );
            set(
                GetDlgItem(h, 221),
                concat!(
                    env!("CARGO_PKG_REPOSITORY"),
                    "/tree/v",
                    env!("CARGO_PKG_VERSION")
                ),
            );
            display(h, LICENCE);
            let initial = l as *mut Appearance;
            (*initial).dark = preferences::appearance(h, (*initial).mode);
            SetFocus(GetDlgItem(h, IDCANCEL));
            return 0;
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE if !state.is_null() => {
            (*state).dark = preferences::appearance(h, (*state).mode);
            return 0;
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT
            if !state.is_null() && (*state).dark =>
        {
            return preferences::dark_brush(w as _, matches!(GetDlgCtrlID(l as H), 221 | 222));
        }
        WM_COMMAND => match (w & 65535) as i32 {
            IDOK | IDCANCEL => {
                EndDialog(h, 0);
            }
            223 => display(h, LICENCE),
            224 => display(h, NOTICES),
            _ => return 0,
        },
        WM_CLOSE => {
            EndDialog(h, 0);
        }
        _ => return 0,
    }
    1
}
