// SPDX-License-Identifier: MPL-2.0
//! Optional Win+E shortcut for installed Rivet. Explorer can bypass shell
//! verbs and owns the Windows hotkey, so RegisterHotKey cannot claim it.
//! Only an exact Win+E press reaches the worker, as a unit signal.
use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

// The event exists only after the shortcut thread is ready. Setup signals
// the same event before replacing or uninstalling the helper.
#[cfg(not(test))]
const STOP: *const u16 = w!("Local\\ProjectRivet.WinE.Stop.1");
#[cfg(test)]
const STOP: *const u16 = w!("Local\\ProjectRivet.WinE.IsolatedTest.1");
static OPEN: OnceLock<SyncSender<()>> = OnceLock::new();
static HELD: AtomicBool = AtomicBool::new(false);

fn active(signal: bool) -> io::Result<bool> {
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, STOP);
        if event.is_null() {
            return match GetLastError() {
                ERROR_FILE_NOT_FOUND => Ok(false),
                code => Err(io::Error::from_raw_os_error(code as i32)),
            };
        }
        let ok = !signal || SetEvent(event) != 0;
        let err = io::Error::last_os_error();
        CloseHandle(event);
        if !ok {
            return Err(err);
        }
        Ok(true)
    }
}

pub fn stop() -> io::Result<()> {
    if active(true)? {
        let until = Instant::now() + Duration::from_secs(2);
        while active(false)? {
            if Instant::now() >= until {
                return Err(io::Error::other("The Win+E helper did not stop."));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    Ok(())
}

pub fn start(path: &Path) -> io::Result<()> {
    if active(false)? {
        return Ok(());
    }
    let mut child = Command::new(path).arg("--rivet-win-e").spawn()?;
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        if active(false)? {
            return Ok(());
        }
        if child.try_wait()?.is_some() {
            return Err(io::Error::other(
                "Windows could not start the Rivet Win+E helper.",
            ));
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("The Win+E helper did not become ready."));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[derive(PartialEq, Debug)]
enum Action {
    Pass,
    Open,
    Suppress,
}

fn on_e(held: &AtomicBool, down: bool, pressed: impl Fn(u16) -> bool) -> Action {
    if !down {
        return if held.swap(false, Ordering::Relaxed) {
            Action::Suppress
        } else {
            Action::Pass
        };
    }
    if held.load(Ordering::Relaxed) {
        return Action::Suppress;
    }
    if (pressed(VK_LWIN) || pressed(VK_RWIN))
        && ![VK_CONTROL, VK_SHIFT, VK_MENU, VK_E]
            .into_iter()
            .any(pressed)
    {
        held.store(true, Ordering::Relaxed);
        return Action::Open;
    }
    Action::Pass
}

unsafe extern "system" fn hotkey(code: i32, message: usize, data: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 {
            let event = &*(data as *const KBDLLHOOKSTRUCT);
            if event.vkCode == VK_E as u32 && event.flags & LLKHF_INJECTED == 0 {
                let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                match on_e(&HELD, down, |key| GetAsyncKeyState(key as i32) < 0) {
                    Action::Open => {
                        if OPEN.get().is_some_and(|tx| tx.try_send(()).is_ok()) {
                            // Mark Win as used so releasing it does not open Start.
                            // 0xE8 is unassigned. It has no text or modifier state.
                            let mask = |flags| INPUT {
                                r#type: INPUT_KEYBOARD,
                                Anonymous: INPUT_0 {
                                    ki: KEYBDINPUT {
                                        wVk: 0xe8,
                                        dwFlags: flags,
                                        ..Default::default()
                                    },
                                },
                            };
                            SendInput(
                                2,
                                [mask(0), mask(KEYEVENTF_KEYUP)].as_ptr(),
                                size_of::<INPUT>() as i32,
                            );
                            return 1;
                        }
                        HELD.store(false, Ordering::Relaxed);
                    }
                    Action::Suppress => return 1,
                    Action::Pass => {}
                }
            }
        }
        CallNextHookEx(null_mut(), code, message, data)
    }
}

pub fn run(exe: PathBuf) -> io::Result<()> {
    if active(false)? {
        return Ok(());
    }
    if !exe.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let (tx, rx) = sync_channel(1);
    OPEN.set(tx).map_err(|_| io::ErrorKind::AlreadyExists)?;
    thread::Builder::new().spawn(move || {
        while rx.recv().is_ok() {
            if Command::new(&exe)
                .arg("--this-pc")
                .current_dir(exe.parent().unwrap())
                .spawn()
                .is_err()
            {
                // Give the shortcut back to Explorer if Rivet cannot be launched.
                let _ = active(true);
                break;
            }
        }
    })?;
    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hotkey), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = pump();
        UnhookWindowsHookEx(hook);
        result
    }
}

fn pump() -> io::Result<()> {
    unsafe {
        let stop = CreateEventW(null(), 1, 0, STOP);
        let status = GetLastError();
        if stop.is_null() || status == ERROR_ALREADY_EXISTS {
            if !stop.is_null() {
                CloseHandle(stop);
                return Ok(());
            }
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut msg = MSG::default();
        'pump: while MsgWaitForMultipleObjects(1, &stop, 0, INFINITE, QS_ALLINPUT)
            == WAIT_OBJECT_0 + 1
        {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break 'pump;
                }
                DispatchMessageW(&msg);
            }
        }
        CloseHandle(stop);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn message_loop_start_and_stop_without_keyboard_access() {
        assert!(!active(false).unwrap());
        let listener = thread::spawn(pump);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !active(false).unwrap() && !listener.is_finished() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
        let ready = active(false).unwrap();
        stop().unwrap();
        listener.join().unwrap().unwrap();
        assert!(ready);
        assert!(!active(false).unwrap());
    }
    #[test]
    #[ignore = "requires an interactive Windows session with desktop creation rights"]
    fn isolated_shortcut_lifecycle() {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        // Never attach the test listener to the user's input desktop or send keystrokes.
        assert!(!active(false).unwrap());
        let listener = thread::spawn(|| unsafe {
            let name = crate::model::wide(format!("RivetShortcutQA-{}", std::process::id()));
            let desktop = CreateDesktopW(
                name.as_ptr(),
                null(),
                null(),
                0,
                DESKTOP_CREATEWINDOW
                    | DESKTOP_HOOKCONTROL
                    | DESKTOP_READOBJECTS
                    | DESKTOP_WRITEOBJECTS,
                null(),
            );
            assert!(!desktop.is_null(), "{}", io::Error::last_os_error());
            assert_ne!(
                SetThreadDesktop(desktop),
                0,
                "{}",
                io::Error::last_os_error()
            );
            run(std::env::current_exe().unwrap()).unwrap();
            desktop as usize
        });
        let deadline = Instant::now() + Duration::from_secs(4);
        while !active(false).unwrap() && !listener.is_finished() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
        let ready = active(false).unwrap();
        stop().unwrap();
        let desktop = listener.join().unwrap();
        assert_ne!(unsafe { CloseDesktop(desktop as _) }, 0);
        assert!(ready);
        assert!(!active(false).unwrap());
    }
    #[test]
    fn exact_win_e_only_once_until_release() {
        for win in [VK_LWIN, VK_RWIN] {
            let held = AtomicBool::new(false);
            assert_eq!(on_e(&held, true, |_| false), Action::Pass);
            for other in [VK_CONTROL, VK_SHIFT, VK_MENU, VK_E] {
                assert_eq!(on_e(&held, true, |k| k == win || k == other), Action::Pass);
            }
            assert_eq!(on_e(&held, false, |_| false), Action::Pass);
            assert_eq!(on_e(&held, true, |k| k == win), Action::Open);
            assert_eq!(on_e(&held, true, |k| k == win), Action::Suppress);
            assert_eq!(on_e(&held, false, |_| false), Action::Suppress);
            assert_eq!(on_e(&held, true, |k| k == win), Action::Open);
        }
    }
}
