use std::{fs, io::{self, Write}, path::{Path, PathBuf}};

pub struct Preference {
    path: Option<PathBuf>,
    saved: u8,
    edit: Option<Edit>,
}

struct Edit {
    pending: u8,
    drag_origin: Option<u8>,
}

pub enum Action {
    Activate,
    Slower,
    Faster,
    First,
    Last,
    Commit,
    Escape,
    StartDrag(u8),
    Drag(u8),
    Release(u8),
    CancelDrag,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignored,
    Editing,
    Closed,
    Saved,
    Failed,
}

impl Preference {
    pub fn load() -> Self {
        Self::from_path(crate::store::Store::local_root().ok()
            .map(|root| root.join("Shoppi/motion-speed")))
    }

    pub fn from_path(path: Option<PathBuf>) -> Self {
        let saved = match path.as_ref().and_then(|p| fs::read(p).ok()).as_deref() {
            Some([digit @ b'1'..=b'4']) => *digit - b'0',
            _ => 1,
        };
        Self { path, saved, edit: None }
    }

    pub fn rate(&self) -> u8 {
        self.saved
    }

    pub(super) fn pending(&self) -> Option<u8> {
        self.edit.as_ref().map(|edit| edit.pending)
    }

    pub fn discard(&mut self) {
        self.edit = None;
    }

    pub(super) fn apply(&mut self, action: Action) -> Outcome {
        use Action::*;
        let Some(edit) = &mut self.edit else {
            if !matches!(action, Activate) { return Outcome::Ignored; }
            self.edit = Some(Edit { pending: self.saved, drag_origin: None });
            return Outcome::Editing;
        };
        match action {
            Slower => edit.pending = (edit.pending - 1).max(1),
            Faster => edit.pending = (edit.pending + 1).min(4),
            First => edit.pending = 1,
            Last => edit.pending = 4,
            StartDrag(rate) => {
                edit.drag_origin.get_or_insert(edit.pending);
                edit.pending = rate.clamp(1, 4);
            }
            Drag(_) | Release(_) if edit.drag_origin.is_none() => return Outcome::Ignored,
            Drag(rate) => edit.pending = rate.clamp(1, 4),
            CancelDrag | Escape => {
                if let Some(origin) = edit.drag_origin.take() {
                    edit.pending = origin;
                } else if matches!(action, Escape) {
                    self.discard();
                    return Outcome::Closed;
                } else {
                    return Outcome::Ignored;
                }
            }
            Release(rate) => {
                edit.pending = rate.clamp(1, 4);
                return self.commit();
            }
            Activate | Commit => return self.commit(),
        }
        Outcome::Editing
    }

    fn commit(&mut self) -> Outcome {
        let Some(edit) = self.edit.take() else { return Outcome::Ignored };
        if edit.pending == self.saved { return Outcome::Closed; }
        let Some(path) = &self.path else { return Outcome::Failed };
        if save(path, edit.pending).is_err() { return Outcome::Failed; }
        self.saved = edit.pending;
        Outcome::Saved
    }
}

// A failed write must leave the previous single-byte preference readable.
fn save(path: &Path, rate: u8) -> io::Result<()> {
    let id = u128::from_be_bytes(crate::store::uuid().map_err(|_| io::Error::other("temporary file name"))?);
    let temp = path.with_extension(format!("{id:x}.tmp"));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(&[b'0' + rate]).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| fs::rename(&temp, path));
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Outcome::*, *};

    fn path() -> PathBuf {
        std::env::temp_dir().join(format!("speed-{:x?}", crate::store::uuid().unwrap()))
    }

    #[test]
    fn missing_or_invalid_preferences_default_without_rewriting() {
        let file = path();
        let mut speed = Preference::from_path(Some(file.clone()));
        speed.apply(Activate);
        assert_eq!(speed.pending(), Some(1));
        assert_eq!(speed.apply(Commit), Closed);
        assert!(!file.exists());
        for bytes in [b"3.5".as_slice(), b"0", b"5", b"2\n", b""] {
            fs::write(&file, bytes).unwrap();
            let mut speed = Preference::from_path(Some(file.clone()));
            speed.apply(Activate);
            assert_eq!(speed.pending(), Some(1));
            assert_eq!(speed.apply(Activate), Closed);
            assert_eq!(fs::read(&file).unwrap(), bytes);
        }
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn failed_completion_closes_once_and_retains_the_device_rate() {
        let root = path();
        let file = root.join("motion-speed");
        fs::create_dir(&root).unwrap();
        fs::write(&file, b"3").unwrap();
        let mut speed = Preference::from_path(Some(file.clone()));
        let offline = root.with_extension("offline");
        fs::rename(&root, &offline).unwrap();
        for finish in [Commit, Activate, Release(1)] {
            speed.apply(Activate);
            assert_eq!(speed.pending(), Some(3));
            speed.apply(First);
            if matches!(finish, Release(_)) { speed.apply(StartDrag(2)); }
            assert_eq!(speed.apply(finish), Failed);
            assert_eq!(speed.rate(), 3);
            assert_eq!(speed.apply(Commit), Ignored);
            assert_eq!(speed.apply(Release(4)), Ignored);
        }
        fs::rename(offline, &root).unwrap();
        assert_eq!(Preference::from_path(Some(file.clone())).rate(), 3);
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn cancelled_drag_restores_the_keyboard_choice_until_commit_or_discard() {
        let file = path();
        let mut speed = Preference::from_path(Some(file.clone()));
        for cancel in [Escape, CancelDrag] {
            speed.apply(Activate);
            speed.apply(Faster);
            speed.apply(StartDrag(3));
            speed.apply(Drag(9));
            assert_eq!(speed.pending(), Some(4));
            assert_eq!(speed.rate(), 1);
            assert_eq!(speed.apply(cancel), Editing);
            assert_eq!(speed.apply(Release(4)), Ignored);
            assert_eq!(speed.pending(), Some(2));
            assert_eq!(speed.apply(Escape), Closed);
            assert!(!file.exists());
        }
        speed.apply(Activate);
        speed.apply(StartDrag(0));
        assert_eq!(speed.pending(), Some(1));
        assert_eq!(speed.apply(Release(3)), Saved);
        assert_eq!(speed.apply(Release(4)), Ignored);
        assert_eq!(speed.apply(Commit), Ignored);
        assert_eq!(Preference::from_path(Some(file.clone())).rate(), 3);
        fs::remove_file(file).unwrap();
    }
}
