mod books;
#[cfg(feature = "rune")]
mod desktop;
mod store;

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--synthetic-book")) {
        std::process::exit(books::probe());
    }
    #[cfg(feature = "rune")]
    desktop::run();
    #[cfg(not(feature = "rune"))]
    std::process::exit(2);
}
mod cloud;
