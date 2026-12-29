use super::super::sales::{self, text_id, uuid};
use super::{Item, Operation, Result, Session};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn phone_models_require_exact_normalized_matches_and_keep_ambiguity() -> Result<()> {
    let root = std::env::temp_dir().join(format!("models-{:x?}", uuid()?));
    let store = super::super::Store::new(&root, 108)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    for n in 0..11 {
        s.save_item(108, &Item {
            name: format!("Accessory {n}"), kind: "Tracked".into(), ..Item::default()
        }, &[])?;
    }
    for (name, model) in [("Desk A","Desk  Lamp"),("Desk B","desk lamp"),("Other","Desk lamp XL")] {
        s.save_item(108, &Item { name: name.into(), model: model.into(), kind: "Tracked".into(),
            ..Item::default() }, &[])?;
    }
    let matches = s.model_items(108, " DESK lamp ")?;
    assert_eq!(matches.len(), 2);
    s.archive_item(108, &matches[0].id)?;
    assert_eq!(s.model_items(108, "desk lamp")?.len(), 1);
    assert!(s.model_items(108, "desk")?.is_empty());
    assert!(s.model_items(108, "")?.is_empty());
    assert!(s.model_items(109, "desk lamp").is_err());
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn duplicate_buyers_have_independent_totals_and_drafts_do_not_post() -> Result<()> {
    use super::super::{Line, Sale, Store};
    let root = std::env::temp_dir().join(format!("buyers-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let session = Store::new(&root, id)?.unlock(owner)?;
    let first = session.save_customer(id, "", "Mira", "001", "North")?;
    let second = session.save_customer(id, "", "Mira", "002", "South")?;
    session.save_customer(id, &second, "Mira", "003", "South")?;
    assert!(session.customers(id ^ 1, "").is_err());
    assert_eq!(session.customers(id, "003")?[0].id, second);
    assert_eq!(session.customers(id, "nrt")?[0].id, first);
    assert_eq!(session.buyer_suggestions(id, "nrt")?[0].id, first);
    assert_eq!(session.customer_page(id, "", Some((9, true)), 0, false)?.matches, 2);
    let buyer = u128::from_str_radix(&first.replace('-', ""), 16)?.to_be_bytes();
    session.post(
        id,
        &Sale {
            submission: uuid()?,
            buyer,
            lines: vec![Line {
                product: uuid()?,
                units: 1,
                amount: 23600,
            }],
            collected: 3600,
            note: String::new(),
        },
    )?;
    let people = session.customers(id, "mra")?;
    assert_eq!(people.len(), 2);
    let p = &session.customers(id, "north")?[0];
    assert_eq!((p.count, p.total, p.due), (1, 23600, 20000));
    assert_eq!(session.customers(id, "south")?[0].due, 0);
    let mut details = Contact {
        email: "mira@example.org".into(), address: "12 High Road".into(),
        state: "Assam".into(), postal: "781001".into(), gstin: "18ABCDE1234F1Z5".into(),
    };
    session.save_customer_profile(id, &first, "Mira", "001", "Hill", &details)?;
    drop(session);
    let session = Store::new(&root, id)?.unlock(owner)?;
    let found = &session.customers(id, "18abc")?[0];
    assert_eq!(found.contact, details);
    assert_eq!(found.id, first);
    assert_eq!(session.customers(id, "Hill")?[0].due, 20000);
    details.email = "bad".into();
    assert!(session.save_customer_profile(id, &first, "Mira", "", "", &details).is_err());
    session.save_customer_profile(id, &first, "Mira", "", "", &Contact::default())?;
    assert!(session.customers(id, "18abc")?.is_empty());
    assert_eq!(session.customers(id, "003")?[0].id, second);
    let key = session.save_item(
        id,
        &Item {
            name: "Lamp".into(),
            model: "Desk".into(),
            sku: "D-1".into(),
            barcode: "00123".into(),
            opening: 2,
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    assert_eq!(session.draft_defaults(id)?.1, 2);
    for date in [
        "2024-02-29",
        "29/fEb/24",
        "20240229",
        "29 02 2024",
        "9-Dec-26",
    ] {
        session.validate_date(id, date)?;
    }
    for date in [
        "2025-02-29",
        "2026-04-31",
        "0000-01-01",
        "2026-2-3",
        "31/Apr/26",
        "29/2/23",
    ] {
        assert!(session.validate_date(id, date).is_err())
    }
    assert_eq!(session.exact_item(id, "desk")?.id, key);
    assert_eq!(session.exact_item(id, "LAMP")?.model, "Desk");
    assert!(session.exact_item(id, "Lam").is_err());
    assert_eq!(session.exact_item(id, "d-1")?.id, key);
    assert_eq!(session.exact_item(id, "00123\r")?.id, key);
    assert!(session.exact_item(id ^ 1, "00123").is_err());
    let mut second = session.catalog_item(id, &key)?;
    second.id.clear();
    second.name = "Other lamp".into();
    second.barcode = "00124".into();
    session.save_item(id, &second, &[])?;
    assert!(session.exact_item(id, "Desk").is_err());
    assert!(session.exact_item(id, "D-1").is_err());
    assert_eq!(session.exact_item(id, "00123")?.id, key);
    assert_eq!(session.history(id, &key)?.0, 2);
    assert_eq!(session.invoice_count(id)?, 1);
    assert_eq!(session.draft_defaults(id)?.1, 2);
    Ok(())
}

pub(super) const PROFILES: &str = "CREATE TABLE IF NOT EXISTS buyer_profiles(company TEXT,id TEXT,name TEXT NOT NULL,phone TEXT NOT NULL,village TEXT NOT NULL,PRIMARY KEY(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS opening_debts(company TEXT,buyer TEXT,amount INTEGER NOT NULL CHECK(amount>=0),
PRIMARY KEY(company,buyer), FOREIGN KEY(company,buyer) REFERENCES buyer_profiles(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS buyer_contacts(company TEXT,buyer TEXT,email TEXT NOT NULL,address TEXT NOT NULL,state TEXT NOT NULL,postal TEXT NOT NULL,gstin TEXT NOT NULL,
 PRIMARY KEY(company,buyer), FOREIGN KEY(company,buyer) REFERENCES buyer_profiles(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS opening_details(company TEXT,buyer TEXT,as_of TEXT NOT NULL,note TEXT NOT NULL,
 PRIMARY KEY(company,buyer), FOREIGN KEY(company,buyer) REFERENCES opening_debts(company,buyer)) STRICT;
CREATE TABLE IF NOT EXISTS customer_receipts(
 company TEXT,id TEXT,buyer TEXT NOT NULL,actor TEXT NOT NULL,request BLOB NOT NULL,
 created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,PRIMARY KEY(company,id), UNIQUE(company,id,buyer),
 FOREIGN KEY(company,buyer) REFERENCES buyer_profiles(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS receipt_vouchers(
 company TEXT,receipt TEXT,business_date TEXT NOT NULL,sequence INTEGER NOT NULL,number TEXT NOT NULL,
 method TEXT NOT NULL,note TEXT NOT NULL,amount INTEGER NOT NULL CHECK(amount>0),
 PRIMARY KEY(company,receipt),UNIQUE(company,number),UNIQUE(company,business_date,sequence),
 FOREIGN KEY(company,receipt) REFERENCES customer_receipts(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS receipt_allocations(
 company TEXT,receipt TEXT,buyer TEXT NOT NULL,position INTEGER,invoice TEXT,amount INTEGER NOT NULL CHECK(amount>0),
 PRIMARY KEY(company,receipt,position),FOREIGN KEY(company,receipt,buyer) REFERENCES customer_receipts(company,id,buyer),
 FOREIGN KEY(company,invoice) REFERENCES invoices(company_id,id)) STRICT;
CREATE TABLE IF NOT EXISTS receipt_reversals(
 company TEXT, receipt TEXT, actor TEXT NOT NULL, reversed TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
 PRIMARY KEY(company,receipt), FOREIGN KEY(company,receipt) REFERENCES customer_receipts(company,id)) STRICT;
CREATE INDEX IF NOT EXISTS receipt_due ON receipt_allocations(company,buyer,invoice);";

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Contact {
    pub email: String,
    pub address: String,
    pub state: String,
    pub postal: String,
    pub gstin: String,
}

impl Contact {
    pub fn validate(&self, phone: &str) -> std::result::Result<(), &'static str> {
        if !phone.is_empty() && (!phone.bytes().any(|c| c.is_ascii_digit())
            || !phone.bytes().all(|c| c.is_ascii_digit() || b"+ ()-".contains(&c))) {
            return Err("Enter a phone number using digits and optional dialing punctuation.");
        }
        if !self.email.is_empty() && (self.email.contains(char::is_whitespace)
            || !self.email.split_once('@').is_some_and(|(user, host)| !user.is_empty()
                && !host.contains('@') && host.contains('.') && host.split('.').all(|s| !s.is_empty()))) {
            return Err("Enter an email such as name@example.org.");
        }
        if !self.postal.is_empty() && (self.postal.len() != 6 || !self.postal.bytes().all(|c| c.is_ascii_digit())) {
            return Err("Enter a six-digit postal code.");
        }
        if !self.gstin.is_empty() && (self.gstin.len() != 15 || !self.gstin.bytes().enumerate().all(|(n,c)| match n {
            0..=1 | 7..=10 => c.is_ascii_digit(),
            2..=6 | 11 => c.is_ascii_alphabetic(),
            13 => c == b'Z',
            _ => c.is_ascii_alphanumeric(),
        })) {
            return Err("Check the 15-character GSTIN, for example 18ABCDE1234F1Z5.");
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Customer {
    pub contact: Contact,
    pub as_of: String,
    pub note: String,
    pub id: String,
    pub name: String,
    pub phone: String,
    pub village: String,
    pub count: i64,
    pub receipt_count: i64,
    pub receipts: i64,
    pub total: i64,
    pub due: i64,
    pub opening: i64,
    pub opening_due: i64,
}

#[derive(Default)]
pub struct CustomerPage {
    pub rows: Vec<Customer>,
    pub matches: usize,
    pub debt_count: usize,
    pub debt: i128,
}

// Preserve Rust Unicode lowercase and fuzzy matching rather than SQLite LIKE.
fn install_rank(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    db.create_scalar_function("buyer_rank", 5,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC, |ctx| {
            let term = ctx.get::<String>(4)?;
            let mut best = None;
            for n in 0..4 {
                if let Some(score) = rank(&ctx.get::<String>(n)?, &term) {
                    best = Some(best.map_or(score, |v: u8| v.min(score)));
                    if score == 0 { break; }
                }
            }
            Ok(best.map(i64::from))
        })
}

fn rank(value: &str, term: &str) -> Option<u8> {
    let value = value.to_lowercase();
    if value == term {
        return Some(0);
    }
    if value.starts_with(term) {
        return Some(1);
    }
    if value.contains(term) {
        return Some(2);
    }
    let mut chars = value.chars();
    term.chars().all(|q| chars.any(|c| c == q)).then_some(3)
}

pub(super) fn normalize_date(input: &str) -> Option<String> {
    let text = input.trim();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<_> = text.split(['-', '/', ' ']).collect();
    match parts.as_slice() {
        [year, ..] if matches!(year.len(), 4 | 6 | 8) && parts.iter().all(|s| digits(s)) => {
            let compact = parts.concat();
            if compact.len() != 8 || parts.iter().any(|s| s.len() % 2 != 0) {
                return None;
            }
            Some(format!(
                "{}-{}-{}",
                &compact[..4],
                &compact[4..6],
                &compact[6..]
            ))
        }
        [day, month, year]
            if day.len() <= 2 && digits(day) && matches!(year.len(), 2 | 4) && digits(year) =>
        {
            let month = if month.len() <= 2 && digits(month) {
                month.parse::<usize>().ok()?
            } else {
                [
                    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov",
                    "dec",
                ]
                .iter()
                .position(|name| name.eq_ignore_ascii_case(month))?
                    + 1
            };
            let year = if year.len() == 2 {
                format!("20{year}")
            } else {
                year.to_string()
            };
            Some(format!("{year}-{month:02}-{day:0>2}"))
        }
        _ => None,
    }
}

impl Session {
    pub fn model_items(&self, id: u64, model: &str) -> Result<Vec<Item>> {
        self.authorize(id, Operation::Billing)?;
        let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let target = normalize(model);
        if target.is_empty() { return Ok(vec![]); }
        let mut matches = vec![];
        let mut offset = 0;
        loop {
            let page = self.catalog(id, "", "Active", false, offset)?;
            let more = page.len() > 10;
            matches.extend(page.into_iter().take(10).filter(|item| normalize(&item.model) == target));
            if !more { break; }
            offset += 10;
        }
        Ok(matches)
    }

    pub fn save_customer(
        &self,
        id: u64,
        key: &str,
        name: &str,
        phone: &str,
        village: &str,
    ) -> Result<String> {
        self.save_customer_profile(id, key, name, phone, village, &Contact::default())
    }

    pub fn save_customer_profile(&self, id: u64, key: &str, name: &str, phone: &str,
                                 village: &str, contact: &Contact) -> Result<String> {
        let a = self.authorize(id, Operation::Billing)?;
        contact.validate(phone.trim())?;
        if name.trim().is_empty() {
            return Err("Enter customer name".into());
        }
        a.books.execute_batch(PROFILES)?;
        a.books.execute_batch(sales::SCHEMA)?;
        let (name, phone, village, company) =
            (name.trim(), phone.trim(), village.trim(), &a.slots.company);
        let tx = a.books.unchecked_transaction()?;
        let key = if key.is_empty() {
            let key = text_id(uuid()?);
            tx.execute(
                "INSERT INTO buyer_profiles(name,phone,village,company,id) VALUES(?,?,?,?,?)",
                (name, phone, village, company, &key),
            )?;
            key
        } else {
            if tx.execute(
                "UPDATE buyer_profiles SET name=?,phone=?,village=? WHERE company=? AND id=?",
                (name, phone, village, company, key),
            )? != 1 {
                return Err("Unknown customer".into());
            }
            key.to_owned()
        };
        tx.execute("INSERT OR REPLACE INTO buyer_contacts VALUES(?,?,?,?,?,?,?)",
            (company, &key, &contact.email, &contact.address, &contact.state, &contact.postal, &contact.gstin))?;
        tx.commit()?;
        Ok(key)
    }

    pub fn customers(&self, id: u64, term: &str) -> Result<Vec<Customer>> {
        Ok(self.customer_page(id, term, None, 0, false)?.rows)
    }

    // None is the full ranked lookup. A directory request retains a single
    // page, with activity totals calculated before the outstanding-only filter.
    pub fn customer_page(&self, id: u64, term: &str, request: Option<(usize, bool)>, activity: usize, debt_only: bool) -> Result<CustomerPage> {
        let a = self.authorize(id, Operation::Billing)?;
        let db = &a.books;
        let mut page = CustomerPage::default();
        if !db.table_exists(None, "buyer_profiles")? {
            return Ok(page);
        }
        db.execute_batch(PROFILES)?;
        install_rank(db)?;
        let term = term.trim().to_lowercase();
        let (index, ledger) = request.unwrap_or_default();
        let mut query=db.prepare("WITH purchases AS (
            SELECT s.buyer,count(i.id) AS visits,sum(i.grand_total) AS total,
                   sum(i.grand_total-s.collected) AS unpaid
            FROM sales s JOIN invoices i ON i.company_id=s.company_id AND i.id=s.invoice_id
            WHERE s.company_id=?1 AND s.buyer<>'' GROUP BY s.buyer
        ), paid AS (
            SELECT buyer,count(DISTINCT receipt) AS receipts,sum(amount) AS total,sum(amount) FILTER (WHERE invoice IS NULL) AS opening
            FROM receipt_allocations WHERE company=?1 GROUP BY buyer
        ), ranked AS (
            SELECT b.id,b.name,b.phone,b.village,coalesce(p.visits,0) AS visits,coalesce(p.total,0) AS spend,
            coalesce(p.unpaid,0)+coalesce(d.amount,0)-coalesce(a.total,0) AS due,
            coalesce(d.amount,0),coalesce(d.amount,0)-coalesce(a.opening,0),
            coalesce(c.email,''),coalesce(c.address,''),coalesce(c.state,''),coalesce(c.postal,''),coalesce(c.gstin,''),
            coalesce(o.as_of,''),coalesce(o.note,''),coalesce(a.receipts,0) AS payments,coalesce(a.total,0),
            buyer_rank(b.name,b.phone,b.village,coalesce(c.gstin,''),?2) AS score
            FROM buyer_profiles b LEFT JOIN buyer_contacts c ON c.company=b.company AND c.buyer=b.id
            LEFT JOIN opening_details o ON o.company=b.company AND o.buyer=b.id
            LEFT JOIN opening_debts d ON b.company=d.company AND b.id=d.buyer
            LEFT JOIN purchases p ON p.buyer=b.id LEFT JOIN paid a ON a.buyer=b.id
            WHERE b.company=?1
        )
        SELECT * FROM ranked WHERE score IS NOT NULL AND CASE ?3
            WHEN 1 THEN visits>0 AND payments=0
            WHEN 2 THEN visits=0 AND payments>0
            WHEN 3 THEN visits>0 AND payments>0
            ELSE 1 END
        ORDER BY CASE WHEN ?4 THEN spend END DESC, score, name COLLATE NOCASE, id")?;
        let mut cursor = query.query(rusqlite::params![a.slots.company, term, activity as i64, request.is_some() && !ledger])?;
        while let Some(r) = cursor.next()? {
            let due: i64 = r.get(6)?;
            if ledger && due > 0 {
                page.debt_count += 1;
                page.debt += i128::from(due);
            }
            if ledger && debt_only && due <= 0 { continue; }
            let n = page.matches;
            page.matches += 1;
            if request.is_some() {
                if n / 25 > index { continue; }
                if n % 25 == 0 { page.rows.clear(); }
            }
            page.rows.push(Customer {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                village: r.get(3)?,
                count: r.get(4)?,
                total: r.get(5)?,
                due: r.get(6)?,
                opening: r.get(7)?,
                opening_due: r.get(8)?,
                contact: Contact { email:r.get(9)?, address:r.get(10)?, state:r.get(11)?, postal:r.get(12)?, gstin:r.get(13)? },
                as_of: r.get(14)?,
                note: r.get(15)?,
                receipt_count: r.get(16)?,
                receipts: r.get(17)?,
            });

        }
        Ok(page)
    }

    pub fn buyer_suggestions(&self, id: u64, term: &str) -> Result<Vec<Customer>> {
        let a = self.authorize(id, Operation::Billing)?;
        let db = &a.books;
        if !db.table_exists(None, "buyer_profiles")? { return Ok(vec![]); }
        db.execute_batch(PROFILES)?;
        install_rank(db)?;
        // Rank profiles first. Only six visit counts are needed, no debt or receipt totals.
        let mut q = db.prepare("WITH hits AS MATERIALIZED (
            SELECT b.id,b.name,b.phone,b.village,coalesce(c.address,'') AS address,
                coalesce(c.state,'') AS state,coalesce(c.gstin,'') AS gstin,
                buyer_rank(b.name,b.phone,b.village,coalesce(c.gstin,''),?2) AS score
            FROM buyer_profiles b LEFT JOIN buyer_contacts c ON c.company=b.company AND c.buyer=b.id
            WHERE b.company=?1 AND score IS NOT NULL
            ORDER BY score,b.name COLLATE NOCASE,b.id LIMIT 6
        ), visits AS (
            SELECT s.buyer,count(i.id) AS orders
            FROM sales s JOIN invoices i ON i.company_id=s.company_id AND i.id=s.invoice_id
            WHERE s.company_id=?1 AND s.buyer<>'' AND s.buyer IN (SELECT id FROM hits)
            GROUP BY s.buyer
        )
        SELECT h.*,coalesce(v.orders,0) FROM hits h LEFT JOIN visits v ON v.buyer=h.id
        ORDER BY h.score,h.name COLLATE NOCASE,h.id")?;
        Ok(q.query_map((&a.slots.company, term.trim().to_lowercase()), |r| Ok(Customer {
            id:r.get(0)?, name:r.get(1)?, phone:r.get(2)?, village:r.get(3)?, count:r.get(8)?,
            contact:Contact {address:r.get(4)?, state:r.get(5)?, gstin:r.get(6)?, ..Default::default()},
            ..Default::default()
        }))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn draft_defaults(&self, id: u64) -> Result<(String, i64)> {
        let a = self.authorize(id, Operation::Billing)?;
        let date = a
            .books
            .query_row("SELECT date('now','localtime')", [], |r| r.get(0))?;
        let next = if a.books.table_exists(None, "sales")? {
            a.books.query_row(
                "SELECT coalesce(max(number),0)+1 FROM sales WHERE company_id=?",
                [&a.slots.company],
                |r| r.get(0),
            )?
        } else {
            1
        };
        Ok((date, next))
    }

    pub fn validate_date(&self, id: u64, date: &str) -> Result<()> {
        let a = self.authorize(id, Operation::Billing)?;
        let date = normalize_date(date).ok_or("Invalid date format")?;
        if date.starts_with("0000")
            || !a
                .books
                .prepare("SELECT 1 WHERE date(?1,'+0 days')=?1")?
                .exists([date])?
        {
            return Err("Use a real date in YYYY-MM-DD".into());
        }
        Ok(())
    }

    pub fn catalog_item(&self, id: u64, key: &str) -> Result<Item> {
        self.catalog_page(id, "", "Active", false, 0, Some(key))?
            .pop()
            .ok_or_else(|| "Item unavailable".into())
    }

    pub fn exact_item(&self, id: u64, term: &str) -> Result<Item> {
        let a = self.authorize(id, Operation::Billing)?;
        let term = term.trim();
        if term.is_empty() || !a.books.table_exists(None, "stock_items")? {
            return Err("Enter an existing product or model".into());
        }
        let mut query=a.books.prepare("SELECT id,barcode=?2 FROM stock_items WHERE company_id=?1 AND NOT archived AND
            (barcode=?2 OR name=?2 COLLATE NOCASE OR model=?2 COLLATE NOCASE OR sku=?2 COLLATE NOCASE)
            ORDER BY 2 DESC LIMIT 2")?;
        let keys = query
            .query_map((&a.slots.company, term), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let Some((key, barcode)) = keys.first() else {
            return Err("No match. Check spelling or add an item".into());
        };
        if !barcode && keys.len() > 1 {
            return Err("Multiple matches. Enter a unique barcode".into());
        }
        self.catalog_item(id, key)
    }
}

// Snapshot of 4a2e52b lookup for paired hosted measurements only.
#[cfg(test)]
impl Session {
    pub fn baseline_customers(&self, id: u64, term: &str) -> Result<Vec<Customer>> {
        let a = self.authorize(id, Operation::Billing)?;
        let db = &a.books;
        if !db.table_exists(None, "buyer_profiles")? {
            return Ok(vec![]);
        }
        db.execute_batch(PROFILES)?;
        let term = term.trim().to_lowercase();
        let mut rows = vec![];
        // Aggregate each company history once. Joining sales by company alone
        // otherwise scans all invoices again for every customer on every frame.
        let mut query=db.prepare("WITH purchases AS (
            SELECT s.buyer,count(i.id) AS visits,sum(i.grand_total) AS total,
                   sum(i.grand_total-s.collected) AS unpaid
            FROM sales s JOIN invoices i ON i.company_id=s.company_id AND i.id=s.invoice_id
            WHERE s.company_id=?1 AND s.buyer<>'' GROUP BY s.buyer
        ), paid AS (
            SELECT buyer,count(DISTINCT receipt) AS receipts,sum(amount) AS total,sum(amount) FILTER (WHERE invoice IS NULL) AS opening
            FROM receipt_allocations WHERE company=?1 GROUP BY buyer
        )
            SELECT b.id,b.name,b.phone,b.village,coalesce(p.visits,0),coalesce(p.total,0),
            coalesce(p.unpaid,0)+coalesce(d.amount,0)-coalesce(a.total,0),
            coalesce(d.amount,0),coalesce(d.amount,0)-coalesce(a.opening,0),
            coalesce(c.email,''),coalesce(c.address,''),coalesce(c.state,''),coalesce(c.postal,''),coalesce(c.gstin,''),
            coalesce(o.as_of,''),coalesce(o.note,''),coalesce(a.receipts,0),coalesce(a.total,0)
            FROM buyer_profiles b LEFT JOIN buyer_contacts c ON c.company=b.company AND c.buyer=b.id
            LEFT JOIN opening_details o ON o.company=b.company AND o.buyer=b.id
            LEFT JOIN opening_debts d ON b.company=d.company AND b.id=d.buyer
            LEFT JOIN purchases p ON p.buyer=b.id LEFT JOIN paid a ON a.buyer=b.id
            WHERE b.company=?1 ORDER BY b.name COLLATE NOCASE,b.id")?;
        for row in query.query_map([&a.slots.company], |r| {
            Ok(Customer {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                village: r.get(3)?,
                count: r.get(4)?,
                total: r.get(5)?,
                due: r.get(6)?,
                opening: r.get(7)?,
                opening_due: r.get(8)?,
                contact: Contact { email:r.get(9)?, address:r.get(10)?, state:r.get(11)?, postal:r.get(12)?, gstin:r.get(13)? },
                as_of: r.get(14)?,
                note: r.get(15)?,
                receipt_count: r.get(16)?,
                receipts: r.get(17)?,
            })
        })? {
            let p = row?;
            if let Some(score) = [&p.name, &p.phone, &p.village, &p.contact.gstin]
                .into_iter()
                .filter_map(|v| rank(v, &term))
                .min()
            {
                rows.push((score, p))
            }
        }
        rows.sort_by_key(|r| r.0);
        Ok(rows.into_iter().map(|r| r.1).collect())
    }

}
