// SPDX-License-Identifier: MPL-2.0
//! Small premultiplied Win32 image lists. All artwork is local and DPI-scaled.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::model::wide;
use std::ptr::null_mut;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::Controls::*};

#[derive(Default)]
pub struct Images {
    pub handle: HIMAGELIST,
    side: i32,
}
impl Drop for Images {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                ImageList_Destroy(self.handle);
            }
        }
    }
}
impl Images {
    pub fn new(side: i32) -> Self {
        let side = side.clamp(8, 160);
        Self {
            handle: unsafe { ImageList_Create(side, side, ILC_COLOR32, 4, 8) },
            side,
        }
    }
    fn add(&self, paint: impl FnOnce(HBITMAP, &mut [u32], i32)) -> i32 {
        unsafe {
            let n = self.side;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: n,
                    biHeight: -n,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let b = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if b.is_null() {
                return -1;
            }
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (n * n) as usize);
            pixels.fill(0);
            paint(b, pixels, n);
            let i = ImageList_Add(self.handle, b, null_mut());
            DeleteObject(b);
            i
        }
    }
    // Four-by-four coverage grid prevents stair steps at 100% display scaling.
    fn shape(&self, f: impl Fn(f32, f32) -> u32) -> i32 {
        self.add(|_, pixels, n| {
            for (index, p) in pixels.iter_mut().enumerate() {
                let (x, y) = (index as i32 % n, index as i32 / n);
                let mut sum = [0u32; 4];
                for dy in 0..4 {
                    for dx in 0..4 {
                        let scale = 6.0 / n as f32;
                        let sample = f(
                            ((x * 4 + dx) as f32 + 0.5) * scale,
                            ((y * 4 + dy) as f32 + 0.5) * scale,
                        );
                        for (v, c) in sum.iter_mut().zip(sample.to_le_bytes()) {
                            *v += c as u32
                        }
                    }
                }
                *p = u32::from_le_bytes(sum.map(|c| ((c + 8) / 16) as u8));
            }
        })
    }
    pub fn clouds(size: i32) -> Self {
        let images = Self::new(size);
        for dark in [false, true] {
            images.shape(|x, y| {
                let inside = |d: f32| {
                    let circle = |cx: f32, cy: f32, r: f32| {
                        (x - cx) * (x - cx) + (y - cy) * (y - cy) <= (r - d) * (r - d)
                    };
                    circle(5.8, 14., 4.7)
                        || circle(11., 10.5, 6.1)
                        || circle(17.6, 13.3, 5.4)
                        || ((5.8..=17.6).contains(&x) && y >= 12.8 && y <= 18.7 - d)
                };
                if !inside(0.) {
                    0
                } else if inside(1.85) {
                    if dark { 0x38202e38 } else { 0x28141f27 }
                } else if dark {
                    0xff86ccff
                } else {
                    0xff166ab5
                }
            });
        }
        images
    }
    pub fn draw_cloud(&self, dc: HDC, r: RECT, dark: bool) {
        unsafe {
            if self.handle == 0 || r.right - r.left < 8 {
                return;
            }
            let saved = SaveDC(dc);
            IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
            ImageList_Draw(
                self.handle,
                dark as _,
                dc,
                (r.left + r.right - self.side) / 2,
                (r.top + r.bottom - self.side) / 2,
                ILD_TRANSPARENT,
            );
            RestoreDC(dc, saved);
        }
    }
    pub fn folder(&self, color: u32) -> i32 {
        let rgb = to_rgb(color);
        let bright = 0xff000000 | (((rgb >> 1) & 0x7f7f7f) + 0x808080);
        let shade = 0xff000000 | ((rgb & 0xfcfcfc) / 4 * 3);
        self.shape(|x, y| {
            if !(0.6..23.4).contains(&x) || !(3.0..21.2).contains(&y) {
                return 0;
            }
            let top = 3.0 + (x - 9.0).clamp(0., 2.8);
            if y < top {
                return 0;
            }
            let dx = (2.6 - x).max(x - 21.4).max(0.);
            let dy = (top + 2. - y).max(y - 19.2).max(0.);
            if dx * dx + dy * dy > 4. {
                0
            } else if !(8.0..=20.4).contains(&y) {
                shade
            } else if y < 9.5 {
                bright
            } else {
                0xff000000 | rgb
            }
        })
    }
    pub fn glyph(&self, symbol: &str, color: u32) -> i32 {
        self.add(|b, pixels, n| unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return;
            }
            let font = CreateFontW(
                -(n - 2),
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
                ANTIALIASED_QUALITY as _,
                0,
                windows_sys::core::w!("Segoe MDL2 Assets"),
            );
            let old = SelectObject(dc, b);
            let original = SelectObject(dc, font);
            SetTextColor(dc, 0xffffff);
            SetBkColor(dc, 0);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: n,
                bottom: n,
            };
            DrawTextW(
                dc,
                wide(symbol).as_mut_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            GdiFlush();
            SelectObject(dc, original);
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteDC(dc);
            let [red, green, blue, _] = color.to_le_bytes();
            for p in pixels {
                let a = *p & 255;
                let multiply = |v: u8| ((v as u32 * a + 127) / 255) as u8;
                *p = u32::from_le_bytes([multiply(blue), multiply(green), multiply(red), a as u8]);
            }
        })
    }
}
fn to_rgb(color: u32) -> u32 {
    let [r, g, b, _] = color.to_le_bytes();
    u32::from_le_bytes([b, g, r, 0])
}
