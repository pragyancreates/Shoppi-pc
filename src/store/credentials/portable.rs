use super::{Access, DENIED, Login, Operation, Result, Session, Store, backup, sales};
use crate::store::validate;
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, types::ValueRef};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Write, path::Path};
use zeroize::Zeroizing;

const CHUNK: usize = 65536;

pub struct Snapshot {
    pub transfer: String,
    pub manifest: Value,
    payload: Zeroizing<Vec<u8>>,
}

impl Snapshot {
    pub fn part(&self, index: usize) -> Option<String> {
        self.payload
            .chunks(CHUNK)
            .nth(index)
            .map(|b| STANDARD.encode(b))
    }

    pub fn count(&self) -> usize {
        self.payload.len().div_ceil(CHUNK)
    }
}

// Keep the canonical writer identical for review and both verification paths.
fn write_records(db: &Connection, company: &str, output: &mut impl Write) -> Result<Value> {
    validate(db)?;
    // Build only application-owned DDL in memory. A future column may contain
    // device-only information and must be classified before leaving the PC.
    let schema = Connection::open_in_memory()?;
    schema.execute_batch(crate::store::BASE)?;
    schema.execute_batch(sales::SCHEMA)?;
    schema.execute_batch(include_str!("restore.sql"))?;
    let mut totals = BTreeMap::new();
    let mut names =
        db.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")?;
    for name in names.query_map([], |r| r.get::<_, String>(0))? {
        let name = name?;
        match name.as_str() {
            "alert_state" | "invoice_drafts" | "pending_receipts" | "inactivity"
            | "backup_info" | "recovery_recipient" => continue,
            "invoices" | "invoice_items" | "sales" | "stock_issues" => (),
            _ if backup::known_table(&name).is_some() => (),
            _ => return Err("unknown record group".into()),
        }
        if name == "tally_batches"
            && db
                .prepare("SELECT 1 FROM tally_batches WHERE committed=0")?
                .exists([])?
        {
            return Err("Finish or discard the pending import".into());
        }
        let mut q = db.prepare(&format!("SELECT * FROM {name} ORDER BY rowid"))?;
        if !(name == "adjustments" && q.column_names() == backup::LEGACY_MOVEMENTS)
            && q.column_names()
                != schema
                    .prepare(&format!("SELECT * FROM {name} LIMIT 0"))?
                    .column_names()
        {
            return Err("unclassified business fields".into());
        }
        let cols = q.column_count();
        let scope = q
            .column_names()
            .iter()
            .position(|s| matches!(*s, "company" | "company_id"));
        serde_json::to_writer(
            &mut *output,
            &json!({"table":name,"fields":q.column_names()}),
        )?;
        output.write_all(b"\n")?;
        let mut rows = q.query([])?;
        let mut count = 0usize;
        while let Some(r) = rows.next()? {
            if let Some(i) = scope
                && r.get::<_, String>(i)? != company
            {
                return Err(DENIED.into());
            }
            let mut values = Vec::with_capacity(cols);
            for i in 0..cols {
                values.push(match r.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!({"i":n.to_string()}),
                    ValueRef::Real(n) => json!({"f":format!("{:016x}",n.to_bits())}),
                    ValueRef::Text(s) => json!(std::str::from_utf8(s)?),
                    ValueRef::Blob(b) => json!({"b":STANDARD.encode(b)}),
                });
            }
            serde_json::to_writer(&mut *output, &values)?;
            output.write_all(b"\n")?;
            count += 1;
        }
        totals.insert(name, count);
    }
    Ok(json!(totals))
}

// The unconsumed suffix borrows the reviewed bytes. None means a mismatch.
// Keep accepting writes even after a mismatch so all schema and scope checks run.
struct Comparison<'a>(Option<&'a [u8]>);

impl Write for Comparison<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.and_then(|remaining| remaining.strip_prefix(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn compare_records(db: &Connection, company: &str, reviewed: &[u8]) -> Result<(bool, Value)> {
    let mut sink = Comparison(Some(reviewed));
    let counts = write_records(db, company, &mut sink)?;
    Ok((matches!(sink.0, Some([])), counts))
}

impl Session {
    pub fn portable(&self, id: u64, destination: &str, login: Login) -> Result<Snapshot> {
        let active = self.authorize(id, Operation::Settings)?;
        if active.name != login.0 || active.slots.key(login, false)?.1 != Access::Owner {
            return Err(DENIED.into());
        }
        let mut staff = BTreeMap::new();
        staff.insert(login.0.to_owned(), json!({"role":"admin","owner":true}));
        for (name, role, enabled) in self.staff(id)? {
            if !enabled {
                return Err("Resolve disabled accounts before transfer".into());
            }
            let role = match role {
                super::Role::Admin => "admin",
                super::Role::Inventor => "inventor",
            };
            staff.insert(name, json!({"role":role,"owner":false}));
        }
        let tx = active.books.unchecked_transaction()?;
        let mut payload = Zeroizing::new(Vec::new());
        let totals = write_records(&tx, &id.to_string(), &mut *payload)?;
        tx.commit()?;
        let parts: Vec<_> = payload
            .chunks(CHUNK)
            .map(|p| format!("{:x}", Sha256::digest(p)))
            .collect();
        let manifest = json!({"version":1,"destination":destination,"source":id.to_string(),
            "counts":totals,"staff":staff,"bytes":payload.len(),"parts":parts});
        let digest = Sha256::digest(serde_json::to_vec(&manifest)?);
        let transfer = sales::text_id(digest[..16].try_into()?);
        Ok(Snapshot {
            transfer,
            manifest,
            payload,
        })
    }

    // Only an unreadable encrypted header offers the separate fresh-copy
    // confirmation. A readable file must pass all metadata and record checks.
    pub fn safety_destination(
        &self,
        id: u64,
        login: Login,
        root: &Path,
        snapshot: &Snapshot,
    ) -> Result<(std::path::PathBuf, bool)> {
        let active = self.authorize(id, Operation::Settings)?;
        if active.name != login.0 || active.slots.key(login, false)?.1 != Access::Owner {
            return Err(DENIED.into());
        }
        for n in 0..=u32::MAX {
            let suffix = if n == 0 {
                String::new()
            } else {
                format!("-{n}")
            };
            let path = root.join(format!(
                "before-upgrade-{}{suffix}.shoppi",
                snapshot.transfer
            ));
            if !path.try_exists()? {
                return Ok((path, n != 0));
            }
            match Store::verify_backup(&path, id, login) {
                Ok(db) => {
                    if !compare_records(&db, &id.to_string(), &snapshot.payload)?.0 {
                        return Err("Backup differs from review".into());
                    }
                    return Ok((path, false));
                }
                Err(e)
                    if e.downcast_ref::<rusqlite::Error>()
                        .and_then(|e| e.sqlite_error_code())
                        == Some(rusqlite::ErrorCode::NotADatabase) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Err(DENIED.into())
    }

    pub fn safety_copy(
        &self,
        id: u64,
        login: Login,
        path: &Path,
        snapshot: &Snapshot,
    ) -> Result<()> {
        if !path.try_exists()? {
            self.backup(id, login, path)?;
        }
        let backup = Store::verify_backup(path, id, login)?;
        let (matches, _) = compare_records(&backup, &id.to_string(), &snapshot.payload)?;
        if !matches {
            return Err("Backup differs from review".into());
        }
        Ok(())
    }
}

#[test]
fn comparison_stream_matches_canonical_records_and_exact_length() -> Result<()> {
    let db = Connection::open_in_memory()?;
    for table in ["plans", "company_settings", "tally_batches"] {
        db.execute_batch(backup::known_table(table).ok_or(DENIED)?)?;
    }
    db.execute_batch(
        "INSERT INTO plans(company,item) VALUES ('42','Tea');
         INSERT INTO company_settings VALUES
            (1,'Synthetic 茶','','','','','','','','','','','','','',10,25,90,1.5);
         INSERT INTO tally_batches VALUES ('42',x'00ff',zeroblob(100000),1,'owner')",
    )?;
    let mut payload = Zeroizing::new(Vec::new());
    let counts = write_records(&db, "42", &mut *payload)?;
    assert!(payload.len() > 2 * CHUNK);
    let text = std::str::from_utf8(&payload)?;
    assert!(text.contains(r#"{"f":"3ff8000000000000"}"#));
    assert!(text.contains(r#"{"b":"AP8="}"#));
    assert!(text.contains(r#"["42","Tea",null,null,null,null,"#));
    let (matches, verified_counts) = compare_records(&db, "42", &payload)?;
    assert!(matches);
    assert_eq!(verified_counts, counts);
    assert!(!compare_records(&db, "42", &payload[..payload.len() - 1])?.0);
    payload.push(0);
    assert!(!compare_records(&db, "42", &payload)?.0);
    payload.pop();
    payload[CHUNK] ^= 1;
    assert!(!compare_records(&db, "42", &payload)?.0);
    payload[CHUNK] ^= 1;
    db.execute("UPDATE plans SET item='tea'", [])?;
    assert!(!compare_records(&db, "42", &payload)?.0);
    assert!(compare_records(&db, "41", &payload).is_err());
    db.execute_batch("ALTER TABLE tally_batches ADD COLUMN future_data TEXT")?;
    assert!(compare_records(&db, "42", &payload).is_err());
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn portable_batches_exclude_device_values_and_fail_closed_on_unknown_fields() -> Result<()> {
    let root = std::env::temp_dir().join(sales::text_id(super::uuid()?));
    let store = Store::new(&root, 42)?;
    let owner = ("owner", "synthetic-passphrase-never-export");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let db = &s.authorize(42, Operation::Settings)?.books;
    let before = s.portable(42, "empty", owner)?;
    s.autosave(
        42,
        &super::inventory::draft::Draft {
            submission: super::uuid()?,
            ..Default::default()
        },
    )?;
    let after = s.portable(42, "empty", owner)?;
    assert_eq!(before.transfer, after.transfer);
    assert!(!std::str::from_utf8(&after.payload)?.contains(owner.1));
    let copy = root.join("review.shoppi");
    s.safety_copy(42, owner, &copy, &before)?;
    s.safety_copy(42, owner, &copy, &after)?;
    let mut changed = after;
    changed.payload[0] ^= 1;
    assert_eq!(
        s.safety_copy(42, owner, &copy, &changed).unwrap_err().to_string(),
        "Backup differs from review"
    );
    db.execute_batch("ALTER TABLE invoices ADD COLUMN provider_token TEXT")?;
    assert!(s.portable(42, "empty", owner).is_err());
    drop(s);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn reject_changed_invoice_even_when_sender_rehashes_the_batches() -> Result<()> {
    let root = std::env::temp_dir().join(sales::text_id(super::uuid()?));
    let store = Store::new(&root, 42)?;
    store.setup(sales::OWNER)?;
    let session = store.unlock(sales::OWNER)?;
    session.post(42, &sales::example())?;
    let mut snapshot = session.portable(42, "north", sales::OWNER)?;
    snapshot.verify_staging()?;
    let index = snapshot.payload.windows(5).position(|w| w == b"23600").unwrap();
    snapshot.payload[index] = b'3';
    snapshot.manifest["parts"][0] = json!(format!("{:x}", Sha256::digest(&snapshot.payload[..CHUNK])));
    assert!(snapshot.verify_staging().is_err());
    drop(session);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(any(test, feature = "verifier"))]
mod verify;

#[cfg(feature = "verifier")]
pub fn verify_input() -> Result<()> {
    use std::io::{BufRead, Read};
    let mut input = std::io::stdin().lock();
    let mut line = String::new();
    input.read_line(&mut line)?;
    let mut manifest: Value = serde_json::from_str(&line)?;
    manifest.as_object_mut().ok_or(DENIED)?.remove("users");
    let digest = Sha256::digest(serde_json::to_vec(&manifest)?);
    let transfer = sales::text_id(digest[..16].try_into()?);
    let mut payload = Zeroizing::new(Vec::new());
    input.read_to_end(&mut payload)?;
    let snapshot = Snapshot { transfer, manifest, payload };
    let mut report = snapshot.verify_staging()?;
    report["transfer"] = json!(snapshot.transfer);
    serde_json::to_writer(std::io::stdout().lock(), &report)?;
    Ok(())
}

impl Session {
    // Called only under a fresh Store's company lock, immediately before the RPC.
    pub fn fence(&self, id: u64, snapshot: &Snapshot) -> Result<()> {
        let a = self.authorize(id, Operation::Settings)?;
        let tx = a.slots.db.unchecked_transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS cutover(
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), destination TEXT NOT NULL,
            transfer TEXT NOT NULL, archived INTEGER NOT NULL) STRICT;",
        )?;
        if !tx
            .prepare("SELECT 1 FROM pragma_table_info('cutover') WHERE name='content'")?
            .exists([])?
        {
            tx.execute_batch("ALTER TABLE cutover ADD COLUMN content TEXT")?;
        }
        let digest = Sha256::digest(serde_json::to_vec(&snapshot.manifest)?);
        let content = sales::text_id(digest[..16].try_into()?);
        tx.execute(
            "INSERT INTO cutover VALUES(1,?,?,0,?)",
            (
                snapshot.manifest["destination"].as_str().ok_or(DENIED)?,
                &snapshot.transfer,
                content,
            ),
        )?;
        a.books.pragma_update(None, "query_only", true)?;
        tx.commit()?;
        Ok(())
    }
}

impl Store {
    pub fn pending_transfer(&self, login: Login, destination: &str) -> Result<Option<String>> {
        let slots = self.open_slots(false, true)?;
        if !slots.db.table_exists(None, "cutover")? {
            return Ok(None);
        }
        use rusqlite::OptionalExtension;
        let row = slots.db.query_row("SELECT destination,transfer FROM cutover", [], |r|
            Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
        let Some((target, transfer)) = row else { return Ok(None) };
        if target != destination || slots.key(login, false)?.1 != Access::Owner {
            return Err(DENIED.into());
        }
        Ok(Some(transfer))
    }

    pub fn finish_transfer(&self, transfer: &str, content: &str, accepted: bool) -> Result<()> {
        let slots = self.open_slots(false, true)?;
        let tx = slots.db.unchecked_transaction()?;
        // Before attempts had separate identities the content ID was the transfer ID.
        if !tx.prepare("SELECT 1 FROM pragma_table_info('cutover') WHERE name='content'")?.exists([])? {
            tx.execute_batch("ALTER TABLE cutover ADD COLUMN content TEXT")?;
        }
        let sql = if accepted {
            "UPDATE cutover SET archived=1 WHERE transfer=? AND coalesce(content,transfer)=?"
        } else {
            "DELETE FROM cutover WHERE transfer=? AND coalesce(content,transfer)=? AND archived=0"
        };
        if tx.execute(sql, [transfer, content])? != 1 {
            return Err(DENIED.into());
        }
        tx.commit()?;
        Ok(())
    }

    pub fn archive_invoices(&self, login: Login) -> Result<Vec<(String,i64)>> {
        let slots = self.open_slots(false, true)?;
        if !slots.db.prepare("SELECT 1 FROM cutover WHERE archived=1")?.exists([])? {
            return Err(DENIED.into());
        }
        let (books, _, access) = slots.authenticate(self, login, false)?;
        if access != Access::Owner {
            return Err(DENIED.into());
        }
        books.pragma_update(None, "query_only", true)?;
        // Early sales have no posted header. Keep those visible by their internal ID.
        let sql = if books.table_exists(None, "posted_invoices")?
            && books.table_exists(None, "billed_lines")? {
            "SELECT coalesce(h.number || ' · ' || h.business_date || ' · ' || h.cashier ||
                ' · GST ₹' || printf('%d.%02d',(h.cgst+h.sgst+h.igst)/100,(h.cgst+h.sgst+h.igst)%100)
                || coalesce((SELECT group_concat(char(10) || l.description || ' × ' || t.quantity ||
                    ' · ₹' || printf('%d.%02d',l.total/100,l.total%100), '' ORDER BY l.position)
                    FROM billed_lines l JOIN invoice_items t ON t.company_id=l.company AND t.id=l.line
                    WHERE l.company=i.company_id AND l.invoice=i.id),''), i.id), i.grand_total
             FROM invoices i LEFT JOIN posted_invoices h ON h.company=i.company_id AND h.invoice=i.id
             WHERE i.company_id=? ORDER BY i.rowid DESC"
        } else {
            "SELECT id,grand_total FROM invoices WHERE company_id=? ORDER BY rowid DESC"
        };
        let mut query = books.prepare(sql)?;
        Ok(query.query_map([slots.company], |r| Ok((r.get(0)?,r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn interrupted_cutover_blocks_only_its_company_until_resolved() -> Result<()> {
    let root = std::env::temp_dir().join(sales::text_id(super::uuid()?));
    let local = Store::new(&root, 10)?;
    let other = Store::new(&root, 11)?;
    local.setup(sales::OWNER)?;
    other.setup(sales::OWNER)?;
    let session = local.unlock(sales::OWNER)?;
    session.post(10, &sales::example())?;
    let snapshot = session.portable(10, "north", sales::OWNER)?;
    session.fence(10, &snapshot)?;
    drop(session);
    let local = Store::new(&root, 10)?;
    assert!(local.unlock(sales::OWNER).is_err());
    assert!(local.pending_transfer(sales::OWNER, "south").is_err());
    assert!(local.finish_transfer(&snapshot.transfer, "other", false).is_err());
    assert!(local.finish_transfer("other", &snapshot.transfer, false).is_err());
    other.unlock(sales::OWNER)?.post(11, &sales::example())?;
    local.finish_transfer(&snapshot.transfer, &snapshot.transfer, false)?;
    let session = local.unlock(sales::OWNER)?;
    session.fence(10, &snapshot)?;
    drop(session);
    local.finish_transfer(&snapshot.transfer, &snapshot.transfer, true)?;
    assert!(local.finish_transfer(&snapshot.transfer, &snapshot.transfer, false).is_err());
    assert!(local.unlock(sales::OWNER).is_err());
    assert_eq!(local.archive_invoices(sales::OWNER)?[0].1, 23600);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn rotated_credentials_keep_both_verified_copies() -> Result<()> {
    let root = std::env::temp_dir().join(sales::text_id(super::uuid()?));
    let store = Store::new(&root, 42)?;
    let old = ("owner", "synthetic old password");
    let new = ("owner", "synthetic new password");
    store.setup(old)?;
    let s = store.unlock(old)?;
    let before = s.portable(42, "empty", old)?;
    let first = s.safety_destination(42, old, &root, &before)?;
    s.safety_copy(42, old, &first.0, &before)?;
    let bytes = std::fs::read(&first.0)?;
    drop(s);
    store.change_password(old, new.1)?;
    let s = store.unlock(new)?;
    let after = s.portable(42, "empty", new)?;
    assert_eq!(before.transfer, after.transfer);
    let (next, fresh) = s.safety_destination(42, new, &root, &after)?;
    assert!(fresh && next != first.0);
    s.safety_copy(42, new, &next, &after)?;
    assert_eq!(s.safety_destination(42, new, &root, &after)?, (next, false));
    assert_eq!(bytes, std::fs::read(&first.0)?);
    Store::read_backup(&first.0, 42, old)?;
    drop(s);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
