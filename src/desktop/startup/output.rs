use crate::store::Store;
use std::{fs, io::{self, Write}, path::Path, process::{Command, Stdio}};
use zeroize::Zeroizing;

pub(super) fn sheet(label: &str, key: &[u8; 32]) -> Zeroizing<String> {
    use std::fmt::Write;
    let mut sheet = Zeroizing::new(format!("Shoppi recovery key: {label}\n"));
    sheet.reserve(128);
    for byte in key {
        let _ = write!(sheet, "{byte:02x}");
    }
    sheet.push_str("\nKeep separate from this PC and backups.\n");
    sheet
}

pub(super) fn save(path: &Path, sheet: &str) -> io::Result<()> {
    save_bytes(path,sheet.as_bytes())
}

pub(super) fn save_bytes(path:&Path,bytes:&[u8])->io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
        return Err(invalid());
    }
    let parent = path.parent().ok_or_else(invalid)?.canonicalize()?;
    let home = Store::local_root().map_err(|_| invalid())?.join("Shoppi").canonicalize()?;
    if parent.starts_with(home) {
        return Err(invalid());
    }
    let mut options = fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub(super) fn print(sheet: &str) -> io::Result<()> {
    #[cfg(windows)]
    let mut command = {
        let mut cmd = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command",
            "$ErrorActionPreference='Stop'; [Console]::InputEncoding=[Text.Encoding]::UTF8; [Console]::In.ReadToEnd() | Out-Printer"]);
        cmd
    };
    #[cfg(not(windows))]
    let mut command = Command::new("/usr/bin/lp");
    submit(&mut command, sheet)
}

fn submit(command: &mut Command, sheet: &str) -> io::Result<()> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let sent = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?.write_all(sheet.as_bytes());
    if !child.wait()?.success() {
        return Err(io::Error::other("printing failed"));
    }
    sent
}

#[test]
fn printer_receives_recovery_sheet_on_standard_input() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("print-{}.txt", std::process::id()));
    #[cfg(windows)]
    let mut command = Command::new("python");
    #[cfg(not(windows))]
    let mut command = Command::new("python3");
    command.args(["-c", "import sys; open(sys.argv[1],'wb').write(sys.stdin.buffer.read())"]).arg(&path);
    submit(&mut command, &sheet("North", &[0xab; 32]))?;
    let data = fs::read_to_string(&path)?;
    fs::remove_file(path)?;
    assert_eq!(data.lines().nth(1), Some("ab".repeat(32).as_str()));
    Ok(())
}
