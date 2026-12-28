// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::integration::{Options, Shell};
use crate::preview_types::{GROUPS, OFFICE, heading, item};
use windows_sys::Win32::UI::Controls::Dialogs::*;

unsafe fn checked(h: H, id: i32) -> bool {
    send(GetDlgItem(h, id), BM_GETCHECK, 0, 0) == 1
}

unsafe fn update_groups(h: H) {
    let mut total = 0;
    let mut enabled = 0;
    for (group, types) in GROUPS.iter().enumerate() {
        let count = (0..types.len())
            .filter(|&i| checked(h, item(group, i)))
            .count();
        total += types.len();
        enabled += count;
        // BS_3STATE headings reflect the child boxes. A click on a mixed
        // group selects every member. Clicking a full group clears it.
        let state = if count == 0 {
            0
        } else if count == types.len() {
            1
        } else {
            2
        };
        send(GetDlgItem(h, heading(group)), BM_SETCHECK, state, 0);
    }
    set(
        GetDlgItem(h, 124),
        format!("{enabled} of {total} file types enabled"),
    );
}

unsafe fn fill_types(h: H, select: impl Fn(&str) -> bool) {
    for (group, types) in GROUPS.iter().enumerate() {
        for (i, ext) in types.iter().enumerate() {
            send(
                GetDlgItem(h, item(group, i)),
                BM_SETCHECK,
                select(ext) as _,
                0,
            );
        }
    }
    update_groups(h);
}

unsafe fn save_types(h: H, p: &mut Preferences) {
    p.preview_excluded.clear();
    for (group, types) in GROUPS.iter().enumerate() {
        for (i, &ext) in types.iter().enumerate() {
            if !checked(h, item(group, i)) {
                p.preview_excluded.push(ext.to_owned());
            }
        }
    }
    // Keep the v0.5 master switch meaningful when rolling back.
    p.office = (0..OFFICE.len()).any(|i| checked(h, item(0, i)));
}

fn logfont(f: &Font, dpi: i32) -> LOGFONTW {
    let mut lf = LOGFONTW {
        lfHeight: -(f.points * dpi + 36) / 72,
        lfWeight: f.weight,
        lfItalic: f.italic as _,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    for (a, b) in lf.lfFaceName.iter_mut().take(31).zip(f.name.encode_utf16()) {
        *a = b
    }
    lf
}
unsafe fn choose(h: H, f: &mut Font) {
    let mut lf = logfont(f, GetDpiForWindow(h) as _);
    let mut cf = CHOOSEFONTW {
        lStructSize: size_of::<CHOOSEFONTW>() as _,
        hwndOwner: h,
        lpLogFont: &mut lf,
        nSizeMin: 8,
        nSizeMax: 24,
        Flags: CF_SCREENFONTS
            | CF_FORCEFONTEXIST
            | CF_NOVERTFONTS
            | CF_INITTOLOGFONTSTRUCT
            | CF_LIMITSIZE,
        ..Default::default()
    };
    if ChooseFontW(&mut cf) != 0 {
        *f = Font {
            name: os(&lf.lfFaceName).to_string_lossy().into_owned(),
            points: ((cf.iPointSize + 5) / 10).clamp(8, 24),
            weight: lf.lfWeight,
            italic: lf.lfItalic != 0,
        }
    }
}
unsafe fn labels(h: H, p: &Preferences) {
    for (id, f) in [(110, &p.interface), (112, &p.list)] {
        let mut name = f.name.chars().take(23).collect::<String>();
        if f.name.chars().count() > 23 {
            name.push('…')
        }
        set(
            GetDlgItem(h, id),
            format!(
                "{name}  ·  {} pt{}{}",
                f.points,
                if f.weight >= 600 { " B" } else { "" },
                if f.italic { " I" } else { "" }
            ),
        )
    }
}
unsafe fn load(h: H, p: &Preferences) {
    labels(h, p);
    send(
        GetDlgItem(h, 114),
        CB_SETCURSEL,
        SIZES.iter().position(|&v| v == p.size).unwrap_or(0),
        0,
    );
    send(GetDlgItem(h, 115), BM_SETCHECK, p.quick as _, 0);
    send(GetDlgItem(h, 127), BM_SETCHECK, p.updates as _, 0);
    fill_types(h, |ext| p.previews(ext));
}
struct DialogState {
    draft: Preferences,
    shell: Option<(Shell, Options)>,
    mode: u8,
    dark: bool,
}

pub(super) unsafe fn appearance(h: H, mode: u8) -> bool {
    let dark = theme::apply(h, mode);
    let combo = GetDlgItem(h, 114);
    let mut child = GetWindow(h, GW_CHILD);
    while !child.is_null() {
        if !dark {
            SetWindowTheme(child, null(), null());
        } else if matches!(GetDlgCtrlID(child), -1 | 130)
            && GetWindowLongW(child, GWL_STYLE) & BS_TYPEMASK == BS_GROUPBOX
        {
            // The themed group box ignores WM_CTLCOLORSTATIC for its caption.
            SetWindowTheme(child, w!(""), w!(""));
        } else if child == combo {
            SetWindowTheme(child, w!("DarkMode_CFD"), null());
        } else {
            theme::control(child, true);
        }
        child = GetWindow(child, GW_HWNDNEXT);
    }
    let mut info = COMBOBOXINFO {
        cbSize: size_of::<COMBOBOXINFO>() as _,
        ..Default::default()
    };
    if !combo.is_null() && GetComboBoxInfo(combo, &mut info) != 0 && !info.hwndList.is_null() {
        theme::control(info.hwndList, dark);
    }
    RedrawWindow(
        h,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
    dark
}

pub(super) unsafe fn dark_brush(dc: HDC, field: bool) -> isize {
    let bg = if field { 0x282421 } else { 0x211e1c };
    SetTextColor(dc, 0xf5f3ef);
    SetBkColor(dc, bg);
    SetDCBrushColor(dc, bg);
    GetStockObject(DC_BRUSH) as _
}

unsafe extern "system" fn dialog(h: H, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l);
        let state = l as *mut DialogState;
        (*state).dark = appearance(h, (*state).mode);
        for n in SIZES {
            send(
                GetDlgItem(h, 114),
                CB_ADDSTRING,
                0,
                wide(format!("{n} px")).as_ptr() as _,
            );
        }
        load(h, &(*state).draft);
        if let Some((_, options)) = &(*state).shell {
            send(GetDlgItem(h, 128), BM_SETCHECK, options.folders as _, 0);
            send(GetDlgItem(h, 129), BM_SETCHECK, options.win_e as _, 0);
        } else {
            set(
                GetDlgItem(h, 130),
                "Windows integration (requires installation)",
            );
            EnableWindow(GetDlgItem(h, 128), 0);
            EnableWindow(GetDlgItem(h, 129), 0);
        }
        return 1;
    }
    if m == WM_CLOSE {
        EndDialog(h, 0);
        return 1;
    }
    let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut DialogState;
    if state.is_null() {
        return 0;
    }
    match m {
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            (*state).dark = appearance(h, (*state).mode);
            return 0;
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX
        | WM_CTLCOLOREDIT
            if (*state).dark =>
        {
            return dark_brush(w as HDC, matches!(m, WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT));
        }
        WM_COMMAND => (),
        _ => return 0,
    }
    let p = &raw mut (*state).draft;
    match (w & 65535) as i32 {
        IDOK => {
            if let Some((shell, original)) = &(*state).shell {
                let folders = checked(h, 128);
                let win_e = checked(h, 129);
                let changes = (
                    (folders != original.folders).then_some(folders),
                    (win_e != original.win_e).then_some(win_e),
                );
                if changes != (None, None)
                    && let Err(e) = shell.apply(changes.0, changes.1)
                {
                    error(h, format!("Could not change Windows integration.\n\n{e}"));
                    return 1;
                }
            }
            let idx = send(GetDlgItem(h, 114), CB_GETCURSEL, 0, 0) as usize;
            (*p).size = *SIZES.get(idx).unwrap_or(&16);
            save_types(h, &mut *p);
            (*p).updates = checked(h, 127);
            (*p).quick = send(GetDlgItem(h, 115), BM_GETCHECK, 0, 0) != 0;
            EndDialog(h, 1);
        }
        IDCANCEL => {
            EndDialog(h, 0);
        }
        111 | 113 => {
            if w & 65535 == 111 {
                choose(h, &mut (*p).interface)
            } else {
                choose(h, &mut (*p).list)
            }
            labels(h, &*p)
        }
        id @ (117..=120 | 125..=126) => {
            let Some(group) = (0..GROUPS.len()).find(|&g| heading(g) == id) else {
                return 0;
            };
            let state = !checked(h, id);
            for i in 0..GROUPS[group].len() {
                send(GetDlgItem(h, item(group, i)), BM_SETCHECK, state as _, 0);
            }
            update_groups(h);
        }
        121 => fill_types(h, |_| true),
        122 => fill_types(h, |_| false),
        123 => fill_types(h, |ext| !OFFICE.contains(&ext)),
        300..=599 => update_groups(h),
        116 => {
            *p = Preferences::default();
            load(h, &*p);
            for id in [128, 129] {
                send(GetDlgItem(h, id), BM_SETCHECK, 0, 0);
            }
        }
        _ => return 0,
    }
    1
}
impl App {
    pub(super) fn preferences(&mut self) {
        unsafe {
            let mut state = DialogState {
                draft: self.cfg.preferences.clone(),
                shell: Shell::installed().and_then(|s| s.options().ok().map(|o| (s, o))),
                mode: self.cfg.theme,
                dark: false,
            };
            let result = DialogBoxParamW(
                GetModuleHandleW(null()),
                201 as _,
                self.h,
                Some(dialog),
                &mut state as *mut _ as _,
            );
            if result < 0 {
                error(self.h, std::io::Error::last_os_error());
            }
            if result == 1 {
                self.cfg.preferences = state.draft;
                self.set_font();
                self.tabs();
                self.arrange();
                self.colors();
                self.status();
                self.save(false);
            }
        }
    }
    pub(super) fn set_font(&mut self) {
        unsafe {
            let p = &self.cfg.preferences;
            self.view.size = p.size;
            let old = [self.font, self.list_font, self.view.symbols];
            self.font = CreateFontIndirectW(&logfont(&p.interface, self.dpi));
            self.list_font = CreateFontIndirectW(&logfont(&p.list, self.dpi));
            self.view.symbols = CreateFontW(
                -self.px(p.size),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                w!("Segoe MDL2 Assets"),
            );
            for (i, h) in self.c.iter().enumerate().filter(|(_, h)| !h.is_null()) {
                send(
                    *h,
                    WM_SETFONT,
                    if i == LIST { self.list_font } else { self.font } as _,
                    1,
                );
            }
            let header = send(self.c[LIST], LVM_GETHEADER, 0, 0) as H;
            send(header, WM_SETFONT, self.list_font as _, 1);
            for h in &self.quick {
                send(*h, WM_SETFONT, self.font as _, 1);
            }
            let measure = |font| {
                let dc = GetDC(self.h);
                let prev = SelectObject(dc, font);
                let mut tm = TEXTMETRICW::default();
                GetTextMetricsW(dc, &mut tm);
                SelectObject(dc, prev);
                ReleaseDC(self.h, dc);
                self.dip(tm.tmHeight) + 2
            };
            self.line = measure(self.font).max(18);
            send(
                self.c[TREE],
                TVM_SETITEMHEIGHT,
                self.px(self.line + 3) as _,
                0,
            );
            for f in old {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}
