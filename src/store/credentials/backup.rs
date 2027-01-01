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
    let draft = super::inventory::draft::Draft {
        submission: uuid()?,
        ..Default::default()
    };
    session.autosave(10, &draft)?;
    session.alert(10, super::inventory::planning::Action::Preferences(4))?;
    let clerk = ("clerk", "synthetic clerk");
    session.manage(10, super::StaffChange::Create(clerk, super::Role::Inventor))?;
    store.unlock(clerk)?.autosave(
        10,
        &super::inventory::draft::Draft {
            submission: uuid()?,
            ..Default::default()
        },
    )?;
    session.backup(10, owner, &file)?;
    drop(session);
    let target = root.join("replacement");
    for change in [
        "UPDATE stock_issues SET units=3",
        "UPDATE sales SET collected=3599",
        "UPDATE invoices SET grand_total=23601",
        "UPDATE invoice_items SET invoice_id='missing'",
        "UPDATE backup_info SET format=3",
        "UPDATE backup_info SET cashier=randomblob(16)",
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
        assert!(
            Store::restore(&target, 10, owner, &bad).is_err(),
            "{change}"
        );
        assert!(!target.join("Shoppi/companies/10").try_exists()?);
    }
    assert!(Store::restore(&target, 10, ("owner", "wrong"), &file).is_err());
    Store::restore(&target, 10, owner, &file)?;
    let restored = Store::new(&target, 10)?.unlock(owner)?;
    assert_eq!(restored.timeout(10)?, 30);
    assert_eq!(restored.recover(10)?.unwrap().submission, draft.submission);
    assert_eq!(restored.inbox(10)?.muted, 4);
    restored.manage(10, super::StaffChange::Create(clerk, super::Role::Inventor))?;
    drop(restored);
    assert!(
        Store::new(&target, 10)?
            .unlock(clerk)?
            .recover(10)?
            .is_none()
    );
    assert!(Store::restore(&target, 10, owner, &file).is_err());
    let db = Connection::open(&file)?;
    db.pragma_update(None, "key", passphrase(owner).as_str())?;
    db.execute_batch("ALTER TABLE backup_info DROP COLUMN cashier; ALTER TABLE backup_info DROP COLUMN binding; UPDATE backup_info SET format=1")?;
    drop(db);
    let legacy = root.join("legacy");
    Store::restore(&legacy, 10, owner, &file)?;
    assert!(
        Store::new(&legacy, 10)?
            .unlock(owner)?
            .recover(10)?
            .is_none()
    );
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
        let source = Store(
            active.books.path().ok_or(DENIED)?.into(),
            Default::default(),
        );
        let (mut db, _key, owner) = active.slots.authenticate(&source, login, false)?;
        if owner != super::Access::Owner || active.name != login.0 {
            return Err(DENIED.into());
        }
        let destination = std::path::absolute(destination)?;
        let parent = destination
            .parent()
            .ok_or("missing backup directory")?
            .canonicalize()?;
        let stage = parent.join(format!(".shoppi-{:x?}.partial", uuid()?));
        fs::File::create_new(&stage)?;
        let result = (|| {
            db.execute(
                "ATTACH DATABASE ? AS snapshot KEY ?",
                params![
                    stage.to_str().ok_or("invalid backup path")?,
                    passphrase(login).as_str()
                ],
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
                 CREATE TABLE snapshot.backup_info(format INTEGER, company TEXT, owner TEXT, cashier BLOB, binding BLOB) STRICT;",
            )?;
            tx.execute(
                "INSERT INTO snapshot.backup_info VALUES (2,?,?,?,?)",
                params![
                    active.slots.company,
                    login.0,
                    active.account.as_slice(),
                    owner_binding(company, login.0, &active.account)
                ],
            )?;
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
            if source.table_exists(None, "inactivity")? {
                session.set_timeout(company, super::read_timeout(&source)?)?;
            }
            let active = session.authorize(company, Operation::Settings)?;
            let books = &active.books;
            let tx = books.unchecked_transaction()?;
            copy_business(&source, &tx, company)?;
            if let Some(previous) = backup_owner(&source, company, login.0)? {
                for table in ["invoice_drafts", "pending_receipts", "alert_state"] {
                    if tx.table_exists(None, table)? {
                        tx.execute(
                            &format!("UPDATE {table} SET account=? WHERE account=?"),
                            params![active.account.as_slice(), previous.as_slice()],
                        )?;
                    }
                }
            } else {
                eprintln!(
                    "Legacy backup. Posted books can be restored, but personal drafts, confirmations and alerts are unavailable."
                );
            }
            tx.commit()?;
            drop(session);
            let reopened = store.unlock(login)?;
            let books = &reopened.authorize(company, Operation::Settings)?.books;
            validate(books)?;
            reconcile(books)?;
            drop(reopened);
            fs::rename(store.0.parent().ok_or(DENIED)?, destination)?;
            #[cfg(unix)]
            fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        let _ = fs::remove_dir_all(stage);
        result
    }

    pub(super) fn verify_backup(path: &Path, company: u64, login: Login) -> Result<Connection> {
        require_cipher()?;
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.pragma_update(None, "key", passphrase(login).as_str())?;
        db.execute_batch(
            "PRAGMA cipher_log_level=NONE; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
        )?;
        db.execute_batch("BEGIN")?;
        if version(&db)? != 2
            || !db
                .prepare(
                    "SELECT 1 FROM backup_info WHERE format IN (1,2) AND company=? AND owner=?
             AND (SELECT count(*) FROM backup_info)=1",
                )?
                .exists(params![company.to_string(), login.0])?
        {
            return Err(DENIED.into());
        }
        backup_owner(&db, company, login.0)?;
        validate(&db)?;
        Ok(db)
    }

    pub fn read_backup(path: &Path, company: u64, login: Login) -> Result<Vec<(String, i64)>> {
        let db = Self::verify_backup(path, company, login)?;
        let mut query =
            db.prepare("SELECT id,grand_total FROM invoices WHERE company_id=? ORDER BY id")?;
        let rows = query.query_map([company.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

// The v1 allowlist contains application DDL only. Never execute backup-provided SQL.
pub(super) const LEGACY_MOVEMENTS: [&str; 6] =
    ["company", "item", "delta", "reason", "actor", "created"];
pub(super) const LEGACY_DDL: &str =
    "CREATE TABLE adjustments(company TEXT,item TEXT,delta INTEGER NOT NULL,reason TEXT NOT NULL,
 actor TEXT NOT NULL,created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
 FOREIGN KEY(company,item) REFERENCES balances(company,item)) STRICT";
const TABLES: &str = include_str!("restore.sql");

pub(super) fn known_table(name: &str) -> Option<&'static str> {
    TABLES.split_terminator(';').find(|stmt| {
        stmt.split_once('(')
            .and_then(|(head, _)| head.split_whitespace().last())
            == Some(name)
    })
}

fn copy_business(source: &Connection, db: &Connection, company: u64) -> Result<()> {
    let owner = company.to_string();
    db.execute_batch("PRAGMA defer_foreign_keys=ON")?;
    db.execute_batch(super::sales::SCHEMA)?;
    let mut names =
        source.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")?;
    let mut tables = Vec::new();
    // Deferred constraints still require every parent table at statement preparation.
    for name in names.query_map([], |row| row.get::<_, String>(0))? {
        let name = name?;
        match name.as_str() {
            "inactivity" | "recovery_recipient" | "backup_info" => continue,
            "invoices" | "invoice_items" | "sales" | "stock_issues" => (),
            _ => {
                let ddl = if name == "adjustments"
                    && source.prepare("SELECT * FROM adjustments")?.column_names()
                        == LEGACY_MOVEMENTS
                {
                    LEGACY_DDL
                } else {
                    known_table(&name).ok_or("unsupported backup table")?
                };
                db.execute_batch(ddl)?;
            }
        }
        tables.push(name);
    }
    for name in tables {
        let mut query = source.prepare(&format!("SELECT * FROM {name} ORDER BY rowid"))?;
        let target = db.prepare(&format!("SELECT * FROM {name} LIMIT 0"))?;
        if query.column_names() != target.column_names() {
            return Err("unsupported backup columns".into());
        }
        let scope = target
            .column_names()
            .iter()
            .position(|s| matches!(*s, "company" | "company_id"));
        let count = target.column_count();
        let placeholders = vec!["?"; count].join(",");
        let mut insert = db.prepare(&format!("INSERT INTO {name} VALUES ({placeholders})"))?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(i) = scope
                && row.get::<_, String>(i)? != owner
            {
                return Err(DENIED.into());
            }
            let values = (0..count)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            insert.execute(rusqlite::params_from_iter(values))?;
        }
    }
    if db.table_exists(None, "stock_items")? {
        db.execute_batch(
            "CREATE UNIQUE INDEX item_barcode ON stock_items(company_id,barcode) WHERE barcode<>'';
            CREATE INDEX item_order ON stock_items(company_id,archived,name COLLATE NOCASE,id);",
        )?;
    }
    if db.table_exists(None, "suppliers")? {
        db.execute_batch(
            "CREATE TRIGGER preserve_supplier BEFORE DELETE ON suppliers
            BEGIN SELECT RAISE(ABORT,'Deactivate suppliers to preserve history'); END;",
        )?;
    }
    if db.table_exists(None, "deleted_invoices")? {
        db.execute_batch("CREATE TRIGGER prevent_reposting BEFORE INSERT ON invoices
            WHEN EXISTS(SELECT 1 FROM deleted_invoices WHERE company=new.company_id AND invoice=new.id)
            BEGIN SELECT RAISE(ABORT,'Sale already deleted'); END;")?;
    }
    if db.table_exists(None, "receipt_allocations")? {
        db.execute_batch(
            "CREATE INDEX receipt_due ON receipt_allocations(company,buyer,invoice);",
        )?;
    }
    Ok(())
}

pub(super) fn reconcile(db: &Connection) -> Result<()> {
    if db.table_exists(None,"purchase_suppliers")? && db.prepare(
        "SELECT 1 FROM purchase_suppliers p LEFT JOIN suppliers s ON s.company=p.company AND s.id=p.supplier
        LEFT JOIN reference_vouchers v ON v.company=p.company AND v.id=p.voucher AND v.kind='Purchase'
        WHERE s.id IS NULL OR v.id IS NULL OR trim(p.ledger)=''")?.exists([])? {
        return Err("Invalid supplier link".into());
    }
    if db.table_exists(None, "item_lead_overrides")?
        && db
            .prepare(
                "SELECT 1 FROM item_lead_overrides o WHERE NOT EXISTS(
            SELECT 1 FROM stock_items i WHERE i.company_id=o.company AND i.id=o.item)",
            )?
            .exists([])?
    {
        return Err("Invalid lead override".into());
    }
    if db.table_exists(None, "adjustments")?
        && db
            .prepare("SELECT 1 FROM pragma_table_info('adjustments') WHERE name='sale_line'")?
            .exists([])?
    {
        if db.prepare("SELECT 1 FROM adjustments WHERE (sale_line IS NULL)<>(sale_invoice IS NULL)
            OR (sale_line IS NOT NULL AND (delta=0 OR trim(sale_line)='' OR trim(sale_invoice)=''))
            UNION ALL SELECT 1 FROM adjustments WHERE sale_line IS NOT NULL GROUP BY company,sale_line,delta>0 HAVING count(*)>1")?.exists([])? {
            return Err("Invalid sale movement identity".into());
        }
        if db.table_exists(None,"posted_invoices")? && db.table_exists(None,"deleted_invoices")?
            && db.prepare("SELECT 1 FROM adjustments a WHERE sale_line IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM deleted_invoices d WHERE d.company=a.company AND d.invoice=a.sale_invoice)
            AND NOT EXISTS(SELECT 1 FROM stock_issues s JOIN invoice_items i ON i.company_id=s.company_id AND i.id=s.item_id
                WHERE s.company_id=a.company AND s.item_id=a.sale_line AND s.product=a.item AND i.invoice_id=a.sale_invoice AND s.units=-a.delta)")?.exists([])? {
            return Err("Sale movement differs from invoice".into());
        }
    }
    if !db.table_exists(None, "posted_invoices")? {
        super::sales::reconcile_sales(db)?;
    } else if db.prepare("SELECT 1 FROM invoices i LEFT JOIN sales s ON s.invoice_id=i.id
        LEFT JOIN posted_invoices p ON p.invoice=i.id LEFT JOIN sales_vouchers v ON v.invoice=i.id
        WHERE v.amount IS NULL OR v.amount<>i.grand_total OR s.collected NOT BETWEEN 0 AND i.grand_total
        OR NOT EXISTS(SELECT 1 FROM billed_lines l WHERE l.invoice=i.id)
        OR p.taxable<>(SELECT sum(taxable) FROM billed_lines l WHERE l.invoice=i.id)
        OR p.cgst<>(SELECT sum(cgst) FROM billed_lines l WHERE l.invoice=i.id)
        OR p.sgst<>(SELECT sum(sgst) FROM billed_lines l WHERE l.invoice=i.id)
        OR p.igst<>(SELECT sum(igst) FROM billed_lines l WHERE l.invoice=i.id)")?.exists([])? {
        return Err("invoice reconciliation failed".into());
    }
    if db.table_exists(None,"receipt_vouchers")? && db.prepare(
        "SELECT 1 FROM receipt_vouchers v WHERE NOT EXISTS(
           SELECT 1 FROM receipt_reversals r WHERE r.company=v.company AND r.receipt=v.receipt)
           AND v.amount<>coalesce(
           (SELECT sum(amount) FROM receipt_allocations a WHERE a.company=v.company AND a.receipt=v.receipt),0)"
    )?.exists([])? {
        return Err("receipt reconciliation failed".into());
    }
    if db.table_exists(None,"balances")? && db.prepare(
        "SELECT 1 FROM balances b JOIN stock_items i ON i.id=b.item
         WHERE b.units<>i.opening+coalesce((SELECT sum(delta) FROM adjustments WHERE item=b.item),0)"
    )?.exists([])? {
        return Err("stock reconciliation failed".into());
    }
    Ok(())
}

// SQLCipher authenticates the file. Bind the exported slot to its metadata
// so an inconsistent owner/slot pair is rejected before copying private rows.
fn owner_binding(company: u64, owner: &str, id: &[u8; 16]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    Sha256::new()
        .chain_update(company.to_be_bytes())
        .chain_update(owner.as_bytes())
        .chain_update(id)
        .finalize()
        .to_vec()
}

fn backup_owner(db: &Connection, company: u64, owner: &str) -> Result<Option<[u8; 16]>> {
    let format: i64 = db.query_row("SELECT format FROM backup_info", [], |r| r.get(0))?;
    if format == 1
        && db.prepare("SELECT * FROM backup_info")?.column_names() == ["format", "company", "owner"]
    {
        return Ok(None);
    }
    let (id, binding): ([u8; 16], Vec<u8>) =
        db.query_row("SELECT cashier,binding FROM backup_info", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if format != 2 || binding != owner_binding(company, owner, &id) {
        return Err(DENIED.into());
    }
    Ok(Some(id))
}
