use super::{Operation, Result, Session, Store, random};
use rusqlite::{ErrorCode, OptionalExtension, Transaction, TransactionBehavior, params};

// Additive tables for the authenticated v2 books. Install under the same
// writer lock as the first submission, including on existing installations.
pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS sales(
        company_id TEXT, invoice_id TEXT, number INTEGER NOT NULL CHECK(number > 0),
        buyer TEXT NOT NULL, collected INTEGER NOT NULL, request BLOB NOT NULL,
        PRIMARY KEY(company_id,invoice_id), UNIQUE(company_id,number),
        FOREIGN KEY(company_id,invoice_id) REFERENCES invoices(company_id,id)
    ) STRICT;
    CREATE TABLE IF NOT EXISTS stock_issues(
        company_id TEXT, item_id TEXT, product TEXT NOT NULL, units INTEGER NOT NULL,
        PRIMARY KEY(company_id,item_id),
        FOREIGN KEY(company_id,item_id) REFERENCES invoice_items(company_id,id)
    ) STRICT;";

pub fn uuid() -> Result<[u8; 16]> {
    let mut bytes = random::<16>()?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    Ok(bytes)
}

pub(super) fn text_id(bytes: [u8; 16]) -> String {
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

pub struct Line {
    pub product: [u8; 16],
    pub units: i64,
    pub amount: i64,
}

pub struct Sale {
    // Created once by the caller and retained across uncertain saves.
    pub submission: [u8; 16],
    pub buyer: [u8; 16],
    pub lines: Vec<Line>,
    pub collected: i64,
    pub note: String,
}

impl Sale {
    fn snapshot(&self) -> Result<(Vec<u8>, i64)> {
        if self.lines.is_empty() || self.collected < 0 || self.submission == [0; 16] || self.buyer == [0; 16] {
            return Err("invalid sale".into());
        }
        // Versioned, fixed-width fields and a trailing UTF-8 note. Preserve
        // line order and compare all bytes, even for equal invoice totals.
        let mut bytes = vec![1];
        bytes.extend(self.buyer);
        bytes.extend(self.collected.to_be_bytes());
        bytes.extend((self.lines.len() as u64).to_be_bytes());
        let mut total = 0_i64;
        for line in &self.lines {
            if line.units <= 0 || line.amount < 0 || line.product == [0; 16] {
                return Err("invalid sale line".into());
            }
            total = total.checked_add(line.amount).ok_or("sale overflow")?;
            bytes.extend(line.product);
            bytes.extend(line.units.to_be_bytes());
            bytes.extend(line.amount.to_be_bytes());
        }
        if self.collected > total {
            return Err("excess collection".into());
        }
        bytes.extend(self.note.as_bytes());
        Ok((bytes, total))
    }
}

impl Session {
    pub fn post(&self, company: u64, sale: &Sale) -> Result<i64> {
        self.post_with(company, sale, || {})
    }

    fn post_with(&self, company: u64, sale: &Sale, before_commit: impl FnOnce()) -> Result<i64> {
        let active = self.authorize(company, Operation::Billing)?;
        let company = &active.slots.company;
        let invoice = text_id(sale.submission);
        let (snapshot, total) = sale.snapshot()?;
        let tx = Transaction::new_unchecked(&active.books, TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        let prior = tx.query_row(
            "SELECT number,request FROM sales WHERE company_id=? AND invoice_id=?",
            params![company, invoice],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)),
        ).optional()?;
        if let Some((number, saved)) = prior {
            if saved != snapshot {
                return Err("submission content changed".into());
            }
            tx.commit()?;
            return Ok(number);
        }
        let number: i64 = tx.query_row(
            "SELECT coalesce(max(number),0)+1 FROM sales WHERE company_id=?",
            [company], |r| r.get(0),
        )?;
        tx.execute("INSERT INTO invoices VALUES (?,?,?)", params![company, invoice, total])?;
        for line in &sale.lines {
            let item = text_id(uuid()?);
            tx.execute(
                "INSERT INTO invoice_items VALUES (?,?,?,?)",
                params![company, item, invoice, line.units.to_string()],
            )?;
            tx.execute(
                "INSERT INTO stock_issues VALUES (?,?,?,?)",
                params![company, item, text_id(line.product), line.units],
            )?;
        }
        tx.execute(
            "INSERT INTO sales VALUES (?,?,?,?,?,?)",
            params![company, invoice, number, text_id(sale.buyer), sale.collected, snapshot],
        )?;
        before_commit();
        tx.commit()?;
        Ok(number)
    }
}

pub(in crate::store) const OWNER: (&str, &str) = ("synthetic", "synthetic sale fixture");

fn take<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
    let (value, rest) = input.split_first_chunk::<N>().ok_or("truncated sale")?;
    *input = rest;
    Ok(*value)
}

// Item IDs are generated at posting. Compare product/quantity pairs as a
// multiset so repeated products survive without depending on SQLite row order.
pub(super) fn reconcile_sales(db: &rusqlite::Connection) -> Result<()> {
    if db.prepare(
        "SELECT 1 FROM invoice_items l LEFT JOIN stock_issues m
         ON m.item_id=l.id AND m.company_id=l.company_id
         WHERE m.units IS NULL OR l.quantity<>CAST(m.units AS TEXT)"
    )?.exists([])? {
        return Err("invalid stock issue".into());
    }
    let mut invoices = db.prepare(
        "SELECT i.id,i.grand_total,s.buyer,s.collected,s.request
         FROM invoices i LEFT JOIN sales s ON s.invoice_id=i.id AND s.company_id=i.company_id"
    )?;
    let mut stock = db.prepare(
        "SELECT m.product,m.units FROM invoice_items l JOIN stock_issues m
         ON m.item_id=l.id AND m.company_id=l.company_id WHERE l.invoice_id=?
         ORDER BY m.product,m.units"
    )?;
    let mut rows = invoices.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let mut input = row.get_ref(4)?.as_blob()?;
        if take::<1>(&mut input)? != [1] {
            return Err("unsupported sale".into());
        }
        let buyer = take::<16>(&mut input)?;
        let collected = i64::from_be_bytes(take(&mut input)?);
        let count = u64::from_be_bytes(take(&mut input)?);
        if count == 0 || buyer == [0; 16] || text_id(buyer) != row.get::<_, String>(2)?
            || collected < 0 || collected != row.get::<_, i64>(3)?
        {
            return Err("invalid sale header".into());
        }
        let mut expected = Vec::new();
        let mut total = 0_i64;
        for _ in 0..count {
            let product = take::<16>(&mut input)?;
            let units = i64::from_be_bytes(take(&mut input)?);
            let amount = i64::from_be_bytes(take(&mut input)?);
            if product == [0; 16] || units <= 0 || amount < 0 {
                return Err("invalid sale line".into());
            }
            total = total.checked_add(amount).ok_or("sale overflow")?;
            expected.push((text_id(product), units));
        }
        std::str::from_utf8(input)?;
        expected.sort_unstable();
        let actual = stock.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if actual != expected || total != row.get::<_, i64>(1)? || collected > total {
            return Err("sale reconciliation failed".into());
        }
    }
    Ok(())
}

pub(super) fn example() -> Sale {
    Sale {
        submission: 0x12345678_0000_4000_8000_000000000001_u128.to_be_bytes(),
        buyer: 0x12345678_0000_4000_8000_000000000002_u128.to_be_bytes(),
        lines: vec![Line {
            product: 0x12345678_0000_4000_8000_000000000003_u128.to_be_bytes(),
            units: 2,
            amount: 23600,
        }],
        collected: 3600,
        note: "synthetic".repeat(8192),
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn restore_reopens_without_the_original_installation() -> Result<()> {
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    let recovery = store.setup(OWNER)?;
    let file = root.join("saved.shoppi");
    let session = store.unlock(OWNER)?;
    session.post(10, &example())?;
    session.backup(10, OWNER, &file)?;
    drop(session);
    std::fs::remove_dir_all(root.join("Shoppi"))?;
    Store::restore(&root, 10, OWNER, &file)?;
    let restored = Store::new(&root, 10)?;
    let new = (OWNER.0, "replacement password");
    let other = Store::new(&root, 11)?.setup(OWNER)?;
    assert!(restored.recover(&other, new).is_err());
    restored.recover(&recovery, new)?;
    assert!(restored.unlock(OWNER).is_err());
    assert_eq!(restored.unlock(new)?.export(10)?, [(text_id(example().submission), 23600)]);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn backup_excludes_a_sale_pending_commit() -> Result<()> {
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    store.setup(OWNER)?;
    let writer = store.unlock(OWNER)?;
    let reader = store.unlock(OWNER)?;
    let path = root.join("pending.shoppi");
    writer.post_with(10, &example(), || {
        reader.backup(10, OWNER, &path).expect("snapshot during pending sale");
    })?;
    assert!(Store::read_backup(&path, 10, OWNER)?.is_empty());
    assert_eq!(reader.export(10)?.len(), 1);
    drop((reader, writer));
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn racing_sales_share_only_identical_submissions() -> Result<()> {
    use std::{sync::Barrier, thread};

    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    store.setup(OWNER)?;
    let race = |sales: [Sale; 2]| -> Result<[i64; 2]> {
        let sessions = [store.unlock(OWNER)?, store.unlock(OWNER)?];
        let start = Barrier::new(2);
        let start = &start;
        Ok(thread::scope(|scope| {
            let jobs = sessions.into_iter().zip(sales).map(|(session, sale)| {
                scope.spawn(move || {
                    start.wait();
                    session.post(10, &sale).unwrap()
                })
            }).collect::<Vec<_>>();
            let mut numbers = jobs.into_iter().map(|job| job.join().unwrap());
            [numbers.next().unwrap(), numbers.next().unwrap()]
        }))
    };
    assert_eq!(race([example(), example()])?, [1, 1]);
    sale_probe(&store, "store-sale-one")?;
    let mut changed = example();
    changed.lines[0].units = 3;
    let session = store.unlock(OWNER)?;
    assert!(session.post(11, &changed).is_err());
    assert_eq!(session.post(10, &changed).unwrap_err().to_string(), "submission content changed");
    drop(session);
    sale_probe(&store, "store-sale-one")?;
    let mut numbers = race([
        Sale { submission: uuid()?, ..example() },
        Sale { submission: uuid()?, ..example() },
    ])?;
    numbers.sort();
    assert_eq!(numbers, [2, 3]);
    assert_eq!(store.unlock(OWNER)?.export(10)?.len(), 3);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

pub(in crate::store) fn sale_probe(store: &Store, action: &str) -> Result<()> {
    if action == "store-sale-setup" {
        let recovery = store.setup(OWNER)?;
        // Disposable fixture only: emulate the owner keeping the seed separately.
        use std::io::Write;
        std::fs::File::create_new("fixture.seed")?.write_all(&*recovery)?;
        let session = store.unlock(OWNER)?;
        return Ok(session.authorize(10, Operation::Billing)?.books.execute_batch(SCHEMA)?);
    }
    let replacement = (OWNER.0, "synthetic replacement password");
    if action == "store-sale-recover" {
        use std::io::Read;
        let mut seed = zeroize::Zeroizing::new([0; 32]);
        std::io::stdin().read_exact(&mut *seed)?;
        return store.recover(&seed, replacement);
    }
    let (action, login) = match action {
        "store-sale-recovered" => ("store-sale-one", replacement),
        _ => (action, OWNER),
    };
    let session = store.unlock(login)?;
    let db = &session.authorize(10, Operation::Billing)?.books;
    let sale = example();
    let saved = std::path::Path::new("saved.shoppi");
    let next = std::path::Path::new("new.shoppi");
    match action {
        "store-sale-backup" | "store-sale-backup-duplicate" => session.backup(10, OWNER, saved)?,
        "store-sale-backup-interrupt" => {
            session.backup_with(10, OWNER, next, false, || std::process::exit(44))?;
        }
        "store-sale-backup-full" => {
            let error = session.backup_with(10, OWNER, next, true, || {})
                .err().ok_or("expected backup allocation failure")?;
            if error.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code())
                != Some(ErrorCode::DiskFull)
            {
                return Err(error);
            }
        }
        "store-sale-backup-read" => {
            if Store::read_backup(saved, 10, OWNER)? != [(text_id(sale.submission), 23600)] {
                return Err("unexpected backup contents".into());
            }
        }
        "store-sale-before" => {
            db.execute_batch("PRAGMA cache_size=2; PRAGMA cache_spill=ON;")?;
            session.post_with(10, &sale, || std::process::exit(42))?;
            return Err("missed commit boundary".into());
        }
        "store-sale-after" => {
            session.post(10, &sale)?;
            std::process::exit(43);
        }
        "store-sale-full" => {
            // The final snapshot needs overflow pages after the small linked
            // rows have been written. Enforce a real SQLite allocation failure.
            let pages: i64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
            db.query_row(&format!("PRAGMA max_page_count={pages}"), [], |_| Ok(()))?;
            let error = session.post(10, &sale).err().ok_or("expected full disk")?;
            if error.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code())
                != Some(ErrorCode::DiskFull)
            {
                return Err(error);
            }
        }
        "store-sale-retry" => {
            if session.post(10, &sale)? != 1 {
                return Err("unexpected invoice number".into());
            }
        }
        "store-sale-one" | "store-sale-empty" => {
            super::super::validate(db)?;
            let count = i64::from(action == "store-sale-one");
            for table in ["sales", "invoices", "invoice_items", "stock_issues"] {
                let rows: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
                if rows != count {
                    return Err("partial or duplicate sale".into());
                }
            }
            if count == 1 && !db.prepare(
                "SELECT 1 FROM sales s JOIN invoices i ON i.company_id=s.company_id AND i.id=s.invoice_id
                 JOIN invoice_items l ON l.company_id=s.company_id AND l.invoice_id=i.id
                 JOIN stock_issues m ON m.company_id=l.company_id AND m.item_id=l.id
                 WHERE s.company_id='10' AND s.invoice_id=? AND s.number=1 AND s.buyer=?
                 AND i.grand_total=23600 AND i.grand_total-s.collected=20000
                 AND l.quantity='2' AND m.product=? AND 5-m.units=3"
            )?.exists(params![text_id(sale.submission), text_id(sale.buyer), text_id(sale.lines[0].product)])? {
                return Err("sale reconciliation failed".into());
            }
        }
        _ => return Err("unknown sale action".into()),
    }
    Ok(())
}

#[cfg(feature = "rune")]
pub(in crate::store) fn package_probe(root: &std::path::Path, action: &str) -> Result<()> {
    use std::fs;
    // Temporary synthetic stores outside the install tree. Nothing in
    // this directory is collected as startup evidence.
    for id in [81, 82] {
        let company = Store::local(id)?;
        let owner = ("synthetic", "package rehearsal");
        let backup = root.join(format!("{id}.shoppi"));
        let recovery = root.join(format!("{id}.fixture"));
        if action == "store-package-init" {
            let seed = company.setup(owner)?;
            fs::write(&recovery, seed.as_slice())?;
            let session = company.unlock(owner)?;
            let mut sale = example();
            sale.lines[0].amount = id as i64 * 100;
            session.post(id, &sale)?;
            session.backup(id, owner, &backup)?;
        } else {
            let seed: super::Key = fs::read(recovery)?.try_into().map_err(|_| "bad recovery fixture")?;
            let recovered = ("synthetic", "recovered fixture");
            company.recover(&seed, recovered)?;
            if company.unlock(recovered)?.invoice_count(id)? != 1
                || Store::read_backup(&backup, id, owner)?.as_slice()
                    != [(text_id(example().submission), id as i64 * 100)] {
                return Err("Package changed company records".into());
            }
        }
    }
    Ok(())
}
