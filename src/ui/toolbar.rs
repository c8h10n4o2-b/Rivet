// SPDX-License-Identifier: MPL-2.0
use super::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
pub(super) const QUICK: usize = 1000;
pub(super) const ADD_QUICK: usize = 30;
pub(super) const OVERFLOW: usize = 31;
pub(super) const PREFERENCES: usize = 66;
pub(super) const TOGGLE: usize = 67;
pub(super) const SYMBOLS: [(&str, &str); 14] = [
    ("Folder", "\u{e8b7}"),
    ("Home", "\u{e80f}"),
    ("Desktop", "\u{e7f4}"),
    ("Documents", "\u{e8a5}"),
    ("Download", "\u{e896}"),
    ("Pictures", "\u{e91b}"),
    ("Star", "\u{e735}"),
    ("Camera", "\u{e722}"),
    ("Music", "\u{e8d6}"),
    ("Work", "\u{e821}"),
    ("Drive", "\u{eda2}"),
    ("People", "\u{e716}"),
    ("Pin", "\u{e718}"),
    ("Code", "\u{e943}"),
];
const COLOURS: [(&str, u32); 8] = [
    ("Brass", 0x249ace),
    ("Blue", 0xdc8439),
    ("Teal", 0x989008),
    ("Green", 0x569739),
    ("Orange", 0x2776dd),
    ("Red", 0x504ade),
    ("Purple", 0xd16498),
    ("Pink", 0x9964ce),
];
fn symbol(id: usize) -> Option<&'static str> {
    Some(match id {
        BACK => "\u{e72b}",
        NEXT => "\u{e72a}",
        UP => "\u{e74a}",
        REFRESH => "\u{e72c}",
        FAV => "\u{e735}",
        ADD => "\u{e710}",
        CLOSE => "\u{e711}",
        MENU => "\u{e700}",
        ADD_QUICK => "\u{e8f4}",
        OVERFLOW => "\u{e712}",
        _ => return None,
    })
}
unsafe fn folder(dc: HDC, r: RECT, size: i32, color: u32, add: bool) {
    let x = (r.left + r.right - size) / 2;
    let y = (r.top + r.bottom - size) / 2;
    let points = [(0, 3), (6, 3), (8, 5), (16, 5), (16, 14), (0, 14)].map(|(a, b)| POINT {
        x: x + (a * size + 8) / 16,
        y: y + (b * size + 8) / 16,
    });
    let saved = SaveDC(dc);
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, (size / 16).max(1), color);
    SelectObject(
        dc,
        if add {
            GetStockObject(HOLLOW_BRUSH)
        } else {
            brush
        },
    );
    SelectObject(dc, if add { pen } else { GetStockObject(NULL_PEN) });
    Polygon(dc, points.as_ptr(), points.len() as _);
    if add {
        let cx = x + size / 2;
        let cy = y + size * 9 / 16;
        MoveToEx(dc, cx - size / 5, cy, null_mut());
        LineTo(dc, cx + size / 5 + 1, cy);
        MoveToEx(dc, cx, cy - size / 5, null_mut());
        LineTo(dc, cx, cy + size / 5 + 1);
    } else {
        let light = CreateSolidBrush(((color >> 1) & 0x7f7f7f) + 0x808080);
        FillRect(
            dc,
            &RECT {
                left: x,
                top: y + size * 6 / 16,
                right: x + size,
                bottom: y + size * 7 / 16,
            },
            light,
        );
        DeleteObject(light);
    }
    RestoreDC(dc, saved);
    DeleteObject(brush);
    DeleteObject(pen);
}
pub(super) unsafe fn draw(v: &View, d: &DRAWITEMSTRUCT, fg: u32) {
    let dc = d.hDC;
    let id = d.CtlID as usize;
    let mut r = d.rcItem;
    let saved = SaveDC(dc);
    let px = |n: i32| (n * GetDpiForWindow(d.hwndItem) as i32 + 48) / 96;
    let q = id.checked_sub(QUICK).and_then(|i| v.shortcuts.get(i));
    if id == ADD_QUICK {
        folder(dc, r, px(v.size), fg, true);
        RestoreDC(dc, saved);
        return;
    }
    let glyph = if let Some(q) = q {
        let mut ir = r;
        ir.left += px(5);
        ir.right = ir.left + px(v.size + 2);
        SetTextColor(dc, q.color);
        SelectObject(dc, v.symbols);
        if q.icon == 0 {
            folder(dc, ir, px(v.size), q.color, false)
        } else {
            let mut g = wide(SYMBOLS.get(q.icon).unwrap_or(&SYMBOLS[0]).1);
            DrawTextW(
                dc,
                g.as_mut_ptr(),
                -1,
                &mut ir,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        r.left = ir.right + px(5);
        r.right -= px(5);
        None
    } else {
        match id {
            PLAY => Some(if read(d.hwndItem) == "Play" {
                "\u{e768}"
            } else {
                "\u{e769}"
            }),
            STOP_MEDIA => Some("\u{e71a}"),
            MUTE => Some(if read(d.hwndItem) == "Mute" {
                "\u{e767}"
            } else {
                "\u{e74f}"
            }),
            _ => symbol(id),
        }
    };
    SetTextColor(dc, fg);
    let mut s = if let Some(g) = glyph {
        SelectObject(dc, v.symbols);
        wide(g)
    } else {
        SelectObject(dc, send(d.hwndItem, WM_GETFONT, 0, 0) as _);
        wide(read(d.hwndItem))
    };
    DrawTextW(
        dc,
        s.as_mut_ptr(),
        -1,
        &mut r,
        DT_VCENTER
            | DT_SINGLELINE
            | DT_NOPREFIX
            | DT_END_ELLIPSIS
            | if q.is_some() { DT_LEFT } else { DT_CENTER },
    );
    if d.itemState & ODS_FOCUS != 0 {
        DrawFocusRect(dc, &d.rcItem);
    }
    RestoreDC(dc, saved);
}
impl App {
    unsafe fn tooltips(&mut self) {
        if !self.tooltip.is_null() {
            DestroyWindow(self.tooltip);
        }
        self.tool_text.clear();
        let tip = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            0,
            0,
            0,
            0,
            self.h,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        self.tooltip = tip;
        if tip.is_null() {
            return;
        }
        theme::control(tip, self.view.dark);
        send(tip, TTM_SETMAXTIPWIDTH, 0, self.px(480) as _);
        let mut add = |button: H, s: String| {
            let mut text = wide(s);
            let info = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as _,
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd: self.h,
                uId: button as _,
                lpszText: text.as_mut_ptr(),
                ..Default::default()
            };
            send(tip, TTM_ADDTOOLW, 0, ptr(&info));
            self.tool_text.push(text);
        };
        for (id, title) in [
            (PLAY, "Play or pause"),
            (STOP_MEDIA, "Stop playback"),
            (MUTE, "Mute or unmute preview"),
            (BACK, "Back (Alt+Left)"),
            (NEXT, "Forward (Alt+Right)"),
            (UP, "Parent folder (Alt+Up)"),
            (REFRESH, "Refresh (F5)"),
            (FAV, "Favourites"),
            (ADD, "New tab (Ctrl+T)"),
            (CLOSE, "Close tab (Ctrl+W)"),
            (VIEW, "View • layouts and panes (Alt+V)"),
            (MENU, "Menu and User Preferences"),
            (MODE, "Switch between Folder and Subtree (Ctrl+E)"),
            (ADD_QUICK, "Pin or unpin this folder on Quick Launch"),
            (OVERFLOW, "All shortcuts • right-click to customise"),
        ] {
            add(self.c[id], title.into());
        }
        for (h, q) in self.quick.iter().zip(&self.cfg.shortcuts) {
            add(
                *h,
                format!("{}\nRight-click to change icon or colour", q.path.display()),
            );
        }
    }
    pub(super) fn rebuild_quick(&mut self) {
        unsafe {
            if !self.tooltip.is_null() {
                DestroyWindow(self.tooltip);
                self.tooltip = null_mut();
            }
            for h in self.quick.drain(..) {
                DestroyWindow(h);
            }
            self.view.shortcuts = self.cfg.shortcuts.clone();
            for (i, q) in self.cfg.shortcuts.iter().enumerate() {
                let b = CreateWindowExW(
                    0,
                    w!("BUTTON"),
                    wide(&q.title).as_ptr(),
                    WS_CHILD | BS_OWNERDRAW as u32,
                    0,
                    0,
                    1,
                    1,
                    self.h,
                    (QUICK + i) as _,
                    GetModuleHandleW(null()),
                    null(),
                );
                if b.is_null() {
                    break;
                }
                send(b, WM_SETFONT, self.font as _, 0);
                self.quick.push(b);
            }
            self.tooltips();
        }
    }
    pub(super) fn position_quick(&self, width: i32, y: i32, height: i32) {
        unsafe {
            let p = &self.cfg.preferences;
            let dc = GetDC(self.h);
            let old = SelectObject(dc, self.font);
            let mut x = 6;
            let mut overflow = false;
            let place = |h: H, x: i32, w: i32| {
                MoveWindow(h, self.px(x), self.px(y), self.px(w), self.px(height), 1);
            };
            for (h, q) in self.quick.iter().zip(&self.cfg.shortcuts) {
                let text = wide(&q.title);
                let mut size = SIZE::default();
                GetTextExtentPoint32W(dc, text.as_ptr(), (text.len() - 1) as _, &mut size);
                let span = (self.dip(size.cx) + p.size + 21).min(240);
                overflow |= x + span > width - 2 * (height + 3) - 6;
                if !overflow && p.quick {
                    place(*h, x, span);
                    x += span + 4;
                }
                show(*h, p.quick && !overflow);
            }
            SelectObject(dc, old);
            ReleaseDC(self.h, dc);
            place(self.c[ADD_QUICK], x, height + 1);
            show(self.c[ADD_QUICK], p.quick);
            place(self.c[OVERFLOW], x + height + 4, height);
            show(self.c[OVERFLOW], p.quick && overflow);
        }
    }
    pub(super) fn arrange(&self) {
        let r = rect(self.h);
        let w = self.dip(r.right);
        let h = self.dip(r.bottom);
        let place = |id: usize, x: i32, y: i32, width: i32, height: i32| unsafe {
            MoveWindow(
                self.c[id],
                self.px(x),
                self.px(y),
                self.px(width.max(1)),
                self.px(height.max(1)),
                1,
            )
        };

        let pane = self.pane_space(w);
        let tree = self.layout.tree.min(divider::limit(w, pane));
        let p = &self.cfg.preferences;
        let row = (p.size + 10).max(self.line + 8).max(28);
        let step = (p.size + 14).max(32);
        let y = row + 8;
        let view = (self.line * 4).max(76);
        place(TABS, 6, 4, w - 3 * step - view - 13, row);
        place(VIEW, w - 3 * step - view - 6, 3, view, row);
        for (i, id) in [ADD, CLOSE, MENU].into_iter().enumerate() {
            place(id, w - (3 - i as i32) * step - 4, 3, step - 2, row);
        }
        for i in 0..5 {
            place(BACK + i, 6 + i as i32 * step, y, step - 2, row);
        }
        let left = 9 + 5 * step;
        let mode = (self.line * 4).max(78);
        let search = (w / 4).clamp(140, 440);
        let asking = self.prompt.is_some();
        let split = w - left - mode - search < 145;
        let sy = y + if split && !asking { row + 4 } else { 0 };
        let sw = if split {
            (w - mode - 16).max(1)
        } else {
            search
        };
        let addr_end = if asking {
            w - 2 * mode - 12
        } else if split {
            w - 6
        } else {
            w - mode - sw - 15
        };
        place(ADDR, left, y + 1, addr_end - left, row - 2);
        place(QUERY, w - mode - sw - 10, sy + 1, sw, row - 2);
        place(MODE, w - mode - 6, sy, mode, row);
        place(APPLY, w - 2 * mode - 8, y, mode, row);
        place(CANCEL, w - mode - 5, y, mode, row);
        for id in [APPLY, CANCEL] {
            show(self.c[id], asking)
        }
        for id in [QUERY, MODE] {
            show(self.c[id], !asking)
        }
        self.position_quick(w, sy + row + 2, row);
        let top = sy + row + if p.quick { row + 6 } else { 5 };
        let bottom = h - self.line - 7;
        place(TREE, 0, top, tree, bottom - top);
        place(DIVIDER, tree, top, divider::WIDTH, bottom - top);
        place(
            LIST,
            tree + divider::WIDTH,
            top,
            w - tree - divider::WIDTH - pane,
            bottom - top,
        );
        self.grid_size();
        let visible = pane > 0;
        let content = visible && self.layout.show_content;
        let height = (bottom - top - 16).max(1);
        let preview_h = if content {
            (height - 8 * self.line).max(height * 45 / 100)
        } else {
            0
        };
        let right = w - pane + divider::WIDTH + 10;
        let inner = pane - divider::WIDTH - 20;
        let media = content && self.player.row.is_some();
        let video = media && self.player.video;
        let button = (self.cfg.preferences.size + 8).clamp(26, 40);
        let check = (self.line * 5).max(86);
        let narrow = inner < 3 * button + check + 8;
        let stacked = inner < 3 * button + check + self.line * 7 + 8;
        let controls = if media {
            25 + button
                + if stacked { self.line + 3 } else { 0 }
                + if narrow { self.line + 3 } else { 0 }
        } else {
            0
        };
        let preview_h = if media {
            preview_h.max(controls + 8).min(height - 8)
        } else {
            preview_h
        };
        let canvas = (preview_h - controls).max(1);
        show(self.c[SCREEN], video);
        for id in [PLAY, STOP_MEDIA, MUTE, SEEK, TIME, AUTO] {
            show(self.c[id], media);
        }
        if media {
            let y = top + 8 + canvas;
            let mut by = y + 24;
            place(SEEK, right, y, inner, 22);
            if stacked {
                place(TIME, right, by, inner, self.line);
                by += self.line + 3;
            } else {
                place(
                    TIME,
                    right + 3 * button,
                    by,
                    inner - 3 * button - check,
                    button,
                );
            }
            for (i, id) in [PLAY, STOP_MEDIA, MUTE].into_iter().enumerate() {
                place(id, right + i as i32 * button, by, button, button);
            }
            if narrow {
                place(AUTO, right, by + button, inner, self.line + 2);
            } else {
                place(AUTO, right + inner - check, by, check, button);
            }
        }
        show(self.c[PANE_DIVIDER], visible);
        show(self.c[PREVIEW], visible);
        show(self.c[PICTURE], content && !self.view.text && !video);
        show(self.c[SNIPPET], content && self.view.text);
        if visible {
            place(PANE_DIVIDER, w - pane, top, divider::WIDTH, bottom - top);
            if content {
                place(
                    if video {
                        SCREEN
                    } else if self.view.text {
                        SNIPPET
                    } else {
                        PICTURE
                    },
                    right,
                    top + 8,
                    inner,
                    canvas,
                );
            }
            let gap = if content { 12 } else { 0 };
            place(
                PREVIEW,
                right,
                top + 8 + preview_h + gap,
                inner,
                height - preview_h - gap,
            );
        }
        place(STATUS, 10, bottom + 3, w - 20, self.line + 2);
    }
    fn quick_changed(&mut self) {
        self.rebuild_quick();
        self.arrange();
        self.save(false);
        redraw(self.h);
    }
    pub(super) fn toggle_quick(&mut self) {
        let path = self.tab().path.clone();
        if let Some(i) = self.cfg.shortcuts.iter().position(|s| s.path == path) {
            self.cfg.shortcuts.remove(i);
        } else {
            self.cfg.shortcuts.push(Shortcut::folder(path));
            self.cfg.preferences.quick = true
        }
        self.quick_changed()
    }
    pub(super) fn overflow(&mut self, custom: bool) {
        unsafe {
            let menu = CreatePopupMenu();
            for (i, q) in self.cfg.shortcuts.iter().enumerate() {
                AppendMenuW(
                    menu,
                    MF_STRING,
                    1 + i,
                    wide(format!("{}    {}", q.title, q.path.display()).replace('&', "&&"))
                        .as_ptr(),
                );
            }
            let p = pos();
            let action = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.h,
                null(),
            );
            DestroyMenu(menu);
            if action > 0 {
                let i = action as usize - 1;
                if custom {
                    self.customise(i)
                } else {
                    self.command(QUICK + i)
                }
            }
        }
    }
    pub(super) fn customise(&mut self, i: usize) {
        self.edit_link(i, false, pos())
    }
    pub(super) fn edit_link(&mut self, i: usize, favourite: bool, p: POINT) {
        unsafe {
            let links = if favourite {
                &self.cfg.favourites
            } else {
                &self.cfg.shortcuts
            };
            let Some(q) = links.get(i) else {
                return;
            };
            let menu = CreatePopupMenu();
            let icons = CreatePopupMenu();
            let colors = CreatePopupMenu();
            for (j, (name, _)) in SYMBOLS.iter().enumerate() {
                AppendMenuW(
                    icons,
                    if j == q.icon { MF_CHECKED } else { 0 },
                    100 + j,
                    wide(name).as_ptr(),
                );
            }
            for (j, (name, col)) in COLOURS.iter().enumerate() {
                AppendMenuW(
                    colors,
                    if *col == q.color { MF_CHECKED } else { 0 },
                    200 + j,
                    wide(name).as_ptr(),
                );
            }
            AppendMenuW(colors, 0, 6, w!("Custom colour..."));
            AppendMenuW(
                menu,
                MF_DISABLED,
                0,
                wide(q.path.display().to_string().replace('&', "&&")).as_ptr(),
            );
            AppendMenuW(menu, 0, 1, w!("Open in new tab"));
            AppendMenuW(menu, MF_POPUP, icons as _, w!("Icon"));
            AppendMenuW(menu, MF_POPUP, colors as _, w!("Colour"));
            AppendMenuW(
                menu,
                if i == 0 { MF_GRAYED } else { 0 },
                2,
                if favourite {
                    w!("Move up")
                } else {
                    w!("Move left")
                },
            );
            AppendMenuW(
                menu,
                if i + 1 == links.len() { MF_GRAYED } else { 0 },
                3,
                if favourite {
                    w!("Move down")
                } else {
                    w!("Move right")
                },
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                menu,
                0,
                4,
                if favourite {
                    w!("Remove from Favourites")
                } else {
                    w!("Remove from Quick Launch")
                },
            );
            let action = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.h,
                null(),
            );
            DestroyMenu(menu);
            self.apply_link(i, favourite, action)
        }
    }
    pub(super) fn apply_link(&mut self, i: usize, favourite: bool, action: i32) {
        unsafe {
            let qs = if favourite {
                &mut self.cfg.favourites
            } else {
                &mut self.cfg.shortcuts
            };
            if i >= qs.len() {
                return;
            }
            match action {
                1 => {
                    let tab = Tab::new(qs[i].path.clone());
                    self.add(tab);
                    return;
                }
                2 if i > 0 => qs.swap(i, i - 1),
                3 if i + 1 < qs.len() => qs.swap(i, i + 1),
                4 => {
                    qs.remove(i);
                }
                6 => {
                    let mut colors = [0xffffff; 16];
                    let mut choice = CHOOSECOLORW {
                        lStructSize: size_of::<CHOOSECOLORW>() as _,
                        hwndOwner: self.h,
                        rgbResult: qs[i].color,
                        lpCustColors: colors.as_mut_ptr(),
                        Flags: CC_RGBINIT | CC_FULLOPEN,
                        ..Default::default()
                    };
                    if ChooseColorW(&mut choice) == 0 {
                        return;
                    }
                    qs[i].color = choice.rgbResult;
                }
                100..=199 if action as usize - 100 < SYMBOLS.len() => {
                    qs[i].icon = action as usize - 100
                }
                200..=207 => qs[i].color = COLOURS[action as usize - 200].1,
                _ => return,
            }
            if favourite {
                if matches!(action, 2..=4) {
                    self.roots()
                } else {
                    self.tree_images()
                }
                self.save(false);
            } else {
                self.quick_changed()
            }
        }
    }
}
