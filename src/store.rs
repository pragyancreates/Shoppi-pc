use rusqlite::{Connection, OpenFlags};
use std::{error::Error, fs, path::{Path, PathBuf}};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Key = [u8; 32];

const BASE: &str = "
    CREATE TABLE invoices(
        company_id TEXT, id TEXT, grand_total INTEGER NOT NULL,
        PRIMARY KEY(company_id,id)
    ) STRICT;
    CREATE TABLE invoice_items(
        company_id TEXT, id TEXT, invoice_id TEXT NOT NULL, quantity TEXT NOT NULL,
        PRIMARY KEY(company_id,id),
        FOREIGN KEY(company_id,invoice_id) REFERENCES invoices(company_id,id)
    ) STRICT;";
const UPGRADE: &str = "
    CREATE INDEX items_by_invoice ON invoice_items(company_id,invoice_id);
    PRAGMA user_version=2;";

pub struct Store(PathBuf);

impl Store {
    /// The caller supplies the installation's per-user local data directory.
    pub fn new(root: &Path, company: u64) -> Result<Self> {
        if !root.is_absolute() {
            return Err("absolute data directory required".into());
        }
        let dir = root.join("Shoppi").join("companies").join(company.to_string());
        fs::create_dir_all(&dir)?;
        let dir = dir.canonicalize()?;
        let exe = std::env::current_exe()?.canonicalize()?;
        if dir.starts_with(exe.parent().ok_or("missing package directory")?) {
            return Err("company data inside package".into());
        }
        Ok(Self(dir.join("books.db")))
    }

    pub fn create(&self, key: &Key) -> Result<Connection> {
        self.initialize(key, UPGRADE)
    }

    fn initialize(&self, key: &Key, version_sql: &str) -> Result<Connection> {
        require_cipher()?;
        fs::File::create_new(&self.0)?;
        let mut db = connect(&self.0, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction()?;
        tx.execute_batch(BASE)?;
        tx.execute_batch(version_sql)?;
        tx.commit()?;
        Ok(db)
    }

    pub fn open(&self, key: &Key) -> Result<Connection> {
        require_cipher()?;
        let db = connect(&self.0, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        if version(&db)? != 2 {
            return Err("unsupported company version".into());
        }
        Ok(db)
    }
}

fn require_cipher() -> Result<()> {
    let db = Connection::open_in_memory()?;
    let cipher: String = db.query_row("PRAGMA cipher_version", [], |r| r.get(0))?;
    if cipher.is_empty() {
        return Err("SQLCipher required".into());
    }
    Ok(())
}

fn connect(path: &Path, key: &Key, flags: OpenFlags) -> Result<Connection> {
    use std::fmt::Write;
    let mut raw = String::from("x'");
    for byte in key {
        write!(raw, "{byte:02x}")?;
    }
    raw.push('\'');
    let db = Connection::open_with_flags(path, flags)?;
    db.pragma_update(None, "key", raw)?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    Ok(db)
}

fn version(db: &Connection) -> Result<i32> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

#[cfg(all(test, feature = "encrypted"))]
mod tests {
    use super::*;

    #[test]
    fn reopen_requires_the_company_key() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shoppi-{}", std::process::id()));
        let store = Store::new(&root, 1)?;
        drop(store.create(&[1; 32])?);
        assert!(store.create(&[2; 32]).is_err());
        assert!(store.open(&[2; 32]).is_err());
        let db = store.open(&[1; 32])?;
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?, 2);
        drop(db);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
