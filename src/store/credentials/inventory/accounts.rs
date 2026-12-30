use super::{
    Operation, Result, Session,
    billing::{PROFILES, normalize_date},
    checkout::prepare_invoices,
    receipts::{Allocation, Payment},
};
use rusqlite::params;

pub const TYPES: [&str; 6] = [
    "Sales", "Purchase", "Receipt", "Payment", "Contra", "Journal",
];

pub struct Entry {
    pub reference: bool,
    pub key: String,
    pub date: String,
    pub kind: String,
    pub number: String,
    pub party: String,
    pub detail: String,
    pub method: String,
    pub debit: i64,
    pub credit: i64,
    pub due: i64,
    pub parts: Vec<Allocation>,
}

#[derive(Default)]
pub struct Book {
    /// Full match count even when only one page is retained.
    pub matches: usize,
    pub outstanding: Vec<Outstanding>,
    pub rows: Vec<Entry>,
    pub debit: i64,
    pub credit: i64,
}

pub struct Outstanding {
    pub number: String,
    pub date: String,
    pub debit: i64,
    pub due: i64,
}

// Reference entries carry explicit sides, including journals with both sides.
// They never create live allocations or a reversible receipt identity.
pub(super) const REFERENCES: &str = "CREATE TABLE IF NOT EXISTS reference_vouchers(
 company TEXT,id TEXT,business_date TEXT NOT NULL,kind TEXT NOT NULL
 CHECK(kind IN ('Sales','Purchase','Receipt','Payment','Contra','Journal')),
 number TEXT NOT NULL,party TEXT NOT NULL,particulars TEXT NOT NULL,method TEXT NOT NULL,
 debit INTEGER NOT NULL CHECK(debit>=0),credit INTEGER NOT NULL CHECK(credit>=0),
 PRIMARY KEY(company,id)) STRICT;";

const ACTIVITY: &str = "WITH entries AS (
 SELECT h.invoice AS id,h.business_date AS day,'Sales' AS kind,h.number AS number,
 coalesce(b.name,'Walk-in') AS party,
 coalesce((SELECT description FROM billed_lines WHERE company=h.company AND invoice=h.invoice AND position=0),'Sales Entry'),
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.payment'),''),
 v.amount,0,v.amount-s.collected-coalesce((SELECT sum(amount) FROM receipt_allocations
 WHERE company=h.company AND buyer=s.buyer AND invoice=h.invoice),0),NULL,0
 FROM posted_invoices h JOIN sales s ON s.company_id=h.company AND s.invoice_id=h.invoice
 JOIN sales_vouchers v USING(company,invoice)
 LEFT JOIN buyer_profiles b ON b.company=h.company AND b.id=s.buyer
 WHERE h.company=?1 AND (?2 IS NULL OR s.buyer=?2)
 UNION ALL
 SELECT r.id,v.business_date,'Receipt',v.number,coalesce(json_extract(cast(r.request as text),'$.customer_name'),b.name),v.note,v.method,0,v.amount,0,r.request,0
 FROM customer_receipts r JOIN receipt_vouchers v ON v.company=r.company AND v.receipt=r.id
 JOIN buyer_profiles b ON b.company=r.company AND b.id=r.buyer
 LEFT JOIN receipt_reversals x ON x.company=r.company AND x.receipt=r.id
 WHERE r.company=?1 AND (?2 IS NULL OR r.buyer=?2) AND x.receipt IS NULL
 UNION ALL
 SELECT token,day,'Purchase',voucher,supplier,number,'',0,amount,0,NULL,0
 FROM deliveries WHERE company=?1 AND ?2 IS NULL
 UNION ALL
 SELECT id,business_date,kind,number,party,particulars,method,debit,credit,0,NULL,1
 FROM reference_vouchers WHERE company=?1 AND ?2 IS NULL
 ) SELECT * FROM entries WHERE (?3='' OR day>=?3) AND (?4='' OR day<=?4) AND (?5='' OR kind=?5)
 ORDER BY day DESC,number DESC,kind,id";

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn whole_statement_includes_last_page_and_preserves_sides() -> Result<()> {
    use super::super::{Store, sales::text_id, uuid};
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let db = &s.authorize(10, Operation::Billing)?.books;
    db.execute_batch(REFERENCES)?;
    for n in 0..60 {
        let kind = TYPES[n % 6];
        let (debit, credit) = if matches!(kind, "Sales" | "Payment") {
            (101, 0)
        } else {
            (0, 202)
        };
        db.execute(
            "INSERT INTO reference_vouchers VALUES('10',?,?,?,?,?,'Particulars','',?,?)",
            params![
                n.to_string(),
                if n < 30 { "2026-01-31" } else { "2026-02-01" },
                kind,
                format!("V/{n}"),
                "मीरा, North",
                debit,
                credit
            ],
        )?;
    }
    assert_eq!(s.reference(10, "20")?.number, "V/20");
    assert!(s.reference(11, "20").is_err());
    let purchases = s.daybook(10, ("", ""), "Purchase", "")?;
    let last = s.purchase_imports(10, usize::MAX, 4)?;
    assert_eq!(last.matches, 10);
    assert!(last.rows.iter().map(|r| &r.key).eq(purchases.rows.iter().skip(8).map(|r| &r.key)));
    let imported = s.daybook(10, ("", ""), "Receipt", "V/20")?;
    assert_eq!(imported.rows.len(), 1);
    assert!(
        imported
            .rows
            .iter()
            .all(|v| v.reference && v.parts.is_empty())
    );
    assert!(s.orders(10)?.is_empty());
    assert!(s.cancel_order(10, "V/1", 1).is_err());
    assert!(s.reverse_payment(10, "2").is_err());
    assert!(s.export_daybook(11, ("", ""), "", "").is_err());
    let book = s.export_daybook(10, ("2026-01-31", "2026-02-01"), "", "particulars")?;
    assert_eq!((book.rows.len(), book.debit, book.credit), (60, 2020, 8080));
    for page in [0, 1, 2, usize::MAX] {
        let part = s.daybook_page(10, ("2026-01-31", "2026-02-01"), "", "particulars", page)?;
        assert_eq!((part.matches, part.debit, part.credit), (60, book.debit, book.credit));
        assert!(part.rows.iter().map(|r| &r.key).eq(book.rows.iter().skip(page.min(2)*25).take(25).map(|r| &r.key)));
    }
    let bytes = book.csv()?;
    let rows = csv::Reader::from_reader(bytes.as_slice())
        .records()
        .collect::<csv::Result<Vec<_>>>()?;
    assert_eq!(rows.len(), 60);
    assert_eq!(&rows[59][3], "मीरा, North");
    assert_eq!(&rows[59][5], "1.01");
    for kind in TYPES {
        assert_eq!(
            s.daybook(10, ("2026-02-01", "2026-02-01"), kind, "मीरा")?
                .rows
                .len(),
            5
        );
    }
    assert_eq!(s.daybook(10, ("", ""), "", "V/59")?.rows.len(), 1);
    Ok(())
}

impl Book {
    pub fn csv(&self) -> Result<Vec<u8>> {
        let mut writer = csv::Writer::from_writer(Vec::new());
        writer.write_record([
            "Date",
            "Voucher Type",
            "Voucher No",
            "Party / Account",
            "Particulars",
            "Debit (INR)",
            "Credit (INR)",
            "Payment Mode",
        ])?;
        let money = |v: i64| format!("{}.{:02}", v / 100, v % 100);
        for v in &self.rows {
            let fields = [
                &v.date,
                &v.kind,
                &v.number,
                &v.party,
                &v.detail,
                &money(v.debit),
                &money(v.credit),
                &v.method,
            ];
            writer.write_record(fields.map(|s| {
                if s.trim_start().starts_with(['=', '+', '-', '@']) {
                    format!("'{s}")
                } else {
                    s.clone()
                }
            }))?;
        }
        Ok(writer.into_inner()?)
    }
}

impl Session {
    pub fn export_daybook(
        &self,
        id: u64,
        dates: (&str, &str),
        kind: &str,
        search: &str,
    ) -> Result<Book> {
        self.authorize(id, Operation::Export)?;
        self.daybook(id, dates, kind, search)
    }

    pub fn ledger(&self, id: u64, buyer: &str) -> Result<Vec<Entry>> {
        if buyer.is_empty() {
            return Err("Select a customer".into());
        }
        Ok(self.activity(id, Some(buyer), ("", ""), "", "", None)?.rows)
    }

    pub fn daybook(&self, id: u64, dates: (&str, &str), kind: &str, search: &str) -> Result<Book> {
        self.activity(id, None, dates, kind, search, None)
    }

    pub fn reference(&self, id: u64, key: &str) -> Result<Entry> {
        self.references(id, Some(key), 0, 1)?.rows.pop().ok_or_else(|| "Unknown voucher".into())
    }

    pub fn purchase_imports(&self, id: u64, page: usize, size: usize) -> Result<Book> {
        self.references(id, None, page, size)
    }

    fn references(&self, id: u64, key: Option<&str>, page: usize, size: usize) -> Result<Book> {
        let a = self.authorize(id, Operation::Billing)?;
        let mut book = Book::default();
        if !a.books.table_exists(None, "reference_vouchers")? { return Ok(book); }
        let tx = a.books.unchecked_transaction()?;
        let company = &a.slots.company;
        let size = size.max(1);
        let mut q = if key.is_some() {
            tx.prepare("SELECT id,business_date,kind,number,party,particulars,method,debit,credit
                FROM reference_vouchers WHERE company=?1 AND id=?2")?
        } else {
            book.matches = tx.query_row("SELECT count(*) FROM reference_vouchers
                WHERE company=? AND kind='Purchase'", [company], |r| r.get(0))?;
            if book.matches == 0 { return Ok(book); }
            tx.prepare("SELECT id,business_date,kind,number,party,particulars,method,debit,credit
                FROM reference_vouchers WHERE company=?1 AND kind='Purchase'
                ORDER BY business_date DESC,number DESC,id LIMIT ?2 OFFSET ?3")?
        };
        let mut rows = if let Some(key) = key {
            q.query((company, key))?
        } else {
            let offset = page.min((book.matches - 1) / size) * size;
            q.query(params![company, size, offset])?
        };
        while let Some(r) = rows.next()? {
            book.rows.push(Entry {
                reference:true, key:r.get(0)?, date:r.get(1)?, kind:r.get(2)?,
                number:r.get(3)?, party:r.get(4)?, detail:r.get(5)?, method:r.get(6)?,
                debit:r.get(7)?, credit:r.get(8)?, due:0, parts:vec![],
            });
        }
        Ok(book)
    }

    pub fn daybook_page(&self, id: u64, dates: (&str, &str), kind: &str, search: &str, page: usize) -> Result<Book> {
        self.activity(id, None, dates, kind, search, Some((page, false)))
    }

    pub fn ledger_page(&self, id: u64, buyer: &str, page: usize, debts: bool) -> Result<Book> {
        if buyer.is_empty() {
            return Err("Select a customer".into());
        }
        self.activity(id, Some(buyer), ("", ""), "", "", Some((page, debts)))
    }

    fn activity(
        &self,
        id: u64,
        buyer: Option<&str>,
        dates: (&str, &str),
        kind: &str,
        search: &str,
        window: Option<(usize, bool)>,
    ) -> Result<Book> {
        let a = self.authorize(id, Operation::Billing)?;
        let range = |d: &str| -> Result<String> {
            if d.is_empty() {
                return Ok(String::new());
            }
            self.validate_date(id, d)?;
            normalize_date(d).ok_or_else(|| "Invalid date".into())
        };
        let (from, to) = (range(dates.0)?, range(dates.1)?);
        if (!to.is_empty() && from > to) || (!kind.is_empty() && !TYPES.contains(&kind)) {
            return Err("Invalid range or type".into());
        }
        let term = search.trim().to_lowercase();
        let tx = a.books.unchecked_transaction()?;
        prepare_invoices(&tx)?;
        tx.execute_batch(PROFILES)?;
        tx.execute_batch(REFERENCES)?;
        tx.execute_batch(super::orders::ORDERS)?;
        let mut q = tx.prepare(ACTIVITY)?;
        let mut rows = q.query(params![a.slots.company, buyer, from, to, kind])?;
        // Leave unfiltered ledger and receipt reads on the original query.
        // Keep only matching invoice IDs and preserve Rust Unicode matching.
        let mut later = std::collections::HashSet::<String>::new();
        if !term.is_empty() && (kind.is_empty() || kind == "Sales") {
            let mut lines = tx.prepare(
                "SELECT invoice,description FROM billed_lines WHERE company=? AND position>0",
            )?;
            let mut cursor = lines.query([&a.slots.company])?;
            while let Some(line) = cursor.next()? {
                if line.get_ref(1)?.as_str()?.to_lowercase().contains(&term) {
                    later.insert(line.get(0)?);
                }
            }
        }
        let mut result = Book::default();
        while let Some(r) = rows.next()? {
            let mut entry = Entry {
                reference: r.get(11)?,
                key: r.get(0)?,
                date: r.get(1)?,
                kind: r.get(2)?,
                number: r.get(3)?,
                party: r.get(4)?,
                detail: r.get(5)?,
                method: r.get(6)?,
                debit: r.get(7)?,
                credit: r.get(8)?,
                due: r.get(9)?,
                parts: vec![],
            };
            if !term.is_empty()
                && ![&entry.number, &entry.party, &entry.detail]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&term))
            {
                if entry.reference || entry.kind != "Sales" || !later.contains(&entry.key) {
                    continue;
                }
            }
            if let Some(bytes) = r.get::<_, Option<Vec<u8>>>(10)? {
                let saved: Payment = serde_json::from_slice(&bytes)?;
                if saved.key() != entry.key || saved.method != entry.method
                    || saved.note != entry.detail || saved.plan.amount != entry.credit
                    || normalize_date(&saved.date).as_ref() != Some(&entry.date)
                    || saved.plan.parts.iter().try_fold(0_i64, |sum, part| sum.checked_add(part.amount)) != Some(entry.credit)
                {
                    return Err("Incomplete receipt".into());
                }
                entry.parts = saved.plan.parts;
            }
            result.debit = result
                .debit
                .checked_add(entry.debit)
                .ok_or("Debit overflow")?;
            result.credit = result
                .credit
                .checked_add(entry.credit)
                .ok_or("Credit overflow")?;
            // Validate and sum every match. Roll the retained page forward until
            // the requested one, so removing the last row clamps to the last page.
            let index = result.matches;
            result.matches += 1;
            if let Some((page, debts)) = window {
                if debts && entry.kind == "Sales" && entry.due > 0 {
                    result.outstanding.push(Outstanding {
                        number: entry.number.clone(), date: entry.date.clone(),
                        debit: entry.debit, due: entry.due,
                    });
                }
                if index / 25 > page { continue; }
                if index % 25 == 0 { result.rows.clear(); }
            }
            result.rows.push(entry);
        }
        // Roll back any schema initialization on previously empty books.
        Ok(result)
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn phase_d_setup_cost() -> Result<()> {
    use super::super::{Store, sales::text_id, uuid};
    use std::time::Instant;
    let store = Store::new(&std::env::temp_dir().join(text_id(uuid()?)), 10)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let db = &s.authorize(10, Operation::Billing)?.books;
    let setup = || -> Result<()> {
        prepare_invoices(db)?;
        db.execute_batch(PROFILES)?;
        db.execute_batch(REFERENCES)?;
        db.execute_batch(super::orders::ORDERS)?;
        Ok(())
    };
    for state in ["empty", "legacy", "ready"] {
        if state == "legacy" { db.execute_batch(REFERENCES)?; }
        if state == "ready" { setup()?; }
        for _ in 0..5 {
            let tx = db.unchecked_transaction()?;
            let start = Instant::now();
            for _ in 0..20 {
                db.execute_batch("SAVEPOINT sample")?;
                setup()?;
                db.execute_batch("ROLLBACK TO sample; RELEASE sample")?;
            }
            let batches = start.elapsed().as_micros();
            let start = Instant::now();
            for _ in 0..20 { let _ = db.prepare(ACTIVITY); }
            let prepare = start.elapsed().as_micros();
            eprintln!("D21 {state} setup20={batches} prepare20={prepare} us");
            tx.rollback()?;
        }
    }
    db.execute_batch(super::MOVEMENTS)?;
    db.execute_batch(super::planning::PLANS)?;
    for _ in 0..5 {
        let start = Instant::now();
        for _ in 0..100 {
            db.execute_batch(super::MOVEMENTS)?;
            db.execute_batch(super::planning::PLANS)?;
        }
        let ddl = start.elapsed().as_micros();
        let start = Instant::now();
        for _ in 0..100 {
            assert!(db.prepare_cached("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('balances','adjustments','plans','lead_times') HAVING count(*)=4")?.exists([])?);
        }
        let check = start.elapsed().as_micros();
        let start = Instant::now();
        for _ in 0..100 { s.shortcut(10, Operation::Billing)?; }
        eprintln!("D21 ddl100={ddl} check100={check} D22 nonce100={} us",start.elapsed().as_micros());
    }
    Ok(())
}
