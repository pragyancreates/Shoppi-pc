//! Arm before Rune can display credentials. Closing the entire process also
//! discards retained frames, undo history and search state. SQLite recovers
//! interrupted transactions just as it does after an unexpected shutdown.
use std::{process, sync::mpsc, thread};

pub(super) fn arm() {
    for &watch in platform::WATCHERS {
        let (ready, started) = mpsc::channel();
        thread::spawn(move || {
            watch(ready);
            eprintln!("Lost workstation lock notifications. Closing Shoppi.");
            process::exit(1);
        });
        if started.recv().is_err() {
            process::exit(1);
        }
    }
}

type Ready = mpsc::Sender<()>;

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::null_mut;

    pub(super) const WATCHERS: &[fn(Ready)] = &[watch];
    type Window = *mut c_void;

    #[repr(C)]
    struct Message {
        window: Window,
        id: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        point: [i32; 2],
        private: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExW(
            ex: u32, class: *const u16, title: *const u16, style: u32,
            x: i32, y: i32, width: i32, height: i32, parent: Window,
            menu: Window, instance: Window, param: Window,
        ) -> Window;
        fn SetWindowLongPtrW(window: Window, index: i32, value: isize) -> isize;
        fn DefWindowProcW(window: Window, id: u32, wp: usize, lp: isize) -> isize;
        fn GetMessageW(message: *mut Message, window: Window, min: u32, max: u32) -> i32;
        fn DispatchMessageW(message: *const Message) -> isize;
    }

    #[link(name = "wtsapi32")]
    unsafe extern "system" {
        fn WTSRegisterSessionNotification(window: Window, flags: u32) -> i32;
    }

    unsafe extern "system" fn on_message(window: Window, id: u32, wp: usize, lp: isize) -> isize {
        // WM_WTSSESSION_CHANGE: console/remote disconnect, logoff or lock.
        if id == 0x02B1 && matches!(wp, 2 | 4 | 6 | 7) {
            process::exit(0);
        }
        if id == 0x0002 { // WM_DESTROY
            process::exit(1);
        }
        // SAFETY: forward the unchanged parameters supplied by User32.
        unsafe { DefWindowProcW(window, id, wp, lp) }
    }

    fn watch(ready: Ready) {
        let class: Vec<_> = "Static\0".encode_utf16().collect();
        let title: Vec<_> = "Shoppi session monitor\0".encode_utf16().collect();
        // SAFETY: This thread owns the hidden window for the process lifetime.
        // The callback has the WNDPROC ABI; GetMessage initializes MSG on success.
        unsafe {
            let window = CreateWindowExW(
                0, class.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0,
                null_mut(), null_mut(), null_mut(), null_mut(),
            );
            if window.is_null()
                || SetWindowLongPtrW(window, -4, on_message as *const () as isize) == 0
                || WTSRegisterSessionNotification(window, 0) == 0
            {
                return;
            }
            let _ = ready.send(());
            let mut msg = std::mem::MaybeUninit::uninit();
            while GetMessageW(msg.as_mut_ptr(), null_mut(), 0, 0) > 0 {
                DispatchMessageW(msg.as_ptr());
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::ptr::null_mut;

    pub(super) const WATCHERS: &[fn(Ready)] = &[desktop, logind];
    type Handle = *mut c_void;
    type Handler = unsafe extern "C" fn(Handle, Handle, Handle) -> c_int;

    #[link(name = "libsystemd.so.0", kind = "dylib", modifiers = "+verbatim")]
    unsafe extern "C" {
        fn sd_bus_open_user(bus: *mut Handle) -> c_int;
        fn sd_bus_open_system(bus: *mut Handle) -> c_int;
        fn sd_bus_add_match(
            bus: Handle, slot: *mut Handle, rule: *const c_char, handler: Handler, data: Handle,
        ) -> c_int;
        fn sd_bus_process(bus: Handle, message: *mut Handle) -> c_int;
        fn sd_bus_wait(bus: Handle, timeout: u64) -> c_int;
        fn sd_bus_message_read(message: Handle, types: *const c_char, ...) -> c_int;
    }

    unsafe extern "C" fn locked(_: Handle, _: Handle, _: Handle) -> c_int {
        process::exit(0)
    }

    unsafe extern "C" fn active(message: Handle, _: Handle, _: Handle) -> c_int {
        let mut enabled: c_int = 0;
        // SAFETY: sd-bus supplies a live message; D-Bus booleans decode as int.
        if unsafe { sd_bus_message_read(message, c"b".as_ptr(), &mut enabled) } > 0 && enabled != 0 {
            process::exit(0);
        }
        0
    }

    fn desktop(ready: Ready) {
        watch(ready, sd_bus_open_user, &[
            c"type='signal',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
            c"type='signal',interface='org.gnome.ScreenSaver',member='ActiveChanged'",
            c"type='signal',interface='org.cinnamon.ScreenSaver',member='ActiveChanged'",
            c"type='signal',interface='org.mate.ScreenSaver',member='ActiveChanged'",
        ], active);
    }

    fn logind(ready: Ready) {
        watch(ready, sd_bus_open_system, &[
            c"type='signal',sender='org.freedesktop.login1',interface='org.freedesktop.login1.Session',member='Lock'",
        ], locked);
    }

    fn watch(
        ready: Ready, open: unsafe extern "C" fn(*mut Handle) -> c_int,
        rules: &[&CStr], handler: Handler,
    ) {
        let mut bus = null_mut();
        // SAFETY: one connection per thread, owned until process exit. Null
        // slot binds each synchronous subscription to the connection lifetime.
        unsafe {
            if open(&mut bus) < 0 {
                return;
            }
            for rule in rules {
                if sd_bus_add_match(bus, null_mut(), rule.as_ptr(), handler, null_mut()) < 0 {
                    return;
                }
            }
            let _ = ready.send(());
            loop {
                match sd_bus_process(bus, null_mut()) {
                    n if n < 0 => return,
                    0 if sd_bus_wait(bus, u64::MAX) < 0 => return,
                    _ => {}
                }
            }
        }
    }
}
