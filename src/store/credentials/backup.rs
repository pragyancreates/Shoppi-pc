use super::{DENIED, Login, Operation, Result, Session, Store, fs, uuid};
use crate::store::{require_cipher, validate, version};
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;
use zeroize::Zeroizing;

// Domain separation also prevents SQLCipher interpreting a password as a raw key.
fn passphrase(login: Login) -> Zeroizing<String> {
    Zeroizing::new(format!("shoppi-backup-v1:{}", login.1))
}

impl Session {
    pub fn backup(&self, company: u64, login: Login, destination: &Path) -> Result<()> {
        self.backup_with(company, login, destination, false, || {})
    }

    pub(super) fn backup_with(
        &self,
        company: u64,
        login: Login,
        destination: &Path,
        limit_pages: bool,
        before_publish: impl FnOnce(),
    ) -> Result<()> {
        let active = self.authorize(company, Operation::Settings)?;
        let source = Store(active.books.path().ok_or(DENIED)?.into());
        let (mut db, _key, owner) = active.slots.authenticate(&source, login, false)?;
        if !owner {
            return Err(DENIED.into());
        }
        let destination = std::path::absolute(destination)?;
        let parent = destination.parent().ok_or("missing backup directory")?.canonicalize()?;
        let stage = parent.join(format!(".shoppi-{:x?}.partial", uuid()?));
        fs::File::create_new(&stage)?;
        let result = (|| {
            db.execute(
                "ATTACH DATABASE ? AS snapshot KEY ?",
                params![stage.to_str().ok_or("invalid backup path")?, passphrase(login).as_str()],
            )?;
            let tx = db.transaction()?;
            // The first read pins one committed view through the entire export.
            if version(&tx)? != 2 {
                return Err("unsupported company version".into());
            }
            validate(&tx)?;
            tx.query_row("SELECT sqlcipher_export('snapshot')", [], |_| Ok(()))?;
            if limit_pages {
                // SQLite clamps this to the current size. Metadata needs one more page.
                tx.query_row("PRAGMA snapshot.max_page_count=1", [], |_| Ok(()))?;
            }
            tx.execute_batch(
                "PRAGMA snapshot.user_version=2;
                 CREATE TABLE snapshot.backup_info(format INTEGER, company TEXT, owner TEXT) STRICT;",
            )?;
            tx.execute("INSERT INTO snapshot.backup_info VALUES (1,?,?)",
                params![active.slots.company, login.0])?;
            tx.commit()?;
            drop(db);
            Store::verify_backup(&stage, company, login)?;
            fs::File::options().write(true).open(&stage)?.sync_all()?;
            before_publish();
            // A same-directory link publishes atomically and cannot replace a prior copy.
            fs::hard_link(&stage, destination)?;
            #[cfg(unix)]
            fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        let _ = fs::remove_file(stage);
        result
    }
}

impl Store {
    fn verify_backup(path: &Path, company: u64, login: Login) -> Result<Connection> {
        require_cipher()?;
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.pragma_update(None, "key", passphrase(login).as_str())?;
        db.execute_batch("PRAGMA cipher_log_level=NONE; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;")?;
        if version(&db)? != 2 || !db.prepare(
            "SELECT 1 FROM backup_info WHERE format=1 AND company=? AND owner=?"
        )?.exists(params![company.to_string(), login.0])? {
            return Err(DENIED.into());
        }
        validate(&db)?;
        Ok(db)
    }

    pub fn read_backup(path: &Path, company: u64, login: Login) -> Result<Vec<(String, i64)>> {
        let db = Self::verify_backup(path, company, login)?;
        let mut query = db.prepare("SELECT id,grand_total FROM invoices WHERE company_id=? ORDER BY id")?;
        let rows = query.query_map([company.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
