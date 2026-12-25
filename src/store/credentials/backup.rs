use super::{DENIED, Login, Operation, Result, Session, Store, fs, uuid};
use crate::store::{require_cipher, validate, version};
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;
use zeroize::Zeroizing;

// Domain separation also prevents SQLCipher interpreting a password as a raw key.
fn passphrase(login: Login) -> Zeroizing<String> {
    Zeroizing::new(format!("shoppi-backup-v1:{}", login.1))
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn inconsistent_authenticated_backups_leave_the_destination_available() -> Result<()> {
    let root = std::env::temp_dir().join(format!("restore-{:x?}", uuid()?));
    let owner = ("owner", "synthetic restore fixture");
    let file = root.join("saved.shoppi");
    let store = Store::new(&root, 10)?;
    store.setup(owner)?;
    let mut session = store.unlock(owner)?;
    session.set_timeout(10, 30)?;
    session.post(10, &super::sales::example())?;
    session.backup(10, owner, &file)?;
    drop(session);
    let target = root.join("replacement");
    for change in [
        "UPDATE stock_issues SET units=3",
        "UPDATE sales SET collected=3599",
        "UPDATE invoices SET grand_total=23601",
        "UPDATE invoice_items SET invoice_id='missing'",
        "UPDATE backup_info SET format=2",
        "PRAGMA user_version=3",
        "UPDATE backup_info SET company='11'",
    ] {
        let bad = root.join("bad.shoppi");
        fs::copy(&file, &bad)?;
        let db = Connection::open(&bad)?;
        db.pragma_update(None, "key", passphrase(owner).as_str())?;
        db.execute_batch("PRAGMA foreign_keys=OFF")?;
        db.execute_batch(change)?;
        drop(db);
        assert!(Store::restore(&target, 10, owner, &bad).is_err(), "{change}");
        assert!(!target.join("Shoppi/companies/10").try_exists()?);
    }
    assert!(Store::restore(&target, 10, ("owner", "wrong"), &file).is_err());
    Store::restore(&target, 10, owner, &file)?;
    assert_eq!(Store::new(&target, 10)?.unlock(owner)?.timeout(10)?, 30);
    fs::remove_dir_all(root)?;
    Ok(())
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
        let source = Store(active.books.path().ok_or(DENIED)?.into(), Default::default());
        let (mut db, _key, owner) = active.slots.authenticate(&source, login, false)?;
        if owner != super::Access::Owner {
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
    /// Publish a fresh company only after reopening the staged books as the owner.
    pub fn restore(root: &Path, company: u64, login: Login, path: &Path) -> Result<()> {
        if !root.is_absolute() {
            return Err("absolute data directory required".into());
        }
        let source = Self::verify_backup(path, company, login)?;
        let tables: String = source.query_row(
            "SELECT group_concat(name, ',') FROM
             (SELECT name FROM sqlite_schema WHERE type='table' AND name!='inactivity' ORDER BY name)",
            [], |r| r.get(0),
        )?;
        let has_timeout = source.table_exists(None, "inactivity")?;
        let has_sales = match tables.as_str() {
            "backup_info,invoice_items,invoices" |
            "backup_info,invoice_items,invoices,recovery_recipient" => false,
            "backup_info,invoice_items,invoices,sales,stock_issues" |
            "backup_info,invoice_items,invoices,recovery_recipient,sales,stock_issues" => true,
            _ => return Err("unsupported backup tables".into()),
        };
        let parent = root.join("Shoppi/companies");
        let destination = parent.join(company.to_string());
        if destination.try_exists()? {
            return Err("company already exists".into());
        }
        fs::create_dir_all(&parent)?;
        let stage = parent.join(format!(".restore-{:x?}", uuid()?));
        fs::create_dir(&stage)?;
        let result = (|| {
            let store = Self::new(&stage, company)?;
            let public = super::recovery::recipient(&source, &company.to_string(), login.0)?;
            store.initialize_owner(login, public)?;
            let mut session = store.unlock(login)?;
            if has_timeout {
                session.set_timeout(company, super::read_timeout(&source)?)?;
            }
            let books = &session.authorize(company, Operation::Settings)?.books;
            let tx = books.unchecked_transaction()?;
            tx.execute_batch(super::sales::SCHEMA)?;
            // Copy values only. Never install schema or triggers supplied by a backup.
            for (table, fields) in [
                ("invoices", "company_id,id,grand_total"),
                ("invoice_items", "company_id,id,invoice_id,quantity"),
                ("sales", "company_id,invoice_id,number,buyer,collected,request"),
                ("stock_issues", "company_id,item_id,product,units"),
            ] {
                if !has_sales && matches!(table, "sales" | "stock_issues") {
                    continue;
                }
                let mut query = source.prepare(&format!("SELECT {fields} FROM {table}"))?;
                let count = query.column_count();
                let placeholders = vec!["?"; count].join(",");
                let mut insert = tx.prepare(&format!("INSERT INTO {table} VALUES ({placeholders})"))?;
                let mut rows = query.query([])?;
                while let Some(row) = rows.next()? {
                    if row.get::<_, String>(0)? != company.to_string() {
                        return Err(DENIED.into());
                    }
                    let values = (0..count)
                        .map(|i| row.get::<_, rusqlite::types::Value>(i))
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    insert.execute(rusqlite::params_from_iter(values))?;
                }
            }
            tx.commit()?;
            drop(session);
            let reopened = store.unlock(login)?;
            let books = &reopened.authorize(company, Operation::Settings)?.books;
            validate(books)?;
            super::sales::reconcile_sales(books)?;
            drop(reopened);
            fs::rename(store.0.parent().ok_or(DENIED)?, destination)?;
            #[cfg(unix)]
            fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        let _ = fs::remove_dir_all(stage);
        result
    }

    fn verify_backup(path: &Path, company: u64, login: Login) -> Result<Connection> {
        require_cipher()?;
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.pragma_update(None, "key", passphrase(login).as_str())?;
        db.execute_batch("PRAGMA cipher_log_level=NONE; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;")?;
        db.execute_batch("BEGIN")?;
        if version(&db)? != 2 || !db.prepare(
            "SELECT 1 FROM backup_info WHERE format=1 AND company=? AND owner=?
             AND (SELECT count(*) FROM backup_info)=1"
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
