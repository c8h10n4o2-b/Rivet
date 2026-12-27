// SPDX-License-Identifier: MPL-2.0
//! Opt into Windows' native popup rendering. All top-level windows in the
//! process share a menu theme. Keep the controls and title bars in sync.
use super::*;
use windows_sys::Win32::{
    System::SystemInformation::OSVERSIONINFOW,
    UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> i32;
}

unsafe fn native_menus(dark: bool, contrast: bool) {
    // Optional, undocumented UxTheme exports. Ordinal 135 had a different
    // signature in early Windows 10. Only use the Windows 11 ABI.
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as _,
        ..Default::default()
    };
    if RtlGetVersion(&mut version) != 0
        || version.dwMajorVersion != 10
        || version.dwBuildNumber < 22000
    {
        return;
    }
    let module = GetModuleHandleW(w!("uxtheme.dll"));
    if module.is_null() {
        return;
    }
    if let (Some(prefer), Some(flush)) = (
        GetProcAddress(module, 135 as _),
        GetProcAddress(module, 136 as _),
    ) {
        let prefer: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(prefer);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        // Default for contrast themes, ForceDark or ForceLight otherwise.
        prefer(if contrast {
            0
        } else if dark {
            2
        } else {
            3
        });
        flush();
    }
}

pub(super) unsafe fn apply(h: H, mode: u8) -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as _,
        ..Default::default()
    };
    let contrast = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, &mut hc as *mut _ as _, 0)
        != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON != 0;
    let dark = !contrast && (mode == 2 || (mode == 0 && system_dark()));
    native_menus(dark, contrast);
    let flag = dark as i32;
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as _,
        &flag as *const _ as _,
        size_of::<i32>() as _,
    );
    dark
}

pub(super) unsafe fn control(h: H, dark: bool) {
    SetWindowTheme(
        h,
        if dark {
            w!("DarkMode_Explorer")
        } else {
            w!("Explorer")
        },
        null(),
    );
}
