// SPDX-License-Identifier: MPL-2.0
//! Keep one owner-data ListView and its selection across every layout.
use super::*;
use FileView::*;
pub(super) const VIEW: usize = 33;
pub(super) const DETAILS_PANE: usize = 68;
pub(super) const FIRST_VIEW: usize = 100;
pub(super) const MODES: [(FileView, &str); 8] = [
    (ExtraLarge, "Extra large icons"),
    (Large, "Large icons"),
    (Medium, "Medium-sized icons"),
    (Small, "Small icons"),
    (List, "List"),
    (Details, "Details"),
    (Tiles, "Tiles"),
    (Content, "Content"),
];

impl FileView {
    fn native(self) -> u32 {
        match self {
            Details => LV_VIEW_DETAILS,
            List => LV_VIEW_LIST,
            Small => LV_VIEW_SMALLICON,
            _ => LV_VIEW_ICON,
        }
    }
    pub(super) fn grid(self) -> bool {
        self.native() == LV_VIEW_ICON
    }
    fn index(self) -> usize {
        MODES.iter().position(|m| m.0 == self).unwrap()
    }
}

impl App {
    pub(super) fn view_menu(&self) {
        unsafe {
            let menu = CreatePopupMenu();
            for (i, (_, label)) in MODES.iter().enumerate() {
                AppendMenuW(menu, MF_STRING, FIRST_VIEW + i, wide(label).as_ptr());
            }
            CheckMenuRadioItem(menu, 0, 7, self.view.mode.index() as _, MF_BYPOSITION);
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            for (id, name, check) in [
                (
                    DETAILS_PANE,
                    "Details pane\tAlt+Shift+P",
                    self.layout.preview && !self.layout.show_content,
                ),
                (
                    PANE,
                    "Preview pane\tAlt+P",
                    self.layout.preview && self.layout.show_content,
                ),
            ] {
                AppendMenuW(
                    menu,
                    if check { MF_CHECKED } else { 0 },
                    id,
                    wide(name).as_ptr(),
                );
            }
            let show = CreatePopupMenu();
            AppendMenuW(
                show,
                if self.cfg.preferences.quick {
                    MF_CHECKED
                } else {
                    0
                },
                TOGGLE,
                w!("Quick Launch"),
            );
            AppendMenuW(show, MF_SEPARATOR, 0, null());
            for (i, title) in TITLES.iter().enumerate().skip(1) {
                AppendMenuW(
                    show,
                    if self.column_width(i) > 0 {
                        MF_CHECKED
                    } else {
                        0
                    },
                    COL + i,
                    wide(format!("Details • {title}")).as_ptr(),
                );
            }
            AppendMenuW(menu, MF_POPUP, show as _, w!("Show"));
            let mut r = RECT::default();
            GetWindowRect(self.c[VIEW], &mut r);
            let id = TrackPopupMenu(
                menu,
                TPM_RIGHTALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON,
                r.right,
                r.bottom,
                0,
                self.h,
                null(),
            );
            DestroyMenu(menu);
            if id > 0 {
                push(self.h, Event::Cmd(id as _))
            }
        }
    }
    pub(super) fn zoom(&mut self, delta: i32) {
        self.wheel += delta;
        let steps = self.wheel / 120;
        self.wheel %= 120;
        let next = (self.view.mode.index() as i32 - steps).clamp(0, 7) as usize;
        if self.view.mode != MODES[next].0 {
            self.change_view(MODES[next].0);
        }
    }
    pub(super) fn column_width(&self, i: usize) -> i32 {
        if self.view.mode == Details {
            send(self.c[LIST], LVM_GETCOLUMNWIDTH, i, 0) as i32
        } else {
            self.layout.column_px[i]
        }
    }
    pub(super) fn change_view(&mut self, mode: FileView) {
        let l = self.c[LIST];
        if self.view.mode == Details {
            for i in 0..6 {
                self.layout.column_px[i] = self.column_width(i);
                self.layout.columns[i] = self.dip(self.layout.column_px[i]);
            }
        }
        let anchor = send(l, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as _);
        send(l, WM_SETREDRAW, 0, 0);
        self.layout.view = mode;
        self.view.mode = mode;
        send(l, LVM_SETVIEW, mode.native() as _, 0);
        if mode == Details {
            for (i, v) in self.layout.column_px.iter().enumerate() {
                send(l, LVM_SETCOLUMNWIDTH, i, *v as _);
            }
        }
        self.view.grid.set((0, 0));
        self.grid_size();
        send(l, WM_SETREDRAW, 1, 0);
        if anchor >= 0 {
            send(l, LVM_ENSUREVISIBLE, anchor as _, 0);
        }
        redraw(l);
    }

    pub(super) fn grid_size(&self) {
        let mode = self.view.mode;
        let l = self.c[LIST];
        if mode == List {
            send(l, LVM_SETCOLUMNWIDTH, 0, self.px(224) as _);
        }
        if !mode.grid() {
            return;
        }
        let line = self.px((self.cfg.preferences.list.points as i32 * 17 / 10 + 5).max(18));
        let space = (rect(l).right - self.px(20)).max(self.px(80));
        let (w, h) = match mode {
            Tiles => (self.px(272).min(space), self.px(64).max(3 * line)),
            Content => (space, self.px(80).max(3 * line + self.px(10))),
            _ => {
                let size = self.px(match mode {
                    ExtraLarge => 144,
                    Large => 88,
                    _ => 48,
                });
                (
                    (size + self.px(28)).max(self.px(110)).min(space),
                    size + 2 * line + self.px(14),
                )
            }
        };
        if self.view.grid.replace((w, h)) == (w, h) {
            return;
        }
        // A single transparent slot provides hit testing and selection bounds.
        // Icons and text are drawn for visible items only. Native tile mode
        // doesn't support owner data.
        unsafe {
            let images = ImageList_Create(
                (w - self.px(8)).max(1),
                (h - self.px(8)).max(1),
                ILC_COLOR32,
                1,
                1,
            );
            if images != 0 {
                ImageList_SetImageCount(images, 1);
                let old = send(l, LVM_SETIMAGELIST, LVSIL_NORMAL as _, images);
                if old != 0 {
                    ImageList_Destroy(old);
                }
            }
        }
        send(l, LVM_SETICONSPACING, 0, (w | (h << 16)) as _);
        send(l, LVM_ARRANGE, LVA_DEFAULT as _, 0);
    }
}

pub(super) unsafe fn draw(v: &View, d: &NMCUSTOMDRAW) -> isize {
    if !v.mode.grid() {
        return crate::icons::draw(&v.icons, &v.rows, v.dark, d, v.mode == Details);
    }
    if d.dwDrawStage == CDDS_PREPAINT {
        return CDRF_NOTIFYITEMDRAW as _;
    }
    if d.dwDrawStage != CDDS_ITEMPREPAINT {
        return 0;
    }
    let Some(row) = v.rows.get(d.dwItemSpec) else {
        return 0;
    };
    let list = d.hdr.hwndFrom;
    let dc = d.hdc;
    let px = |x: i32| (x * GetDpiForWindow(list) as i32 + 48) / 96;
    let mut r = RECT {
        left: LVIR_ICON as _,
        ..Default::default()
    };
    if send(list, LVM_GETITEMRECT, d.dwItemSpec, &mut r as *mut _ as _) == 0 {
        return 0;
    }
    let (w, h) = v.grid.get();
    let mid = (r.left + r.right) / 2;
    r.left = mid - w / 2 + px(2);
    r.right = r.left + w - px(4);
    r.top -= px(1);
    r.bottom = r.top + h - px(4);
    let save = SaveDC(dc);
    IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
    let state = send(
        list,
        LVM_GETITEMSTATE,
        d.dwItemSpec,
        (LVIS_SELECTED | LVIS_FOCUSED) as _,
    ) as u32;
    if state & LVIS_SELECTED != 0 || d.uItemState & CDIS_HOT != 0 {
        let b = CreateSolidBrush(match (v.dark, state & LVIS_SELECTED != 0) {
            (true, true) => 0x614631,
            (true, false) => 0x403934,
            (false, true) => 0xffe5cc,
            _ => 0xfbf5ed,
        });
        FillRect(dc, &r, b);
        DeleteObject(b);
    }
    if state & LVIS_FOCUSED != 0 && GetFocus() == list {
        DrawFocusRect(dc, &r);
    }
    let horizontal = matches!(v.mode, Tiles | Content);
    let size = px(match v.mode {
        ExtraLarge => 144,
        Large => 88,
        Content => 56,
        _ => 48,
    })
    .min(r.right - r.left - px(8));
    let x = if horizontal {
        r.left + px(6)
    } else {
        mid - size / 2
    };
    let y = if horizontal {
        (r.top + r.bottom - size) / 2
    } else {
        r.top + px(3)
    };
    v.icons.draw_large(
        dc,
        row,
        RECT {
            left: x,
            top: y,
            right: x + size,
            bottom: y + size,
        },
    );
    SelectObject(dc, send(list, WM_GETFONT, 0, 0) as _);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, if v.dark { 0xf5f3ef } else { 0x282420 });
    let flags = DT_NOPREFIX | DT_END_ELLIPSIS;
    if horizontal {
        let mut tm = TEXTMETRICW::default();
        GetTextMetricsW(dc, &mut tm);
        let line = tm.tmHeight + px(2);
        let top = (r.top + r.bottom - 3 * line) / 2;
        let extra = if v.mode == Content {
            row.cell(5)
        } else {
            row.date.clone()
        };
        let mut meta = format!("{}   {}", row.kind, row.cell(1));
        if v.mode == Content {
            meta.push_str(&format!("   {}   {}", row.date, row.cloud));
        }
        for (i, s) in [row.name.as_str(), &meta, &extra].iter().enumerate() {
            if i == 1 {
                SetTextColor(dc, if v.dark { 0xc9c1bb } else { 0x685e55 });
            }
            let mut tr = RECT {
                left: x + size + px(10),
                right: r.right - px(6),
                top: top + i as i32 * line,
                bottom: r.bottom,
            };
            DrawTextW(dc, wide(s).as_mut_ptr(), -1, &mut tr, flags | DT_SINGLELINE);
        }
    } else {
        r.top = y + size + px(3);
        r.left += px(3);
        r.right -= px(3);
        DrawTextW(
            dc,
            wide(&row.name).as_mut_ptr(),
            -1,
            &mut r,
            flags | DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL,
        );
    }
    RestoreDC(dc, save);
    CDRF_SKIPDEFAULT as _
}
