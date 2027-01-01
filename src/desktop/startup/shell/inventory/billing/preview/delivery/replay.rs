//! Hosted Rune replays use a private offline renderer and a create-only
//! virtual queue. The workspace print proofs exercise the real browser.
use super::{Path, PathBuf, Paper, io, output, thermal};
use std::{fs, time::{Duration, Instant}};

fn directory() -> io::Result<PathBuf> {
    std::env::var_os("SHOPPI_PROOF").map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Missing synthetic output directory"))
}

pub(super) fn render(mode: &str, html: &str, cancelled: impl Fn() -> bool) -> io::Result<Vec<u8>> {
    let root = directory()?;
    match mode {
        "proof" => {
            output::save_bytes(&root.join("request.tmp"), html.as_bytes())?;
            fs::rename(root.join("request.tmp"), root.join("request.html"))?;
        }
        "hold" => {}
        _ => return Err(io::Error::other("Unknown renderer")),
    }
    let result = root.join("rendered.pdf");
    let start = Instant::now();
    while !cancelled() && start.elapsed() < Duration::from_secs(15) {
        if mode == "proof" && result.is_file() {
            let bytes = fs::read(&result)?;
            if bytes.starts_with(b"%PDF-") {
                return Ok(bytes);
            }
            return Err(io::Error::other("Invalid proof"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err(io::ErrorKind::Interrupted.into())
}

pub(super) fn spool(queue: &str, file: &Path, width: Paper) -> io::Result<thermal::Status> {
    if !std::env::args_os().any(|arg| arg == "--script" || arg == "--snap") {
        return thermal::spool(queue, file, width);
    }
    if crate::desktop::startup::shell::replay_outcome("delivery").as_deref() != Some("proof")
        || queue != "Virtual Roll" || width != Paper::Narrow
    {
        return Err(io::Error::other("No synthetic printer"));
    }
    output::save_bytes(&directory()?.join("queue-55.pdf"), &fs::read(file)?)?;
    Ok(thermal::Status::Accepted)
}
