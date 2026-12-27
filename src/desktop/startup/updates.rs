#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn postponing_keeps_the_company_picker_available() {
        let mut state = Startup::launch(Ok(vec![super::super::Company {
            id: 10, label: "North".into(),
        }]));
        state.updates.offer = Some(Offer { version:"0.1.1".into(), size:10, digest:String::new() });
        let mut rt = rune::Runtime::new(state, super::super::view, (1280., 960.), rune::Env::new(false, 1.));
        rt.frame(0.1);
        let tree = rt.accessibility_tree();
        for name in ["Install", "Later"] {
            assert!(tree.nodes.iter().any(|(_, node)| node.label() == Some(name)));
        }
        rt.click("later-update");
        rt.frame(0.1);
        assert!(!rt.accessibility_tree().nodes.iter().any(|(_, n)| n.label() == Some("Install")));
        rt.click("company-0");
        rt.frame(0.1);
        assert!(rt.accessibility_tree().nodes.iter().any(|(_, n)| n.label() == Some("Username")));
    }

    #[cfg(not(windows))]
    #[test]
    fn appimage_replacement_preserves_the_previous_file() {
        let root = std::env::temp_dir().join(unique().unwrap());
        fs::create_dir(&root).unwrap();
        let image = root.join("Shoppi.AppImage");
        fs::write(&image, b"old").unwrap();
        replace_image(&image, b"new").unwrap();
        assert_eq!(fs::read(&image).unwrap(), b"new");
        let previous = fs::read_dir(&root).unwrap().map(|e| e.unwrap().path())
            .find(|path| path != &image).unwrap();
        assert_eq!(fs::read(previous).unwrap(), b"old");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_newer_signed_release_can_replace_the_package() {
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let public = key.public_key().as_ref();
        let body = b"complete test package";
        let signed = |version: &str| {
            let message = format!("{PLATFORM} {version} {} {:x}", body.len(), Sha256::digest(body));
            format!("{message} {}", STANDARD.encode(key.sign(message.as_bytes()))).into_bytes()
        };
        let notice = signed("0.1.1");
        let encoded = STANDARD.encode(public);
        assert!(check(&encoded, |_, _| None).is_none());
        let offer = check(&encoded, |url, limit| {
            assert_eq!(url, format!("{FEED}/latest/download/{PLATFORM}.txt"));
            assert_eq!(limit, 1024);
            Some(notice.clone())
        }).unwrap();
        assert!(offer.download(|_, _| None).is_none());
        assert!(offer.download(|url, limit| {
            assert!(url.starts_with(&format!("{FEED}/download/v0.1.1/Shoppi-0.1.1.")));
            assert_eq!(limit, body.len());
            Some(body[..4].to_vec())
        }).is_none());
        assert!(offer.accepts(body));
        assert!(!offer.accepts(b"complete"));
        assert!(!offer.accepts(b"modified test package"));
        assert!(verify(&signed("0.1.0"), public).is_none());
        assert!(verify(&signed("0.0.9"), public).is_none());
        assert!(verify(&notice, &[0; 32]).is_none());
        let mut tampered = notice;
        tampered[0] ^= 1;
        assert!(verify(&tampered, public).is_none());
    }
}

use super::{El, Startup, Tx, caption, onboarding::button, theme};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::signature;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path, process::Command, sync::mpsc, thread};

#[cfg(windows)]
const PLATFORM: &str = "windows-x64";
#[cfg(not(windows))]
const PLATFORM: &str = "linux-x64";
const FEED: &str = "https://github.com/pragyancreates/Shoppi-pc/releases";
const MAX_BYTES: usize = 256 * 1024 * 1024;

struct Offer {
    version: String,
    size: usize,
    digest: String,
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if part != n.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}

fn verify(bytes: &[u8], public: &[u8]) -> Option<Offer> {
    let (message, sig) = std::str::from_utf8(bytes).ok()?.trim().rsplit_once(' ')?;
    signature::UnparsedPublicKey::new(&signature::ED25519, public)
        .verify(message.as_bytes(), &STANDARD.decode(sig).ok()?).ok()?;
    let mut fields = message.split(' ');
    if fields.next()? != PLATFORM {
        return None;
    }
    let tag = fields.next()?;
    let size = fields.next()?.parse().ok()?;
    let digest = fields.next()?;
    if fields.next().is_some() || digest.len() != 64 || !(1..=MAX_BYTES).contains(&size)
        || version(tag)? <= version(env!("CARGO_PKG_VERSION"))? {
        return None;
    }
    Some(Offer { version: tag.into(), size, digest: digest.into() })
}

// No session headers, config file, cookies or company-dependent parameters.
fn fetch(url: &str, limit: usize) -> Option<Vec<u8>> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("C:\\Windows\\System32\\curl.exe");
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut command = Command::new("/usr/bin/curl");
    let output = command.args(["-q", "--fail", "--silent", "--location", "--proto", "=https",
        "--proto-redir", "=https", "--connect-timeout", "5", "--max-time", "120",
        "--max-filesize", &limit.to_string(), url]).output().ok()?;
    (output.status.success() && output.stdout.len() <= limit).then_some(output.stdout)
}

type Download = Option<Vec<u8>>;

fn check(key: &str, get: impl FnOnce(&str, usize) -> Download) -> Option<Offer> {
    let public = STANDARD.decode(key).ok()?;
    verify(&get(&format!("{FEED}/latest/download/{PLATFORM}.txt"), 1024)?, &public)
}

impl Offer {
    fn accepts(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && format!("{:x}", Sha256::digest(bytes)) == self.digest
    }

    fn download(&self, get: impl FnOnce(&str, usize) -> Download) -> Download {
        let tag = &self.version;
        let ext = if cfg!(windows) { "exe" } else { "AppImage" };
        let url = format!("{FEED}/download/v{tag}/Shoppi-{tag}.{ext}");
        get(&url, self.size).filter(|bytes| self.accepts(bytes))
    }

    fn install(&self) -> Option<&'static str> {
        let bytes = self.download(fetch)?;
        #[cfg(windows)]
        {
            let dir = super::Store::local_root().ok()?.join("Shoppi/updates");
            fs::create_dir_all(&dir).ok()?;
            let path = dir.join(format!("Shoppi-{}-{}.exe", self.version, unique()?));
            write_file(&path, &bytes)?;
            Command::new(path).spawn().ok()?;
            Some("Installer started. Close Shoppi when prompted.")
        }
        #[cfg(not(windows))]
        {
            let path = std::path::PathBuf::from(std::env::var_os("APPIMAGE")?);
            replace_image(&path, &bytes)?;
            Some("Update installed. Restart Shoppi when ready.")
        }
    }
}

fn unique() -> Option<String> {
    Some(format!("{:032x}", u128::from_be_bytes(crate::store::uuid().ok()?)))
}

fn write_file(path: &Path, bytes: &[u8]) -> Option<()> {
    let mut file = fs::File::create_new(path).ok()?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return None;
    }
    Some(())
}

#[cfg(not(windows))]
fn replace_image(path: &Path, bytes: &[u8]) -> Option<()> {
    use std::os::unix::fs::PermissionsExt;
    if !path.is_absolute() || path.is_symlink() || !path.is_file()
        || path.extension()? != "AppImage" {
        return None;
    }
    let id = unique()?;
    let tmp = path.with_extension(format!("{id}.part"));
    let backup = path.with_extension(format!("{id}.previous.AppImage"));
    write_file(&tmp, bytes)?;
    let result = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
        .and_then(|_| fs::hard_link(path, backup))
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.ok()
}

enum Response {
    Checked(Option<Offer>),
    Installed(Option<&'static str>),
}

#[derive(Default)]
pub(super) struct State {
    next: f64,
    pending: Option<mpsc::Receiver<Response>>,
    offer: Option<Offer>,
    notice: Option<&'static str>,
    later: bool,
}

impl State {
    fn start(&mut self, task: impl FnOnce() -> Response + Send + 'static) {
        let (send, receive) = mpsc::channel();
        self.pending = Some(receive);
        thread::spawn(move || { let _ = send.send(task()); });
    }

    pub(super) fn poll(&mut self, tx: &mut Tx) -> bool {
        if std::env::var_os("SHOPPI_OFFLINE").is_some() {
            return false;
        }
        let Some(key) = option_env!("SHOPPI_UPDATE_KEY") else { return false };
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    tx.wake_at(tx.clock() + 0.5);
                    return false;
                }
                Ok(Response::Checked(offer)) => self.offer = offer,
                Ok(Response::Installed(result)) => {
                    self.notice = Some(result.unwrap_or("Update failed. Keep using Shoppi and retry later."));
                    self.later = true;
                }
                Err(_) => (),
            }
            self.pending = None;
            self.next = tx.clock() + 3600.;
            tx.wake_at(self.next);
            return true;
        }
        if !self.later && self.offer.is_none() && tx.clock() >= self.next {
            self.start(move || Response::Checked(check(key, fetch)));
            tx.wake_at(tx.clock() + 0.5);
        }
        false
    }

    pub(super) fn view(&self, mut el: El, p: &theme::Palette) -> El {
        if let Some(notice) = self.notice {
            el = el.child(caption(notice).wrap());
        }
        if let Some(offer) = &self.offer {
            el = el.child(caption(format!("Shoppi {} is available", offer.version)))
                .child(button(p, "install-update", "Install", |s: &mut Startup, tx| {
                    if let Some(offer) = s.updates.offer.take() {
                        s.updates.notice = Some("Downloading and verifying the update…");
                        s.updates.start(move || Response::Installed(offer.install()));
                        tx.wake_at(tx.clock() + 0.5);
                    }
                }))
                .child(button(p, "later-update", "Later", |s, _| {
                    s.updates.offer = None;
                    s.updates.later = true;
                }));
        }
        el
    }
}
