use super::paper::{self, Paper};
use std::{fs, io, path::Path, process::Command};

#[test]
fn direct_output_keeps_explicit_queue_and_never_retries() -> io::Result<()> {
    let _guard = super::reserve_test_display();
    let root = std::env::temp_dir().join(format!(
        "queue-{:032x}",
        u128::from_be_bytes(super::uuid().unwrap())
    ));
    assert!(configure(&root, "", Paper::Wide).is_err());
    assert!(configure(&root, "Test", Paper::A4).is_err());
    for width in [Paper::Wide, Paper::Narrow] {
        configure(&root, "Test roll", width)?;
        assert_eq!(read(&root), Some(("Test roll".into(), width)));
        let mut attempts = 0;
        let result = send_pdf(
            &root,
            "Test roll",
            width,
            &paper::pdf("<p>Virtual invoice</p>")?,
            |queue, path, _| {
                attempts += 1;
                assert_eq!(queue, "Test roll");
                assert!(fs::read(path)?.starts_with(b"%PDF-"));
                Err(io::Error::other("Disconnected"))
            },
        );
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }
    fs::remove_dir_all(root)
}

pub fn configure(root: &Path, name: &str, width: Paper) -> io::Result<()> {
    let name = name.trim();
    if !width.roll()
        || name.is_empty()
        || name.starts_with('-')
        || name.chars().any(char::is_control)
    {
        return Err(io::Error::other("Choose a named roll printer"));
    }
    fs::create_dir_all(root)?;
    fs::write(root.join("thermal"), format!("{}\n{name}", width.name()))
}

pub fn read(root: &Path) -> Option<(String, Paper)> {
    let data = fs::read_to_string(root.join("thermal")).ok()?;
    let (width, name) = data.split_once('\n')?;
    let paper = [Paper::Narrow, Paper::Wide]
        .into_iter()
        .find(|p| p.name() == width)?;
    if name.trim().is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
        return None;
    }
    Some((name.into(), paper))
}

pub(super) enum Status {
    Accepted,
    Unconfirmed,
}

pub(super) fn send_pdf(
    root: &Path,
    expected: &str,
    width: Paper,
    bytes: &[u8],
    submit: impl FnOnce(&str, &Path, Paper) -> io::Result<Status>,
) -> io::Result<Status> {
    let (queue, saved) = read(root).ok_or_else(|| io::Error::other("Choose a printer"))?;
    if saved != width || queue != expected {
        return Err(io::Error::other("Check paper width"));
    }
    let job = paper::Job::new()?;
    let file = job.0.join("roll.pdf");
    fs::write(&file, bytes)?;
    submit(&queue, &file, width)
}

pub(super) fn spool(queue: &str, file: &Path, _width: Paper) -> io::Result<Status> {
    #[cfg(windows)]
    let mut child = {
        let app = [
            r"C:\Program Files\SumatraPDF\SumatraPDF.exe",
            r"C:\Program Files (x86)\SumatraPDF\SumatraPDF.exe",
        ]
        .into_iter()
        .find(|p| Path::new(p).is_file())
        .ok_or_else(|| io::Error::other("Install SumatraPDF"))?;
        Command::new(app)
            .args(["-silent", "-print-to", queue, "-print-settings", "noscale"])
            .arg(file)
            .spawn()?
    };
    #[cfg(not(windows))]
    let mut child = Command::new("/usr/bin/lp")
        .args([
            "-d",
            queue,
            "-o",
            "job-sheets=none",
            "-o",
            if _width == Paper::Wide {
                "media=Custom.80x200mm"
            } else {
                "media=Custom.55x200mm"
            },
        ])
        .arg(file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    // Once launched, even a nonzero exit cannot prove the queue rejected the job.
    Ok(match child.wait() {
        Ok(status) if status.success() => Status::Accepted,
        _ => Status::Unconfirmed,
    })
}
