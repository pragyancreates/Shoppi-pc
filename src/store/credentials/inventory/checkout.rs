use super::super::onboarding::state_code;
use super::{Item, Result};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DraftLine {
    pub product: Item,
    pub units: i64,
    pub discount: Option<i64>,
    pub note: String,
    pub serials: Vec<String>,
}

#[derive(Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Totals {
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
    pub grand: i64,
}

pub fn quote(
    lines: &[DraftLine],
    store: &str,
    buyer: &str,
    place: &str,
    counter: bool,
) -> Result<Totals> {
    let (_, remote) = supply(store, buyer, place, counter)?;
    let mut sum = Totals::default();
    for row in lines {
        let t = row.tax(remote)?;
        sum.taxable = sum
            .taxable
            .checked_add(t.taxable)
            .ok_or("Invoice overflow")?;
        sum.cgst = sum.cgst.checked_add(t.cgst).ok_or("Invoice overflow")?;
        sum.sgst = sum.sgst.checked_add(t.sgst).ok_or("Invoice overflow")?;
        sum.igst = sum.igst.checked_add(t.igst).ok_or("Invoice overflow")?;
        sum.grand = sum.grand.checked_add(t.grand).ok_or("Invoice overflow")?;
    }
    sum.grand = sum.grand.checked_add(50).ok_or("Invoice overflow")? / 100 * 100;
    Ok(sum)
}

fn supply(store: &str, buyer: &str, place: &str, counter: bool) -> Result<(String, bool)> {
    let seller = state_code(store)?;
    if seller.is_empty() {
        return Err("Set the store state before billing".into());
    }
    let target: &str = if counter {
        &seller
    } else {
        [place, buyer, &seller]
            .into_iter()
            .find(|s| !s.trim().is_empty())
            .ok_or("Missing state")?
    };
    let code = state_code(target)?;
    let remote = code != seller;
    Ok((code, remote))
}

impl DraftLine {
    pub fn validate_serials(&self) -> std::result::Result<(), &'static str> {
        if self.serials.is_empty() {
            return Ok(());
        }
        if self.product.kind == "Service" {
            return Err("Services cannot have sold serials.");
        }
        if self.serials.len() > 50 || self.serials.len() as i64 > self.units {
            return Err("Enter at most 50 serials and one per unit.");
        }
        let mut seen = std::collections::HashSet::new();
        for value in &self.serials {
            let serial = value.trim();
            if serial.is_empty() || serial.chars().count() > 120 {
                return Err("Enter 1 to 120 characters per serial.");
            }
            if !seen.insert(serial.to_lowercase()) {
                return Err("Duplicate sold serial.");
            }
        }
        Ok(())
    }

    fn tax(&self, remote: bool) -> Result<Totals> {
        let rate = self.product.gst;
        let off = self.discount.unwrap_or_default();
        if !(0..=10000).contains(&rate)
            || !(0..=10000).contains(&off)
            || self.units <= 0
            || self.product.price < 0
        {
            return Err("Invalid invoice line".into());
        }
        // Round the discounted inclusive amount once. Split its residual tax
        // deterministically: CGST gets floor(tax/2), SGST gets the odd paise.
        let gross = self
            .units
            .checked_mul(self.product.price)
            .ok_or("Line overflow")?;
        let numerator = i128::from(gross) * i128::from(10000 - off);
        let divisor = i128::from(10000 + rate);
        let round = |n: i128, d: i128| i64::try_from((n + d / 2) / d);
        let taxable = round(numerator, divisor)?;
        let grand = round(numerator, 10000)?;
        let tax = grand.checked_sub(taxable).ok_or("Line overflow")?;
        let cgst = if remote { 0 } else { tax / 2 };
        let sgst = if remote { 0 } else { tax - cgst };
        let igst = if remote { tax } else { 0 };
        Ok(Totals {
            taxable,
            cgst,
            sgst,
            igst,
            grand,
        })
    }
}

#[test]
fn sold_serial_session_limits() {
    let mut line = DraftLine {
        product: Item {
            kind: "Tracked".into(),
            ..Default::default()
        },
        units: 51,
        note: String::new(),
        discount: None,
        serials: (1..=50).map(|n| n.to_string()).collect(),
    };
    assert!(line.validate_serials().is_ok());
    line.serials.push("51".into());
    assert!(line.validate_serials().is_err());
    line.serials = vec![" Ab ".into(), "aB".into()];
    assert!(line.validate_serials().is_err());
    line.units = 1;
    line.serials[0] = "CD".into();
    assert!(line.validate_serials().is_err());
}

#[test]
fn inclusive_odd_paise_tax_keeps_the_price_and_assigns_remainder_to_sgst() -> Result<()> {
    let lines = [DraftLine {
        product: Item { price: 11370, gst: 500, ..Item::default() },
        units: 1, discount: None, note: String::new(), serials: vec![],
    }];
    assert_eq!(quote(&lines, "18", "18", "", false)?,
        Totals { taxable: 10829, cgst: 270, sgst: 271, igst: 0, grand: 11400 });
    assert_eq!(quote(&lines, "18", "07", "", false)?,
        Totals { taxable: 10829, cgst: 0, sgst: 0, igst: 541, grand: 11400 });
    let mixed = [500, 1800, 0].map(|gst| DraftLine {
        product: Item { price: 11370, gst, ..Item::default() },
        units: 2, discount: Some(5000), note: String::new(), serials: vec![],
    });
    for line in &mixed {
        let tax = line.tax(false)?;
        assert_eq!(tax.taxable + tax.cgst + tax.sgst, 11370);
    }
    let total = quote(&mixed, "18", "18", "", false)?;
    assert_eq!(total, quote(&mixed, "18", "18", "", false)?);
    assert_eq!(total.taxable + total.cgst + total.sgst, 34110);
    assert_eq!(total.grand, 34100);
    Ok(())
}

#[test]
fn inclusive_after_discount_and_supply_precedence() -> Result<()> {
    for rate in [0, 5, 12, 18, 28] {
        let lines = [DraftLine {
            product: Item {
                price: (100 + rate) * 200,
                gst: rate * 100,
                ..Item::default()
            },
            units: 2,
            discount: Some(5000),
            note: String::new(),
            serials: vec![],
        }];
        let local = Totals {
            taxable: 20000,
            cgst: rate * 100,
            sgst: rate * 100,
            igst: 0,
            grand: 20000 + rate * 200,
        };
        let remote = Totals {
            cgst: 0,
            sgst: 0,
            igst: rate * 200,
            ..local
        };
        assert_eq!(quote(&lines, "18", "", "", false)?, local);
        assert_eq!(quote(&lines, "18", "Delhi", "", false)?, remote);
        assert_eq!(quote(&lines, "18", "07", "Assam", false)?, local);
        assert_eq!(quote(&lines, "18", "07", "07", true)?, local);
        assert!(quote(&lines, "", "07", "", false).is_err());
        assert!(quote(&lines, "18", "", "??", false).is_err());
    }
    Ok(())
}

use super::super::sales::{self, text_id, uuid};
use super::{
    Operation, Session,
    billing::{PROFILES, normalize_date},
    draft::{Buyer, Draft},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn concurrent_daily_numbers_follow_the_company_prefix_and_survive_restart() -> Result<()> {
    use super::super::Store;
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let mut settings = s.settings(10)?;
    settings.name = "North".into();
    settings.state = "18".into();
    settings.prefix = "NW".into();
    s.save_settings(10, &settings)?;
    let mut item = Item {
        name: "Repair".into(),
        kind: "Service".into(),
        price: 1250,
        ..Default::default()
    };
    item.id = s.save_item(10, &item, &[])?;
    let mut draft = Draft {
        payment: "Paid".into(),
        ..Draft::default()
    };
    draft.fields[1] = "9-Dec-26".into();
    draft.lines.push(DraftLine {
        product: item,
        units: 1,
        discount: None,
        note: "Install".into(),
        serials: vec![],
    });
    assert!(s.invoice_hint(10, "2025-02-29").is_err());
    assert_eq!(s.invoice_hint(10, "9-Dec-26")?, "NW/20261209/001");
    let other = store.unlock(owner)?;
    let barrier = std::sync::Barrier::new(2);
    let mut numbers = std::thread::scope(|scope| {
        let start = &barrier;
        let jobs = [s, other].map(|session| {
            let mut sale = draft.clone();
            sale.submission = uuid().unwrap();
            scope.spawn(move || {
                start.wait();
                let receipt = session.checkout(10, &sale).unwrap();
                assert_eq!(receipt.totals.grand, 1300);
                receipt.number
            })
        });
        jobs.map(|j| j.join().unwrap())
    });
    numbers.sort();
    assert_eq!(numbers, ["NW/20261209/001", "NW/20261209/002"]);
    let s = store.unlock(owner)?;
    assert_eq!(s.invoice_hint(10, "20261209")?, "NW/20261209/003");
    assert_eq!(s.invoice_hint(10, "20261210")?, "NW/20261210/001");
    draft.fields[2] = "nw/20261209/002".into();
    draft.submission = uuid()?;
    assert_eq!(
        s.checkout(10, &draft).err().unwrap().to_string(),
        "Invoice number already used"
    );
    assert_eq!(s.invoice_count(10)?, 2);
    for n in 3..=51 {
        draft.submission = uuid()?;
        draft.fields[2] = format!("SALE-{n:02}");
        s.checkout(10, &draft)?;
    }
    let first = s.invoices(10, "", 0, false)?;
    assert_eq!(first.len(), 50);
    assert_eq!(first[0].number, "SALE-51");
    assert_eq!(s.invoices(10, "", 1, false)?.len(), 1);
    let page = s.invoices(10, "Repair", 1, false)?;
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].matches, 51);
    assert!(first.iter().all(|r| r.key != page[0].key));
    assert_eq!(s.invoices(10, "sale-5", 0, true)?[0].number, "SALE-50");
    assert!(s.invoices(11, "", 0, false).is_err());
    let db = &s.authorize(10, Operation::Billing)?.books;
    assert_eq!(
        db.query_row("SELECT count(*) FROM adjustments", [], |r| r
            .get::<_, i64>(0))?,
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM stock_issues", [], |r| r
            .get::<_, i64>(0))?,
        0
    );
    Ok(())
}

const HEADERS: &str = "CREATE TABLE IF NOT EXISTS posted_invoices(
    company TEXT, invoice TEXT, number TEXT NOT NULL COLLATE NOCASE, business_date TEXT NOT NULL,
    cashier TEXT NOT NULL, seller TEXT NOT NULL, supply TEXT NOT NULL, taxable INTEGER NOT NULL,
    cgst INTEGER NOT NULL, sgst INTEGER NOT NULL, igst INTEGER NOT NULL, negative INTEGER NOT NULL,
    PRIMARY KEY(company,invoice), UNIQUE(company,number),
    FOREIGN KEY(company,invoice) REFERENCES sales(company_id,invoice_id)) STRICT;";

pub fn state_options() -> impl Iterator<Item = (String, &'static str)> {
    super::super::onboarding::STATES.iter().enumerate().filter(|(_, name)| !name.is_empty())
        .map(|(n, name)| (format!("{n:02}"), *name))
}

pub fn state_label(input: &str) -> String {
    let code = state_code(input).unwrap_or_default();
    state_options().find(|(n, _)| *n == code)
        .map_or_else(|| input.to_owned(), |(_, name)| format!("{name} ({code})"))
}

impl Session {
    pub fn billing_state(&self, id: u64) -> Result<String> {
        let a = self.authorize(id, Operation::Billing)?;
        state_code(&shop(&a.books)?.0)
    }
}

fn shop(db: &Connection) -> Result<(String, String)> {
    if db.table_exists(None, "company_settings")? {
        return Ok(db.query_row("SELECT state_code,coalesce(nullif(invoice_prefix,''),'INV') FROM company_settings WHERE id=1",[],|r|Ok((r.get(0)?,r.get(1)?)))?);
    }
    let state = if db.table_exists(None, "onboarding")? {
        db.query_row("SELECT state FROM onboarding WHERE id=1", [], |r| r.get(0))?
    } else {
        String::new()
    };
    Ok((state, "INV".into()))
}

fn next_number(db: &Connection, company: &str, prefix: &str, date: &str) -> Result<String> {
    let base = format!("{prefix}/{}/", date.replace('-', ""));
    let mut maximum = 0_u64;
    for table in ["posted_invoices", "deleted_invoices"] {
        if !db.table_exists(None, table)? {
            continue;
        }
        let mut q = db.prepare(&format!(
            "SELECT number FROM {table} WHERE company=? AND number LIKE ?"
        ))?;
        for value in q.query_map((company, format!("{base}%")), |r| r.get::<_, String>(0))? {
            let value = value?;
            let suffix = &value[base.len()..];
            if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
                maximum = maximum.max(suffix.parse()?);
            }
        }
    }
    Ok(format!(
        "{base}{:03}",
        maximum.checked_add(1).ok_or("Invoice sequence exhausted")?
    ))
}

impl Session {
    pub fn invoice_hint(&self, id: u64, date: &str) -> Result<String> {
        self.validate_date(id, date)?;
        let a = self.authorize(id, Operation::Billing)?;
        let (_, prefix) = shop(&a.books)?;
        next_number(
            &a.books,
            &a.slots.company,
            &prefix,
            &normalize_date(date).ok_or("Invalid date")?,
        )
    }

    pub fn preview(
        &self,
        id: u64,
        lines: &[DraftLine],
        buyer: &str,
        place: &str,
        counter: bool,
    ) -> Result<Totals> {
        let a = self.authorize(id, Operation::Billing)?;
        quote(lines, &shop(&a.books)?.0, buyer, place, counter)
    }

    pub fn set_opening_debt(&self, id: u64, buyer: &str, amount: i64) -> Result<()> {
        self.write_opening(id, buyer, amount, None)
    }

    pub fn save_opening(&self, id: u64, buyer: &str, amount: i64, date: &str, note: &str) -> Result<()> {
        self.validate_date(id, date)?;
        let day = super::billing::normalize_date(date).ok_or("Invalid date")?;
        self.write_opening(id, buyer, amount, Some((&day, note.trim())))
    }

    fn write_opening(&self, id: u64, buyer: &str, amount: i64, details: Option<(&str, &str)>) -> Result<()> {
        let a = self.authorize(id, Operation::EditOpeningDebt)?;
        let tx = Transaction::new_unchecked(&a.books, TransactionBehavior::Immediate)?;
        tx.execute_batch(PROFILES)?;
        if tx.execute(
            "INSERT INTO opening_debts SELECT company,id,?3 FROM buyer_profiles
             WHERE company=?1 AND id=?2 AND ?3 >= (SELECT coalesce(sum(amount),0)
             FROM receipt_allocations WHERE company=?1 AND buyer=?2 AND invoice IS NULL)
             ON CONFLICT(company,buyer) DO UPDATE SET amount=excluded.amount",
            (&a.slots.company, buyer, amount),
        )? != 1
        {
            return Err("Unknown customer or debt below allocated payments".into());
        }
        if let Some((day, note)) = details {
            tx.execute("INSERT OR REPLACE INTO opening_details VALUES(?,?,?,?)",
                (&a.slots.company, buyer, day, note))?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn sales_search_matches_a_later_item_once() -> Result<()> {
    assert_eq!(document_fixture("mixed")?.0.tax, [30000, 0, 0, 4100]);
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
pub(crate) fn document_fixture(kind: &str) -> Result<(super::history::Invoice, [String; 4])> {
    use super::super::Store;
    use super::billing::Contact;
    let store = Store::new(&std::env::temp_dir().join(text_id(uuid()?)), 10)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let mut settings = s.settings(10)?;
    settings.name = "North".into();
    settings.state = "18".into();
    settings.holder = "North".into();
    settings.bank = "Demo Bank".into();
    settings.account = "000123".into();
    settings.branch_ifsc = "Test Branch".into();
    s.save_settings(10, &settings)?;
    let buyer = s.save_customer(10, "", "Mira", "001", "")?;
    let mut d = Draft {
        submission: uuid()?,
        buyer: Some(Buyer::Existing { id: buyer.clone(), label: "Mira".into() }),
        payment: "Unpaid".into(),
        ..Default::default()
    };
    d.fields[1] = "2026-12-09".into();
    d.fields[8] = if kind == "local" { "Assam" } else { "Delhi" }.into();
    for (name, price, gst, units) in [("Desk", 11800, 1800, 2), ("Tea", 10500, 500, 1)] {
        if name == "Tea" && kind != "mixed" { break; }
        let mut product = Item {
            name: name.into(), kind: "Tracked".into(), price, gst, opening: 5,
            ..Default::default()
        };
        product.id = s.save_item(10, &product, &[])?;
        d.lines.push(DraftLine { product, units, discount: None, note: String::new(), serials: vec![] });
    }
    let key = text_id(d.submission);
    s.checkout(10, &d)?;
    let saved = s.invoice(10, &key)?;
    if kind == "mixed" {
        let found = s.invoices(10, " tEa ", 0, false)?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].matches, 1);
        assert_eq!(found[0].key, key);
        let book = s.export_daybook(10, ("2026-12-09", "2026-12-09"), "Sales", "tEa")?;
        assert_eq!((book.rows.len(), book.debit), (1, 34100));
        assert_eq!(book.rows[0].detail, "Desk");
        let later = s.daybook_page(10, ("", ""), "Sales", " tEa ", 0)?;
        assert_eq!((later.matches, later.debit), (1, book.debit));
        assert_eq!(later.csv()?, book.csv()?);
        assert_eq!(s.daybook_page(10, ("", ""), "", "DESK", 0)?.matches, 1);
        assert_eq!(s.daybook_page(10, ("", ""), "", "unmatched 茶", 0)?.matches, 0);
        assert!(s.daybook(10, ("", ""), "Receipt", "Tea")?.rows.is_empty());
    }
    s.save_customer_profile(10, &buyer, "Mira", "001", "", &Contact {
        state: if kind == "local" { "Delhi" } else { "Assam" }.into(),
        ..Default::default()
    })?;
    let mut item = d.lines[0].product.clone();
    item.gst = 1200;
    s.save_item(10, &item, &[])?;
    drop(s);
    let session = store.unlock(owner)?;
    let reprint = session.invoice(10, &key)?;
    assert_eq!(saved.tax, reprint.tax);
    assert_eq!(saved.amounts, reprint.amounts);
    Ok((reprint, session.invoice_bank(10)?))
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn partial_sale_reopens_with_full_voucher_stock_and_opening_debt() -> Result<()> {
    use super::super::{Role, StaffChange, Store};
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    if let Some(path) = std::env::var_os("SHOPPI_CHECKOUT_EXIT") {
        let session = Store::new(std::path::Path::new(&path), 10)?.unlock(clerk)?;
        let draft = session.recover(10)?.ok_or("No submission")?;
        session.checkout_with(10, &draft, || {
            if std::env::var_os("BEFORE_COMMIT").is_some() {
                std::process::exit(71);
            }
        })?;
        std::process::exit(72);
    }
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    s.manage(10, StaffChange::Create(clerk, Role::Inventor))?;
    let mut settings = s.settings(10)?;
    settings.name = "North".into();
    settings.state = "18".into();
    s.save_settings(10, &settings)?;
    let buyer = s.save_customer(10, "", "Mira", "", "")?;
    assert!(s.set_opening_debt(11, &buyer, 10000).is_err());
    assert!(s.set_opening_debt(10, "missing", 10000).is_err());
    s.set_opening_debt(10, &buyer, 8000)?;
    s.set_opening_debt(10, &buyer, 10000)?;
    assert_eq!(s.customers(10, "Mira")?[0].opening, 10000);
    let mut item = Item {
        name: "Desk".into(),
        kind: "Tracked".into(),
        price: 11800,
        gst: 1800,
        opening: 5,
        ..Default::default()
    };
    item.id = s.save_item(10, &item, &[])?;
    drop(s);
    let s = store.unlock(clerk)?;
    assert!(s.set_opening_debt(10, &buyer, 0).is_err());
    let mut d = Draft {
        submission: uuid()?,
        payment: "Partial".into(),
        ..Draft::default()
    };
    d.fields[1] = "2026-12-09".into();
    d.fields[9] = "36".into();
    d.lines.push(DraftLine {
        product: item.clone(),
        units: 2,
        discount: None,
        note: String::new(),
        serials: vec!["A".into(), "B".into()],
    });
    assert!(s.checkout(10, &d).is_err());
    d.buyer = Some(Buyer::Existing {
        id: buyer.clone(),
        label: "Mira".into(),
    });
    assert!(s.checkout(11, &d).is_err());
    s.autosave(10, &d)?;
    assert_eq!(s.history(10, &item.id)?.0, 5);
    assert_eq!(s.customers(10, "Mira")?[0].due, 10000);
    let db = &s.authorize(10, Operation::Billing)?.books;
    db.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON adjustments BEGIN SELECT RAISE(ABORT,'fail'); END;")?;
    assert!(s.checkout(10, &d).is_err());
    assert_eq!(s.invoice_count(10)?, 0);
    assert!(s.recover(10)?.is_some());
    db.execute_batch("DROP TRIGGER fail")?;
    drop(s);
    for code in [71, 72] {
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.arg("partial_sale_reopens_with_full_voucher_stock_and_opening_debt")
            .env("SHOPPI_CHECKOUT_EXIT", &root);
        if code == 71 {
            cmd.env("BEFORE_COMMIT", "1");
        }
        assert_eq!(cmd.status()?.code(), Some(code));
        let reopened = store.unlock(clerk)?;
        assert_eq!(reopened.recover(10)?.is_some(), code == 71);
        assert_eq!(reopened.pending_invoice(10)?.is_some(), code == 72);
    }
    assert!(store.unlock(owner)?.pending_invoice(10)?.is_none());
    let s = store.unlock(clerk)?;
    assert!(s.recover(10)?.is_none());
    let receipt = s.checkout(10, &d)?;
    assert_eq!(receipt.number, "INV/20261209/001");
    assert_eq!(s.pending_invoice(10)?.unwrap(), receipt.invoice);
    s.acknowledge(10, &receipt.invoice)?;
    assert!(s.pending_invoice(10)?.is_none());
    let db = &s.authorize(10, Operation::Billing)?.books;
    assert_eq!(
        db.query_row("SELECT count(*),sum(amount) FROM sales_vouchers", [], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?,
        (1, 23600)
    );
    let serials = db
        .prepare(
            "SELECT serial FROM billed_serials JOIN billed_lines USING(company,line)
        WHERE position=0 AND taxable=20000 ORDER BY serial",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(serials, ["A", "B"]);
    let key = text_id(d.submission);
    assert!(s.invoice(11, &key).is_err());
    let saved = s.invoice(10, &key)?;
    assert!(saved.lines == d.lines);
    assert_eq!(s.invoices(10, "Mira", 0, false)?[0].due, 20000);
    assert!(db.execute("UPDATE sales SET request=x'' WHERE invoice_id=?", [&key]).is_err());
    // Simulate a pre-seal book only inside this rollback-only fixture.
    db.execute_batch("SAVEPOINT legacy_receipt;
        DROP TRIGGER immutable_billed_lines;
        DROP TRIGGER immutable_sales;")?;
    db.execute(
        "UPDATE billed_lines SET model='later' WHERE invoice=?",
        [&key],
    )?;
    assert_eq!(Session::read_invoice(db, "10", &key)?.lines[0].product.model, "");
    db.execute("UPDATE sales SET request=x'' WHERE invoice_id=?", [&key])?;
    let fallback = Session::read_invoice(db, "10", &key)?;
    assert_eq!(fallback.lines[0].product.model, "later");
    assert_eq!(fallback.lines[0].serials, ["A", "B"]);
    db.execute_batch("ROLLBACK TO legacy_receipt; RELEASE legacy_receipt;")?;
    assert_eq!(
        receipt.totals,
        Totals {
            taxable: 20000,
            cgst: 1800,
            sgst: 1800,
            igst: 0,
            grand: 23600
        }
    );
    assert_eq!(receipt.due, 20000);
    let book = s.daybook(10, ("2026-12-09", "2026-12-09"), "Sales", "mira")?;
    assert_eq!((book.rows.len(), book.debit, book.credit), (1, 23600, 0));
    assert!(s.daybook(11, ("", ""), "", "").is_err());
    assert!(s.daybook(10, ("2026-12-10", "2026-12-09"), "", "").is_err());
    assert_eq!(s.customers(10, "Mira")?[0].due, 30000);
    assert_eq!(s.history(10, &item.id)?.0, 3);
    assert_eq!(s.invoice_count(10)?, 1);
    let collection = super::receipts::Payment {
        submission: uuid()?,
        date: "2026-12-10".into(),
        method: "Cash".into(),
        note: "Later".into(),
        plan: s.preview_payment(10, &buyer, 15000)?,
    };
    s.collect_payment(10, &collection)?;
    let reprint = s.invoice(10, &key)?;
    assert_eq!(
        (reprint.header.due, reprint.received, reprint.previous),
        (15000, 3600, Some(10000))
    );
    assert_eq!(reprint.amounts, vec![[20000, 1800, 1800, 0, 23600]]);
    store
        .unlock(owner)?
        .reverse_payment(10, &text_id(collection.submission))?;
    assert!(s.autosave(10, &d).is_err());
    d.payment = "Unpaid".into();
    d.fields[9].clear();
    assert!(s.checkout(10, &d).is_err());
    d.submission = uuid()?;
    d.fields[8] = "Delhi".into();
    d.lines[0].units = 4;
    d.lines[0].serials.clear();
    let credit = s.checkout(10, &d)?;
    assert!(credit.negative);
    assert!(
        s.dashboard(10)?
            .stock
            .iter()
            .any(|row| row.key == item.id && row.units == -1 && row.group == 4)
    );
    assert_eq!((credit.totals.igst, credit.due), (7200, 47200));
    assert_eq!(s.history(10, &item.id)?.0, -1);
    d.submission = uuid()?;
    d.buyer = Some(Buyer::New {
        name: "Ren".into(),
        phone: "042".into(),
        village: "Hill".into(),
    });
    d.fields[2] = "DESK-3".into();
    d.lines[0].serials = vec!["ABC".into(), "abc".into()];
    assert!(s.checkout(10, &d).is_err());
    assert!(s.customers(10, "Ren")?.is_empty());
    d.lines[0].serials.pop();
    d.lines[0].serials = vec!["茶".repeat(121)];
    assert!(s.checkout(10, &d).is_err(), "reject overlong sold serial");
    d.lines[0].serials = vec!["茶".repeat(120)];
    assert_eq!(s.checkout(10, &d)?.number, "DESK-3");
    assert_eq!(s.checkout(10, &d)?.number, "DESK-3");
    d.contact[0] = "Changed".into();
    assert!(s.checkout(10, &d).is_err());
    assert_eq!(s.customers(10, "Ren")?[0].due, 47200);
    assert_eq!(s.history(10, &item.id)?.1.len(), 4);
    let deleted = text_id(d.submission);
    for sql in [
        "UPDATE invoices SET grand_total=1 WHERE id=?",
        "UPDATE invoice_items SET quantity=99 WHERE invoice_id=?",
        "UPDATE posted_invoices SET taxable=1 WHERE invoice=?",
        "UPDATE billed_lines SET price=1 WHERE invoice=?",
        "UPDATE billed_serials SET serial='changed' WHERE line IN (SELECT line FROM billed_lines WHERE invoice=?)",
        "DELETE FROM stock_issues WHERE item_id IN (SELECT id FROM invoice_items WHERE invoice_id=?)",
        "DELETE FROM invoice_items WHERE invoice_id=?",
        "DELETE FROM invoices WHERE id=?",
    ] {
        assert!(db.execute(sql, [&deleted]).is_err(), "posted sale accepted {sql}");
    }
    assert!(s.delete_invoice(10, &deleted).is_err());
    let admin = store.unlock(owner)?;
    assert!(admin.delete_invoice(11, &deleted).is_err());
    for kind in ["allocation", "import"] {
        db.execute(
            "INSERT INTO invoice_links VALUES('10',?,?,?)",
            (&deleted, kind, "external"),
        )?;
        assert!(admin.delete_invoice(10, &deleted).is_err());
        assert_eq!(admin.invoice(10, &deleted)?.header.due, 47200);
        db.execute("DELETE FROM invoice_links WHERE invoice=?", [&deleted])?;
    }
    let owner_db = &admin.authorize(10, Operation::Billing)?.books;
    owner_db.execute_batch("CREATE TEMP TRIGGER stop_delete BEFORE DELETE ON invoices BEGIN SELECT RAISE(ABORT,'interrupted'); END;")?;
    assert!(admin.delete_invoice(10, &deleted).is_err());
    assert_eq!(s.history(10, &item.id)?.0, -5);
    assert_eq!(s.customers(10, "Ren")?[0].due, 47200);
    assert_eq!(
        s.invoice(10, &deleted)?.lines[0].serials,
        d.lines[0].serials
    );
    drop(admin);
    let admin = store.unlock(owner)?;
    admin.delete_invoice(10, &deleted)?;
    admin.delete_invoice(10, &deleted)?;
    assert_eq!(s.history(10, &item.id)?.0, -1);
    assert_eq!(s.history(10, &item.id)?.1.len(), 5);
    let report = admin.stock_report(10, 90)?;
    let row = report.iter().find(|r| r.key == item.id).unwrap();
    assert_eq!(row.moves.iter().filter(|m| m.reversed).count(), 2);
    assert_eq!(row.turnover(), 6.);
    let db = &admin.authorize(10, Operation::Billing)?.books;
    db.execute("UPDATE adjustments SET created=datetime('now','-100 days') WHERE sale_invoice=? AND delta>0",[&deleted])?;
    let report = admin.stock_report(10, 90)?;
    assert_eq!(
        report.iter().find(|r| r.key == item.id).unwrap().turnover(),
        6.
    );
    assert_eq!(s.customers(10, "Ren")?[0].due, 0);
    assert_eq!(s.invoice_count(10)?, 2);
    assert!(s.invoice(10, &deleted).is_err());
    assert_eq!(
        db.query_row("SELECT sum(amount) FROM sales_vouchers", [], |r| r
            .get::<_, i64>(0))?,
        70800
    );
    d.contact[0].clear();
    assert!(s.checkout(10, &d).is_err());
    assert!(s.autosave(10, &d).is_err());
    Ok(())
}

pub struct Receipt {
    pub invoice: String,
    pub number: String,
    pub totals: Totals,
    pub due: i64,
    pub negative: bool,
}

const DETAILS:&str = "
CREATE TABLE IF NOT EXISTS invoice_context(
 company TEXT,invoice TEXT,previous INTEGER,seller TEXT NOT NULL,PRIMARY KEY(company,invoice),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS pending_receipts(
 company TEXT, account BLOB, invoice TEXT NOT NULL, PRIMARY KEY(company,account),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS billed_lines(
 company TEXT,line TEXT,invoice TEXT NOT NULL,position INTEGER NOT NULL,product TEXT NOT NULL,
 description TEXT NOT NULL,model TEXT NOT NULL,hsn TEXT NOT NULL,price INTEGER NOT NULL,gst INTEGER NOT NULL,
 discount INTEGER,note TEXT NOT NULL,taxable INTEGER NOT NULL,cgst INTEGER NOT NULL,sgst INTEGER NOT NULL,
 igst INTEGER NOT NULL,total INTEGER NOT NULL,PRIMARY KEY(company,line),UNIQUE(company,invoice,position),
 FOREIGN KEY(company,line) REFERENCES invoice_items(company_id,id),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice)) STRICT;
CREATE TABLE IF NOT EXISTS billed_serials(
 company TEXT,line TEXT,serial TEXT COLLATE NOCASE,PRIMARY KEY(company,line,serial),
 FOREIGN KEY(company,line) REFERENCES billed_lines(company,line)) STRICT;
CREATE TABLE IF NOT EXISTS sales_vouchers(
 company TEXT,invoice TEXT,amount INTEGER NOT NULL,PRIMARY KEY(company,invoice),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice)) STRICT;";

pub(super) fn prepare_invoices(db: &Connection) -> Result<()> {
    for schema in [sales::SCHEMA, HEADERS, DETAILS, super::history::GUARDS] {
        db.execute_batch(schema)?;
    }
    super::history::protect(db)?;
    Ok(())
}

pub(super) fn prepare_stock(db: &Connection) -> Result<()> {
    db.execute_batch(super::MOVEMENTS)?;
    upgrade_movements(db)?;
    // Previous books allowed only non-negative balances. Preserve movement order
    // and the composite foreign key while lifting that restriction for sales.
    if db
        .prepare(
            "SELECT 1 FROM sqlite_schema WHERE name='balances' AND sql LIKE '%CHECK(units>=0)%'",
        )?
        .exists([])?
    {
        db.execute_batch(
            "ALTER TABLE adjustments RENAME TO old_adjustments;
            ALTER TABLE balances RENAME TO old_balances;",
        )?;
        db.execute_batch(super::MOVEMENTS)?;
        db.execute_batch(
            "INSERT INTO balances SELECT * FROM old_balances;
            INSERT INTO adjustments SELECT * FROM old_adjustments ORDER BY rowid;
            DROP TABLE old_adjustments; DROP TABLE old_balances;",
        )?;
    }
    db.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS sale_direction ON adjustments(company,sale_line,delta>0) WHERE sale_line IS NOT NULL")?;
    Ok(())
}

// V1 adjustments have no line identity. Only backfill a one-to-one match
// with a surviving normalized stock issue, its invoice and original cashier.
pub(super) fn upgrade_movements(db: &Connection) -> Result<()> {
    if db
        .prepare("SELECT 1 FROM pragma_table_info('adjustments') WHERE name='sale_line'")?
        .exists([])?
    {
        return Ok(());
    }
    db.execute_batch("SAVEPOINT movement_v2")?;
    let result = migrate_movements(db);
    if result.is_err() {
        db.execute_batch("ROLLBACK TO movement_v2")?;
    }
    db.execute_batch("RELEASE movement_v2")?;
    result
}

fn migrate_movements(db: &Connection) -> Result<()> {
    db.execute_batch(
        "ALTER TABLE adjustments ADD COLUMN sale_invoice TEXT;
        ALTER TABLE adjustments ADD COLUMN sale_line TEXT;",
    )?;
    if db.table_exists(None, "posted_invoices")? && db.table_exists(None, "stock_issues")? {
        db.execute_batch(
            "WITH candidates AS MATERIALIZED (
            SELECT a.rowid movement,h.invoice,s.item_id,
                   count(*) OVER(PARTITION BY a.rowid) lines,
                   count(*) OVER(PARTITION BY s.company_id,s.item_id) movements
            FROM adjustments a JOIN posted_invoices h ON h.company=a.company
                AND h.invoice=substr(a.reason,6) AND a.actor=h.cashier
            JOIN billed_lines l ON l.company=h.company AND l.invoice=h.invoice AND l.product=a.item
            JOIN stock_issues s ON s.company_id=l.company AND s.item_id=l.line
                AND s.product=a.item AND s.units=-a.delta
            WHERE a.reason GLOB 'Sale *')
            UPDATE adjustments SET sale_invoice=c.invoice,sale_line=c.item_id
            FROM candidates c WHERE adjustments.rowid=c.movement AND c.lines=1 AND c.movements=1;",
        )?;
    }
    Ok(())
}

fn collect(d: &Draft, total: i64) -> Result<i64> {
    let value = d.fields[9].trim();
    match d.payment.as_str() {
        "Paid" if value.is_empty() => Ok(total),
        "Unpaid" if value.is_empty() => Ok(0),
        "Partial" => {
            let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
            if !whole.is_empty()
                && fraction.len() <= 2
                && whole
                    .bytes()
                    .chain(fraction.bytes())
                    .all(|b| b.is_ascii_digit())
                && let Ok(amount) = format!("{whole}{fraction:0<2}").parse::<i64>()
                && amount > 0
                && amount < total
            {
                return Ok(amount);
            }
            Err("Enter a partial collection between zero and the total".into())
        }
        _ => Err("Clear partial collection for Paid or Unpaid".into()),
    }
}

fn buyer_id(db: &Connection, company: &str, d: &Draft, due: i64) -> Result<String> {
    if !d.fields[0].trim().is_empty() {
        return Err("Choose a customer or walk-in".into());
    }
    match &d.buyer {
        Some(Buyer::New {
            name,
            phone,
            village,
        }) => {
            if name.trim().is_empty() {
                return Err("Enter a customer name".into());
            }
            let key = text_id(uuid()?);
            db.execute(
                "INSERT INTO buyer_profiles VALUES(?,?,?,?,?)",
                (company, &key, name.trim(), phone.trim(), village.trim()),
            )?;
            if let Some(entry) = &d.entry {
                let contact = super::Contact {
                    address: entry.address.clone(), gstin: entry.gstin.clone(),
                    state: d.fields[7].clone(), ..Default::default()
                };
                contact.validate(phone)?;
                db.execute("INSERT INTO buyer_contacts(company,buyer,email,address,state,postal,gstin)
                    VALUES(?,?,'',?,?,'',?)", (company,&key,&contact.address,&contact.state,&contact.gstin))?;
            }
            Ok(key)
        }
        Some(Buyer::Existing { id, .. }) => {
            if !db
                .prepare("SELECT 1 FROM buyer_profiles WHERE company=? AND id=?")?
                .exists((company, id))?
            {
                return Err("Select a customer in this company".into());
            }
            Ok(id.clone())
        }
        None if due > 0 => Err("Choose a customer for credit".into()),
        None => Ok(String::new()),
    }
}

fn save_line(
    db: &Connection,
    company: &str,
    invoice: &str,
    actor: &str,
    index: usize,
    row: &DraftLine,
    remote: bool,
) -> Result<bool> {
    let p = &row.product;
    if !db
        .prepare(
            "SELECT 1 FROM stock_items WHERE company_id=? AND id=? AND kind=? AND NOT archived",
        )?
        .exists((company, &p.id, &p.kind))?
    {
        return Err("Item no longer available".into());
    }
    if row.note.chars().count() > 500 || (p.kind != "Service" && !row.note.is_empty()) {
        return Err("Check notes and serials".into());
    }
    row.validate_serials()?;
    let line = text_id(uuid()?);
    let t = row.tax(remote)?;
    db.execute(
        "INSERT INTO invoice_items VALUES(?,?,?,?)",
        (company, &line, invoice, row.units.to_string()),
    )?;
    db.execute(
        "INSERT INTO billed_lines VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            company,
            line,
            invoice,
            index,
            p.id,
            p.name,
            p.model,
            p.code,
            p.price,
            p.gst,
            row.discount,
            row.note,
            t.taxable,
            t.cgst,
            t.sgst,
            t.igst,
            t.grand
        ],
    )?;
    for serial in &row.serials {
        db.execute(
            "INSERT INTO billed_serials VALUES(?,?,?)",
            (company, &line, serial.trim()),
        )?;
    }
    if p.kind != "Tracked" {
        return Ok(false);
    }
    db.execute(
        "INSERT INTO stock_issues VALUES(?,?,?,?)",
        (company, &line, &p.id, row.units),
    )?;
    let remaining:i64 = db.query_row("INSERT INTO balances SELECT company_id,id,opening-?3 FROM stock_items
        WHERE company_id=?1 AND id=?2 ON CONFLICT(company,item) DO UPDATE SET units=units-?3 RETURNING units",
        (company,&p.id,row.units),|r|r.get(0))?;
    db.execute(
        "INSERT INTO adjustments(company,item,delta,reason,actor,sale_invoice,sale_line) VALUES(?,?,?,?,?,?,?)",
        (company, &p.id, -row.units, format!("Sale {invoice}"), actor,invoice,&line),
    )?;
    Ok(remaining < 0)
}

impl Session {
    pub fn checkout(&self, id: u64, d: &Draft) -> Result<Receipt> {
        self.checkout_with(id, d, || {})
    }

    pub fn pending_invoice(&self, id: u64) -> Result<Option<String>> {
        let a = self.authorize(id, Operation::Billing)?;
        if !a.books.table_exists(None, "pending_receipts")? {
            return Ok(None);
        }
        Ok(a.books
            .query_row(
                "SELECT invoice FROM pending_receipts WHERE company=? AND account=?",
                (&a.slots.company, a.account.as_slice()),
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn acknowledge(&self, id: u64, invoice: &str) -> Result<()> {
        let a = self.authorize(id, Operation::Billing)?;
        a.books.execute(
            "DELETE FROM pending_receipts WHERE company=? AND account=? AND invoice=?",
            (&a.slots.company, a.account.as_slice(), invoice),
        )?;
        Ok(())
    }

    fn checkout_with(&self, id: u64, d: &Draft, before_commit: impl FnOnce()) -> Result<Receipt> {
        self.commit_invoice(id, d, d, before_commit)
    }

    // Inline entry is normalized for posting. Compare the stored recovery record
    // against the exact editor state, including the pending line and phone prefix.
    pub fn checkout_entry(&self, id: u64, saved: &Draft, invoice: &Draft) -> Result<Receipt> {
        if saved.submission != invoice.submission {
            return Err("Invoice does not match the active draft".into());
        }
        self.commit_invoice(id, saved, invoice, || {})
    }

    fn commit_invoice(&self, id: u64, saved_draft: &Draft, d: &Draft, before_commit: impl FnOnce()) -> Result<Receipt> {
        let a = self.authorize(id, Operation::Billing)?;
        let company = &a.slots.company;
        let invoice = text_id(d.submission);
        let snapshot = serde_json::to_vec(d)?;
        let tx = Transaction::new_unchecked(&a.books, TransactionBehavior::Immediate)?;
        prepare_invoices(&tx)?;
        if tx
            .prepare("SELECT 1 FROM deleted_invoices WHERE company=? AND invoice=?")?
            .exists((company, &invoice))?
        {
            return Err("This sale was deleted".into());
        }
        if let Some((saved,receipt)) = tx.query_row(
            "SELECT s.request,h.number,h.taxable,h.cgst,h.sgst,h.igst,v.amount,s.collected,h.negative
             FROM posted_invoices h JOIN sales s ON h.company=s.company_id AND h.invoice=s.invoice_id
             JOIN sales_vouchers v USING(company,invoice)
             JOIN invoices i ON i.id=h.invoice AND i.company_id=h.company AND i.grand_total=v.amount
             WHERE h.company=? AND h.invoice=? AND h.cashier=?",
            (company,&invoice,&a.name),|r| {
                let grand:i64 = r.get(6)?;
                Ok((r.get::<_,Vec<u8>>(0)?,Receipt{ invoice:invoice.clone(),number:r.get(1)?,
                    totals:Totals{taxable:r.get(2)?,cgst:r.get(3)?,sgst:r.get(4)?,igst:r.get(5)?,grand},
                    due:grand-r.get::<_,i64>(7)?,negative:r.get(8)?}))
            }).optional()? {
            if saved!=snapshot {return Err("Submission content changed".into())}
            return Ok(receipt)
        }
        if d.submission == [0; 16] || d.lines.is_empty() {
            return Err("Add a line first".into());
        }
        if !d.fields[3].trim().is_empty() || !d.fields[10].trim().is_empty() || d.profile.is_some()
        {
            return Err("Finish the current line or customer first".into());
        }
        self.validate_date(id, &d.fields[1])?;
        let date = normalize_date(&d.fields[1]).ok_or("Invalid date")?;
        let (store, prefix) = shop(&tx)?;
        let (place, remote) = supply(&store, &d.fields[7], &d.fields[8], d.counter)?;
        let totals = quote(&d.lines, &store, &d.fields[7], &d.fields[8], d.counter)?;
        let collected = collect(d, totals.grand)?;
        let due = totals.grand - collected;
        let number =
            match d.fields[2].trim() {
                "" => next_number(&tx, company, &prefix, &date)?,
                n if n.len() <= 64
                    && n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b)) =>
                {
                    n.to_owned()
                }
                _ => return Err(
                    "Use letters, digits, slash, dot, dash or underscore for the invoice number"
                        .into(),
                ),
            };
        if tx
            .prepare("SELECT 1 FROM posted_invoices WHERE company=?1 AND number=?2 UNION ALL SELECT 1 FROM deleted_invoices WHERE company=?1 AND number=?2")?
            .exists((company, &number))?
        {
            return Err("Invoice number already used".into());
        }
        tx.execute_batch(PROFILES)?;
        let buyer = buyer_id(&tx, company, d, due)?;
        tx.execute(
            "INSERT INTO invoices VALUES(?,?,?)",
            (company, &invoice, totals.grand),
        )?;
        tx.execute("INSERT INTO sales SELECT ?1,?2,coalesce(max(number),0)+1,?3,?4,?5 FROM sales WHERE company_id=?1",
            params![company,invoice,buyer,collected,snapshot])?;
        tx.execute(
            "INSERT INTO posted_invoices VALUES(?,?,?,?,?,?,?,?,?,?,?,0)",
            params![
                company,
                invoice,
                number,
                date,
                a.name,
                store,
                place,
                totals.taxable,
                totals.cgst,
                totals.sgst,
                totals.igst
            ],
        )?;
        tx.execute(
            "INSERT INTO sales_vouchers VALUES(?,?,?)",
            (company, &invoice, totals.grand),
        )?;
        // Freeze the opening balance and surviving activity in posting order.
        // Business dates may be backdated, and later receipts must not rewrite a bill.
        let previous: Option<i64> = tx.query_row(
            "SELECT coalesce(d.amount,0)+coalesce((SELECT sum(i.grand_total-s.collected)
              FROM sales s JOIN invoices i ON i.company_id=s.company_id AND i.id=s.invoice_id
              WHERE s.company_id=b.company AND s.buyer=b.id AND s.invoice_id<>?3),0)
              -coalesce((SELECT sum(amount) FROM receipt_allocations WHERE company=b.company AND buyer=b.id),0)
             FROM buyer_profiles b LEFT JOIN opening_debts d ON d.company=b.company AND d.buyer=b.id
             WHERE b.company=?1 AND b.id=?2", (company,&buyer,&invoice),|r|r.get(0)).optional()?;
        let seller: String = if tx.table_exists(None, "company_settings")? {
            tx.query_row("SELECT trim(name||' '||address||' '||address_line2||' '||city||' '||pincode||' '||phone||
                CASE WHEN gstin='' THEN '' ELSE ' GSTIN '||gstin END) FROM company_settings WHERE id=1",[],|r|r.get(0))?
        } else {
            String::new()
        };
        tx.execute(
            "INSERT INTO invoice_context VALUES(?,?,?,?)",
            params![company, invoice, previous, seller],
        )?;
        prepare_stock(&tx)?;
        let mut negative = false;
        for (index, row) in d.lines.iter().enumerate() {
            negative |= save_line(&tx, company, &invoice, &a.name, index, row, remote)?;
        }
        if negative {
            tx.execute(
                "UPDATE posted_invoices SET negative=1 WHERE company=? AND invoice=?",
                (company, &invoice),
            )?;
        }
        if tx.table_exists(None, "invoice_drafts")?
            && tx
                .prepare("SELECT 1 FROM invoice_drafts WHERE company=? AND submission=?")?
                .exists((company, &invoice))?
        {
            if tx.execute(
                "DELETE FROM invoice_drafts WHERE company=? AND account=? AND submission=? AND body=?",
                params![company, a.account.as_slice(), invoice, serde_json::to_vec(saved_draft)?],
            )? != 1 {
                return Err("Draft changed or belongs to another cashier".into());
            }
            tx.execute(
                "INSERT INTO pending_receipts VALUES(?,?,?)",
                (company, a.account.as_slice(), &invoice),
            )?;
        }
        tx.execute("INSERT INTO invoice_seals VALUES(?,?)", (company,&invoice))?;
        before_commit();
        tx.commit()?;
        Ok(Receipt {
            invoice,
            number,
            totals,
            due,
            negative,
        })
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn portable_year_restores_every_invoice_and_stock_entry() -> Result<()> {
    use super::super::Store;
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let owner = ("owner", "synthetic year");
    let store = Store::new(&root, 10)?;
    let neighbor = Store::new(&root, 11)?;
    store.setup(owner)?;
    neighbor.setup(owner)?;
    let other = neighbor.unlock(owner)?;
    let s = store.unlock(owner)?;
    let mut shop = s.settings(10)?;
    shop.name = "North".into();
    shop.state = "18".into();
    s.save_settings(10, &shop)?;
    let (master, day, sale) = super::tally::historical_files(&root)?;
    std::fs::write(&day, sale)?;
    let masters = std::fs::read_to_string(&master)?;
    std::fs::write(&master,masters.replace("</ENVELOPE>",r#"<LEDGER NAME="Mill"><GUID>ledger-mill</GUID><PARENT>Sundry Creditors</PARENT></LEDGER></ENVELOPE>"#))?;
    std::fs::write(&day,sale.replace("</ENVELOPE>",r#"<VOUCHER VCHTYPE="Purchase"><GUID>source-purchase</GUID><DATE>20240101</DATE><VOUCHERNUMBER>P/1</VOUCHERNUMBER><PARTYLEDGERNAME>Mill</PARTYLEDGERNAME><AMOUNT>25</AMOUNT></VOUCHER></ENVELOPE>"#))?;
    let bundle = s.review_xml(10, &[master, day])?;
    s.stage_import(10, &bundle)?;
    assert!(s.portable(10, "north", owner).is_err());
    s.commit_import(10, &bundle)?;
    for village in ["West", "East"] {
        s.save_customer(10, "", "Mira", "", village)?;
    }
    let mut draft = Draft {
        payment: "Paid".into(),
        ..Draft::default()
    };
    for kind in ["Tracked", "Service"] {
        let mut item = Item {
            name: kind.into(),
            kind: kind.into(),
            price: 1000,
            lead: Some(4),
            safety: Some(2.),
            opening: if kind == "Tracked" { 1200 } else { 0 },
            ..Default::default()
        };
        item.id = s.save_item(10, &item, &[])?;
        draft.lines.push(DraftLine {
            product: item,
            units: 1,
            discount: None,
            note: String::new(),
            serials: vec![],
        });
    }
    let tracked = &draft.lines[0].product.id;
    for (month, days) in [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        .into_iter()
        .enumerate()
    {
        for day in 1..=days {
            draft.fields[1] = format!("2025-{:02}-{day:02}", month + 1);
            for _ in 0..3 {
                draft.submission = uuid()?;
                let receipt = s.checkout(10, &draft)?;
                s.acknowledge(10, &receipt.invoice)?;
            }
        }
    }
    let mill = s.suppliers(10, "Mill", false, 0)?[0].id.clone();
    s.save_supplier(10, &mill, "Renamed mill", "")?;
    assert_eq!(s.supplier_history(10, &mill)?.total, 2500);
    let lines = [super::orders::Line::new(tracked, 5, 8000)];
    let partial = s.submit_order(10, None, &mill, "", &lines)?;
    let cancelled = s.submit_order(10, None, &mill, "", &lines)?;
    s.cancel_order(10, &cancelled, 1)?;
    let batch = [super::orders::Line::new(tracked, 2, 8000)];
    s.receive(10, &partial, 1, "year", &batch)?;
    let old = s.save_item(
        10,
        &Item {
            name: "Old".into(),
            kind: "Tracked".into(),
            ..Default::default()
        },
        &[],
    )?;
    s.archive_item(10, &old)?;
    let buyer = s.save_customer(10, "", "Opening", "", "")?;
    s.save_opening(10, &buyer, 10000, "2024-12-31", "Prior year")?;
    let payment = super::receipts::Payment {
        submission: uuid()?,
        date: "2025-12-31".into(),
        method: "Cash".into(),
        note: "Year".into(),
        plan: s.preview_payment(10, &buyer, 5000)?,
    };
    s.collect_payment(10, &payment)?;
    s.reverse_payment(10, &text_id(payment.submission))?;
    let backup = root.join("year.shoppi");
    let target = root.join("independent");
    let snapshot = s.portable(10, "north", owner)?;
    snapshot.verify_staging()?;
    assert_eq!(snapshot.manifest["counts"]["posted_invoices"], 1096);
    assert!(snapshot.count() > 1);
    assert!(s.portable(11, "north", owner).is_err());
    s.safety_copy(10, owner, &backup, &snapshot)?;
    if std::env::var("SHOPPI_PHASE").as_deref() == Ok("year-build")
        && std::env::var_os("SHOPPI_DISPOSABLE").is_some() {
        Store::restore(&Store::local_root()?, 10, owner, &backup)?;
    }
    Store::restore(&target, 10, owner, &backup)?;
    let restored = Store::new(&target, 10)?.unlock(owner)?;
    let rebuilt = restored.portable(10, "north", owner)?;
    assert_eq!(snapshot.transfer, rebuilt.transfer);
    assert_eq!(snapshot.manifest, rebuilt.manifest);
    assert_eq!(restored.invoice_count(10)?, 1096);
    let imported = restored.daybook(10, ("2024-01-02", "2024-01-02"), "Sales", "")?;
    assert_eq!(imported.debit, 11750);
    assert_eq!(restored.invoice(10, &imported.rows[0].key)?.header.due, 0);
    assert_eq!(restored.history(10, tracked)?.0, 107);
    assert_eq!(
        restored.supplier_history(10, &mill)?.imports[0].amount,
        2500
    );
    assert_eq!(restored.catalog_item(10, tracked)?.lead, Some(4));
    assert_eq!(restored.order(10, &cancelled)?.status, "Cancelled");
    assert_eq!(
        restored.order(10, &partial)?.status,
        s.order(10, &partial)?.status
    );
    assert_eq!(restored.customers(10, "Opening")?[0].due, 10000);
    assert_eq!(restored.customers(10, "Opening")?[0].note, "Prior year");
    let book = restored.daybook(10, ("2025-01-01", "2025-12-31"), "Sales", "")?;
    assert_eq!((book.rows.len(), book.debit), (1095, 2190000));
    assert_eq!(restored.history(10, tracked)?, s.history(10, tracked)?);
    assert_eq!(restored.customers(10, "Mira")?.len(), 2);
    assert_eq!(restored.invoice_hint(10, "2025-12-31")?, "INV/20251231/004");
    assert_eq!(restored.export(10)?, s.export(10)?);
    assert!(other.export(11)?.is_empty());
    drop((restored, other, s));
    std::fs::remove_dir_all(root)?;
    Ok(())
}

// Recompute from immutable checkout input, without executing the posting path.
#[cfg(any(test, feature = "verifier"))]
pub(in crate::store::credentials) fn verify_documents(db: &Connection) -> Result<()> {
    let mut headers = db.prepare(
        "SELECT p.invoice,s.request,p.number,p.business_date,p.seller,p.supply,
                p.taxable,p.cgst,p.sgst,p.igst,i.grand_total,s.collected
         FROM posted_invoices p JOIN sales s ON s.invoice_id=p.invoice
         JOIN invoices i ON i.id=p.invoice WHERE length(s.request)>0")?;
    let mut lines = db.prepare(
        "SELECT l.line,l.product,l.description,l.model,l.hsn,l.price,l.gst,l.discount,l.note,
                l.taxable,l.cgst,l.sgst,l.igst,l.total,i.quantity,l.position
         FROM billed_lines l JOIN invoice_items i ON i.id=l.line WHERE l.invoice=? ORDER BY l.position")?;
    let mut serials = db.prepare("SELECT serial FROM billed_serials WHERE line=? ORDER BY rowid")?;
    let mut rows = headers.query([])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let draft: Draft = serde_json::from_slice(r.get_ref(1)?.as_blob()?)?;
        let seller: String = r.get(4)?;
        let buyer = &draft.fields[7];
        let place = &draft.fields[8];
        let (code, remote) = supply(&seller, buyer, place, draft.counter)?;
        let totals = quote(&draft.lines, &seller, buyer, place, draft.counter)?;
        if text_id(draft.submission) != id || draft.lines.is_empty()
            || (!draft.fields[2].trim().is_empty() && draft.fields[2].trim() != r.get_ref(2)?.as_str()?)
            || normalize_date(&draft.fields[1]).as_deref() != Some(r.get_ref(3)?.as_str()?)
            || code != r.get_ref(5)?.as_str()?
            || totals != stored_totals(r, 6)?
            || collect(&draft, totals.grand)? != r.get::<_,i64>(11)? {
            return Err("Invoice header differs from checkout".into());
        }
        let mut saved = lines.query([id])?;
        for (pos, item) in draft.lines.iter().enumerate() {
            let line = saved.next()?.ok_or("Missing billed line")?;
            let p = &item.product;
            let numbers = serials.query_map([line.get_ref(0)?.as_str()?], |r| r.get::<_,String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if p.id != line.get_ref(1)?.as_str()? || p.name != line.get_ref(2)?.as_str()?
                || p.model != line.get_ref(3)?.as_str()? || p.code != line.get_ref(4)?.as_str()?
                || p.price != line.get::<_,i64>(5)? || p.gst != line.get::<_,i64>(6)?
                || item.discount != line.get::<_,Option<i64>>(7)? || item.note != line.get_ref(8)?.as_str()?
                || item.tax(remote)? != stored_totals(line, 9)?
                || item.units.to_string() != line.get_ref(14)?.as_str()? || pos != line.get::<_,usize>(15)?
                || !item.serials.iter().map(|n| n.trim()).eq(numbers.iter().map(String::as_str)) {
                return Err("Billed line differs from checkout".into());
            }
        }
        if saved.next()?.is_some() {
            return Err("Unexpected billed line".into());
        }
    }
    Ok(())
}

#[cfg(any(test, feature = "verifier"))]
fn stored_totals(row: &rusqlite::Row<'_>, start: usize) -> rusqlite::Result<Totals> {
    Ok(Totals {
        taxable: row.get(start)?,
        cgst: row.get(start+1)?,
        sgst: row.get(start+2)?,
        igst: row.get(start+3)?,
        grand: row.get(start+4)?,
    })
}

#[cfg(all(test, feature = "encrypted"))]
// Give only the encrypted test harness access to private posting helpers.
#[path = "../../../../tests/synthetic/generator.rs"]
mod synthetic;
