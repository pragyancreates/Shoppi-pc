use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paper {
    A4,
    A5,
    Narrow,
    Wide,
}
impl Paper {
    pub const ALL: [Self; 4] = [Self::A4, Self::A5, Self::Narrow, Self::Wide];
    pub fn name(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A5 => "A5",
            Self::Narrow => "55 mm",
            Self::Wide => "80 mm",
        }
    }
    pub fn roll(self) -> bool {
        matches!(self, Self::Narrow | Self::Wide)
    }
    fn style(self) -> (&'static str, u8, u8) {
        match self {
            Self::A4 => ("210mm 297mm", 10, 11),
            Self::A5 => ("148mm 210mm", 7, 8),
            Self::Narrow => ("55mm 200mm", 3, 9),
            Self::Wide => ("80mm 200mm", 4, 10),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Surface {
    Invoice,
    Receipt,
    Statement,
    Order,
    Daybook,
}
impl Surface {
    pub const CHOICES: [Self; 4] = [Self::Invoice, Self::Receipt, Self::Statement, Self::Order];
    pub fn name(self) -> &'static str {
        match self {
            Self::Invoice => "Invoice",
            Self::Receipt => "Receipt",
            Self::Statement => "Statement",
            Self::Order => "Purchase order",
            Self::Daybook => "Daybook",
        }
    }
    pub fn read(self, root: &Path) -> Paper {
        if self != Self::Daybook
            && let Ok(name) = fs::read_to_string(root.join(self.name()))
            && let Some(p) = Paper::ALL.into_iter().find(|p| p.name() == name)
        {
            return p;
        }
        if self == Self::Receipt {
            Paper::A5
        } else {
            Paper::A4
        }
    }
    pub fn save(self, root: &Path, paper: Paper) -> io::Result<()> {
        if self == Self::Daybook {
            return Err(io::Error::other("Daybook requires A4"));
        }
        fs::create_dir_all(root)?;
        fs::write(root.join(self.name()), paper.name())
    }
}

#[test]
fn device_defaults_are_independent() {
    let dir = Job::new().unwrap();
    let second = dir.0.join("other");
    for (surface, paper) in Surface::CHOICES
        .into_iter()
        .zip(Paper::ALL.into_iter().rev())
    {
        surface.save(&dir.0, paper).unwrap();
    }
    for (surface, paper) in Surface::CHOICES
        .into_iter()
        .zip(Paper::ALL.into_iter().rev())
    {
        assert_eq!(surface.read(&dir.0), paper);
        assert_eq!(
            surface.read(&second),
            if surface == Surface::Receipt {
                Paper::A5
            } else {
                Paper::A4
            }
        );
    }
}

#[derive(Default, PartialEq)]
pub struct Document {
    pub title: String,
    pub header: Vec<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub footer: Vec<String>,
}

pub(super) fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Document {
    pub fn html(&self, paper: Paper) -> String {
        let (size, margin, font) = paper.style();
        let mut out = format!(
            r#"<!doctype html><meta charset="utf-8"><title>Shoppi</title>
<style>@page{{size:{size};margin:{margin}mm}}
body{{font:{font}pt/1.35 Arial,sans-serif;margin:0;overflow-wrap:anywhere;color:#111}}
h1{{text-align:center;font-size:1.25em}} p{{margin:.35em 0;white-space:pre-wrap}}
table{{border-collapse:collapse;table-layout:fixed;width:100%;font-variant-numeric:tabular-nums}}
tr,p{{break-inside:avoid}}th,td{{border:1px solid #333;padding:.3em;text-align:left;vertical-align:top;white-space:pre-wrap}}
th,td{{box-sizing:border-box}}th{{font-size:.91em}}
td:last-child,td:nth-last-child(2){{text-align:right}}thead{{display:table-header-group}}
footer{{break-inside:avoid;border-top:2px solid #222;margin-top:.6em}}
</style><h1>{}</h1>"#,
            escaped(&self.title)
        );
        let lines = |values: &[String]| {
            values
                .iter()
                .map(|v| format!("<p>{}</p>", escaped(v)))
                .collect::<String>()
        };
        out += &lines(&self.header);
        if paper.roll() {
            for row in &self.rows {
                let fields: Vec<_> = self
                    .columns
                    .iter()
                    .zip(row)
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect();
                out += &format!("<hr><p>{}</p>", escaped(&fields.join(" · ")));
            }
        } else {
            out += "<table><thead><tr>";
            for col in &self.columns {
                let width = match col.as_str() {
                    "Party / Account" => 16,
                    "Date" if self.columns.len() == 8 => 14,
                    "Particulars" => 18,
                    "HSN/SAC" | "Amount" => 13,
                    "Description" => 24,
                    "Qty" | "Disc." => 7,
                    _ => 0,
                };
                let style = if width > 0 && self.columns.len() == 8 {
                    format!(" style='width:{width}%'")
                } else {
                    String::new()
                };
                out += &format!("<th{style}>{}</th>", escaped(col));
            }
            out += "</tr></thead><tbody>";
            for row in &self.rows {
                out += "<tr>";
                for value in row {
                    out += &format!("<td>{}</td>", escaped(value));
                }
                out += "</tr>";
            }
            out += "</tbody></table>";
        }
        out += "<footer>";
        out += &lines(&self.footer);
        out += "</footer>";
        out
    }
}

// A private, single-job browser profile keeps documents out of browsing history.
// No server, remote fonts, automatic submission or fallback printer.
pub(super) struct Job(pub(super) PathBuf);
impl Drop for Job {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Job {
    pub(super) fn new() -> io::Result<Self> {
        let token = super::uuid().map_err(|_| io::Error::other("No job ID"))?;
        let dir = std::env::temp_dir().join(format!("shoppi-{:032x}", u128::from_be_bytes(token)));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        Ok(Self(dir))
    }
    fn command(&self, html: &str, dialog: bool) -> io::Result<Command> {
        let path = self.0.join("document.html");
        let print = if dialog {
            "<script>onload=()=>{window.print()};onafterprint=()=>window.close()</script>"
        } else {
            ""
        };
        fs::write(&path, format!("{html}{print}"))?;
        #[cfg(windows)]
        let candidates = [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        ];
        #[cfg(not(windows))]
        let candidates = [
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
        ];
        let browser = candidates
            .iter()
            .find(|b| Path::new(b).is_file())
            .ok_or_else(|| io::Error::other("Install Chrome, Chromium or Edge"))?;
        let mut cmd = Command::new(browser);
        cmd.args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-extensions",
            "--disable-component-update",
            "--disable-default-apps",
            "--disable-gpu",
        ])
        .arg(format!(
            "--user-data-dir={}",
            self.0.join("profile").display()
        ))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        if dialog {
            cmd.arg("--disable-print-preview");
        } else {
            cmd.args(["--headless", "--no-pdf-header-footer"])
                .arg(format!(
                    "--print-to-pdf={}",
                    self.0.join("document.pdf").display()
                ));
        }
        cmd.arg(path);
        Ok(cmd)
    }
}

pub fn pdf(html: &str) -> io::Result<Vec<u8>> {
    render_pdf(html, || false)
}

pub(super) fn render_pdf(html: &str, cancelled: impl Fn() -> bool) -> io::Result<Vec<u8>> {
    if cancelled() { return Err(io::ErrorKind::Interrupted.into()); }
    let job = Job::new()?;
    let mut process = job.command(html, false)?.spawn()?;
    let start = std::time::Instant::now();
    while process.try_wait()?.is_none() {
        if cancelled() || start.elapsed().as_secs() > 45 {
            let _ = process.kill();
            let _ = process.wait();
            return Err(io::Error::other("PDF timed out"));
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    let bytes = fs::read(job.0.join("document.pdf"))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(io::Error::other("Invalid PDF"));
    }
    Ok(bytes)
}

#[test]
fn cancelling_system_print_twice_leaves_the_document_available() -> io::Result<()> {
    if std::env::var_os("SHOPPI_PROOF").is_none() {
        return Ok(());
    }
    let _dialog = super::reserve_test_display();
    #[cfg(feature = "encrypted")]
    let html = {
        let (sale, bank) = crate::store::inventory::checkout::document_fixture("mixed")
            .map_err(|e| io::Error::other(e.to_string()))?;
        super::documents::a4(&sale, &bank)
    };
    #[cfg(not(feature = "encrypted"))]
    let html = Document {
        title: "Synthetic invoice INV-61".into(),
        ..Document::default()
    }.html(Paper::A4);
    for _ in 0..2 {
        let job = Job::new()?;
        let mut child = job.command(&html, true)?.spawn()?;
        let result = Command::new("python")
            .arg("tests/cancel_print.py")
            .arg(child.id().to_string())
            .status();
        let _ = child.kill();
        let _ = child.wait();
        assert!(result?.success());
    }
    assert!(pdf(&html)?.starts_with(b"%PDF-"));
    Ok(())
}

pub fn print(html: &str) -> io::Result<()> {
    // Scripted native captures must never launch a browser or touch a queue.
    if std::env::args_os().any(|arg| arg == "--snap" || arg == "--script") {
        return match std::env::var("SHOPPI_PRINT_REPLAY").as_deref() {
            Ok("accepted") => Ok(()),
            Ok("cancelled") => Err(io::ErrorKind::Interrupted.into()),
            _ => Err(io::ErrorKind::NotFound.into()),
        };
    }
    let job = Job::new()?;
    let mut child = job.command(html, true)?.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
        drop(job);
    });
    Ok(())
}
