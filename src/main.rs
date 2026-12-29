#![cfg_attr(all(windows, feature = "rune", not(test)), windows_subsystem = "windows")]

mod books;
#[cfg(feature = "rune")]
mod desktop;
mod store;

fn main() {
    #[cfg(feature = "verifier")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--verify-staging")) {
        std::process::exit(if store::verify_input().is_ok() { 0 } else { 1 });
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--synthetic-book")) {
        std::process::exit(books::probe());
    }
    #[cfg(feature = "rune")]
    desktop::run();
    #[cfg(not(feature = "rune"))]
    std::process::exit(2);
}
mod cloud;
