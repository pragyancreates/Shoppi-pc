mod books;
#[cfg(feature = "rune")]
mod desktop;
mod store;

#[cfg(windows)]
unsafe extern "system" fn report(info: *const *const u8) -> i32 {
    unsafe {
        let record = *info;
        if record.cast::<u32>().read() == 0xc0000005 {
            let ip = record.add(16).cast::<usize>().read();
            let mut module = 0usize;
            let mut name = [0u16; 512];
            GetModuleHandleExW(6, ip, &mut module);
            let n = GetModuleFileNameW(module, name.as_mut_ptr(), 512);
            eprintln!("AV {} + {:#x}\n{}", String::from_utf16_lossy(&name[..n as usize]), ip.wrapping_sub(module), std::backtrace::Backtrace::force_capture());
        }
    }
    0
}
#[cfg(windows)]
unsafe extern "system" {
    fn AddVectoredExceptionHandler(first: u32, cb: unsafe extern "system" fn(*const *const u8) -> i32) -> usize;
    fn GetModuleHandleExW(flags:u32, address:usize, module:*mut usize) -> i32;
    fn GetModuleFileNameW(module:usize, buf:*mut u16, len:u32) -> u32;
}

fn main() {
    #[cfg(windows)]
    unsafe { AddVectoredExceptionHandler(1, report); }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--synthetic-book")) {
        std::process::exit(books::probe());
    }
    #[cfg(feature = "rune")]
    desktop::run();
    #[cfg(not(feature = "rune"))]
    std::process::exit(2);
}
