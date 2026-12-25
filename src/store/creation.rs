use super::{Key, Path, PathBuf, Result, Store, fs, uuid};
use zeroize::Zeroizing;

pub struct PendingCompany {
    staging: PathBuf,
    companies: PathBuf,
    id: u64,
    seed: Zeroizing<Key>,
}

impl Store {
    pub fn prepare(root: &Path, label: &str, owner: (&str, &str)) -> Result<PendingCompany> {
        let label = label.trim();
        if !root.is_absolute() || label.is_empty() || label.chars().any(char::is_control) {
            return Err("invalid company".into());
        }
        let nonce = u128::from_be_bytes(uuid()?);
        let id = (nonce as u64) & i64::MAX as u64;
        let home = root.join("Shoppi");
        let companies = home.join("companies");
        fs::create_dir_all(&companies)?;
        let staging = home.join(format!("setup-{nonce:x}"));
        fs::create_dir(&staging)?;
        let mut pending = PendingCompany {
            staging, companies, id, seed: Zeroizing::new([0; 32]),
        };
        let store = Store::new(&pending.staging, id)?;
        pending.seed = store.setup(owner)?;
        store.unlock(owner)?.begin_setup(id)?;
        fs::write(store.0.with_file_name("display-name.txt"), label)?;
        Ok(pending)
    }
}

impl PendingCompany {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn key(&self) -> &Key {
        &self.seed
    }

    // Keep incomplete books invisible even if setup is interrupted.
    pub fn confirm(&mut self) -> Result<()> {
        let name = self.id.to_string();
        let target = self.companies.join(&name);
        if target.try_exists()? {
            return Err("company already exists".into());
        }
        fs::rename(self.staging.join("Shoppi/companies").join(name), target)?;
        Ok(())
    }
}

impl Drop for PendingCompany {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.staging);
    }
}
