use super::super::sales::text_id;
use super::{
    Operation, Result, Session,
    billing::{PROFILES, normalize_date},
    checkout::prepare_invoices,
};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn receipts_settle_opening_then_oldest_sale_once() -> Result<()> {
    use super::super::{Role, StaffChange, Store};
    use super::{
        Item,
        checkout::DraftLine,
        draft::{Buyer, Draft},
        uuid,
    };
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    if let Some(path) = std::env::var_os("SHOPPI_RECEIPT_EXIT") {
        if let Ok(key) = std::env::var("REVERSE_KEY") {
            let s = Store::new(std::path::Path::new(&path), 10)?.unlock(owner)?;
            s.reverse_with(10, &key, || std::process::exit(73))?;
            return Err("Expected interruption".into());
        }
        let s = Store::new(std::path::Path::new(&path), 10)?.unlock(clerk)?;
        let request = serde_json::from_str(&std::env::var("SHOPPI_PAYMENT")?)?;
        s.collect_with(10, &request, || {
            if std::env::var_os("RECEIPT_BEFORE").is_some() {
                std::process::exit(71)
            }
        })?;
        std::process::exit(72)
    }
    let store = Store::new(&root, 10)?;
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    s.manage(10, StaffChange::Create(clerk, Role::Inventor))?;
    let mut settings = s.settings(10)?;
    settings.name = "North".into();
    settings.state = "18".into();
    s.save_settings(10, &settings)?;
    let buyer = s.save_customer(10, "", "Mira", "001", "")?;
    s.save_customer(10, "", "Mira", "002", "")?;
    s.set_opening_debt(10, &buyer, 10000)?;
    let early = s.save_customer(10, "", "Before first invoice", "003", "")?;
    s.set_opening_debt(10, &early, 10000)?;
    let opening_only = Payment {
        submission: uuid()?,
        date: "2026-12-08".into(),
        method: "Cash".into(),
        note: String::new(),
        plan: s.preview_payment(10, &early, 10000)?,
    };
    assert_eq!(s.collect_payment(10, &opening_only)?, "RCPT/20261208/001");
    assert!(s.invoices(10, "", 0, false)?.is_empty());

    let mut product = Item {
        name: "Lamp".into(),
        kind: "Tracked".into(),
        price: 10000,
        opening: 5,
        ..Default::default()
    };
    product.id = s.save_item(10, &product, &[])?;
    let mut d = Draft {
        buyer: Some(Buyer::Existing {
            id: buyer.clone(),
            label: "Mira".into(),
        }),
        payment: "Unpaid".into(),
        ..Default::default()
    };
    d.fields[1] = "2026-12-09".into();
    d.lines.push(DraftLine {
        product,
        units: 1,
        discount: None,
        note: String::new(),
        serials: vec![],
    });
    for number in ["B", "A"] {
        d.submission = uuid()?;
        d.fields[2] = number.into();
        s.checkout(10, &d)?;
    }
    for invalid in [-1, 0, 30001] {
        assert!(s.preview_payment(10, &buyer, invalid).is_err())
    }
    assert!(s.preview_payment(11, &buyer, 100).is_err());
    let full = s.preview_payment(10, &buyer, 30000)?;
    assert_eq!(full.remaining, 0);
    assert_eq!(full.parts[2].label, "B");
    let plan = s.preview_payment(10, &buyer, 15000)?;
    assert_eq!(plan.remaining, 15000);
    assert_eq!(
        (plan.parts[0].invoice.as_ref(), plan.parts[0].amount),
        (None, 10000)
    );
    assert_eq!(
        (plan.parts[1].label.as_str(), plan.parts[1].amount),
        ("A", 5000)
    );
    assert_eq!(s.customers(10, "001")?[0].due, 30000);
    let mut payment = Payment {
        submission: uuid()?,
        date: "2026-12-10".into(),
        method: "UPI".into(),
        note: "Deposit".into(),
        plan,
    };
    assert!(s.collect_payment(11, &payment).is_err());
    s.set_opening_debt(10, &buyer, 12000)?;
    assert!(s.collect_payment(10, &payment).is_err());
    s.set_opening_debt(10, &buyer, 10000)?;
    drop(s);
    for code in [71, 72] {
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.arg("receipts_settle_opening_then_oldest_sale_once")
            .env("SHOPPI_RECEIPT_EXIT", &root)
            .env("SHOPPI_PAYMENT", serde_json::to_string(&payment)?);
        if code == 71 {
            cmd.env("RECEIPT_BEFORE", "1");
        }
        assert_eq!(cmd.status()?.code(), Some(code));
        assert_eq!(
            store.unlock(owner)?.customers(10, "001")?[0].due,
            if code == 71 { 30000 } else { 15000 }
        );
    }
    let s = store.unlock(clerk)?;
    let key = text_id(payment.submission);
    assert!(s.reverse_payment(10, &key).is_err());
    assert_eq!(s.collect_payment(10, &payment)?, "RCPT/20261210/001");
    assert_eq!(
        s.last_payment(10, &buyer)?,
        Some(("RCPT/20261210/001".into(), 15000))
    );
    s.save_customer(10, &buyer, "Mira North", "001", "")?;
    let receipts = s.daybook(10, ("2026-12-10", "2026-12-10"), "Receipt", "")?;
    assert_eq!(receipts.rows.len(), 1);
    let row = &receipts.rows[0];
    assert_eq!(row.key, key);
    assert_eq!(row.party, "Mira");
    assert_eq!(row.number, "RCPT/20261210/001");
    assert_eq!(row.credit, 15000);
    assert_eq!((&*row.method, &*row.detail), ("UPI", "Deposit"));
    assert!(row.parts == payment.plan.parts);
    let copy = s.receipt_document(10, &buyer, &key)?;
    assert_eq!(copy.party, "Mira");
    assert!(copy.parts == payment.plan.parts);
    assert!(s.receipt_document(10, &early, &key).is_err());
    payment.note.clear();
    assert!(s.collect_payment(10, &payment).is_err());
    assert!(s.preview_payment(10, &buyer, 15100).is_err());
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.customers(10, "002")?[0].due, 0);
    assert_eq!(s.customers(10, "001")?[0].opening_due, 0);
    assert_eq!(s.invoice(10, &text_id(d.submission))?.header.due, 5000);
    assert!(s.delete_invoice(10, &text_id(d.submission)).is_err());
    assert!(s.set_opening_debt(10, &buyer, 9999).is_err());
    s.set_opening_debt(10, &buyer, 10000)?;
    assert!(s.reverse_payment(11, &key).is_err());
    assert!(s.reverse_payment(10, "reference-only").is_err());
    drop(s);
    let exit = std::process::Command::new(std::env::current_exe()?)
        .arg("receipts_settle_opening_then_oldest_sale_once")
        .env("SHOPPI_RECEIPT_EXIT", &root)
        .env("REVERSE_KEY", &key)
        .status()?;
    assert_eq!(exit.code(), Some(73));
    let s = store.unlock(owner)?;
    let ledger = s.ledger(10, &buyer)?;
    assert_eq!(ledger.len(), 3);
    assert_eq!(ledger[0].parts.len(), 2);
    assert_eq!(ledger[0].credit, 15000);
    assert_eq!(ledger.iter().map(|v| v.due).sum::<i64>(), 15000);
    assert!(s.ledger(11, &buyer).is_err());
    assert!(s.ledger(10, &s.customers(10, "002")?[0].id)?.is_empty());
    assert_eq!(s.customers(10, "001")?[0].due, 15000);
    s.reverse_payment(10, &key)?;
    s.reverse_payment(10, &key)?;
    let ledger = s.ledger(10, &buyer)?;
    assert_eq!(ledger.len(), 2);
    assert_eq!(ledger.iter().map(|row| row.due).sum::<i64>(), 20000);
    assert!(store.unlock(clerk)?.save_opening(10, &buyer, 0, "2026-01-01", "").is_err());
    assert!(s.save_opening(10, &buyer, 0, "2026-02-30", "").is_err());
    s.save_opening(10, &buyer, 9000, "2025-12-31", "Draft")?;
    s.save_opening(10, &buyer, 10000, "2026-01-01", "Prior year")?;
    s.save_customer(10, &buyer, "Mira Hill", "001", "Hill")?;
    drop(s);
    let s = store.unlock(owner)?;
    let restored = &s.customers(10, "001")?[0];
    assert_eq!(restored.as_of, "2026-01-01");
    assert_eq!(restored.note, "Prior year");
    assert_eq!(restored.id, buyer);
    assert_eq!(s.invoice(10, &text_id(d.submission))?.header.buyer, "Mira");
    assert!(s.customers(10, "002")?[0].note.is_empty());
    assert_eq!((restored.opening_due, restored.due), (10000, 30000));
    payment.submission = uuid()?;
    s.collect_payment(10, &payment)?;
    let copy=text_id(payment.submission);
    for (method, seq) in [("Cash", "003"), ("Bank Transfer", "004")] {
        payment.submission = uuid()?;
        payment.method = method.into();
        payment.plan = s.preview_payment(10, &buyer, 7500)?;
        assert_eq!(
            s.collect_payment(10, &payment)?,
            format!("RCPT/20261210/{seq}")
        );
    }
    assert_eq!(s.customers(10, "001")?[0].due, 0);
    let ledger=s.ledger(10,&buyer)?;
    let saved=ledger.iter().find(|r|r.key==copy).unwrap();
    assert_eq!((saved.parts[0].amount,saved.parts[1].amount,saved.parts[1].left),(10000,5000,5000));
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Allocation {
    pub invoice: Option<String>,
    pub label: String,
    pub amount: i64,
    pub left: i64,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Plan {
    buyer: String,
    pub amount: i64,
    pub parts: Vec<Allocation>,
    pub remaining: i64,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Payment {
    pub submission: [u8; 16],
    pub date: String,
    pub method: String,
    pub note: String,
    pub plan: Plan,
}

fn prepare(tx: &Transaction<'_>) -> Result<()> {
    prepare_invoices(tx)?;
    tx.execute_batch(PROFILES)?;
    Ok(())
}

fn allocate(tx: &Transaction<'_>, company: &str, buyer: &str, amount: i64) -> Result<Plan> {
    if amount <= 0 {
        return Err("Enter a positive payment".into());
    }
    let mut debts = tx.prepare(
        "
    WITH paid AS (
        SELECT invoice,sum(amount) AS amount FROM receipt_allocations
        WHERE company=?1 AND buyer=?2 GROUP BY invoice
    ), debts AS (
        SELECT NULL AS invoice,'Opening debt' AS label,'' AS day,
        amount-coalesce((SELECT amount FROM paid WHERE invoice IS NULL),0) AS due
        FROM opening_debts WHERE company=?1 AND buyer=?2
        UNION ALL
        SELECT h.invoice,h.number,h.business_date,i.grand_total-s.collected-coalesce(p.amount,0)
        FROM sales s JOIN posted_invoices h ON h.company=s.company_id AND h.invoice=s.invoice_id
        JOIN invoices i ON i.company_id=h.company AND i.id=h.invoice
        LEFT JOIN paid p ON p.invoice=h.invoice
        WHERE s.company_id=?1 AND s.buyer=?2
    ) SELECT invoice,label,due FROM debts WHERE due>0 ORDER BY day,label COLLATE BINARY,invoice",
    )?;
    let mut rows = debts.query((company, buyer))?;
    let mut plan = Plan {
        buyer: buyer.into(),
        amount,
        parts: vec![],
        remaining: 0,
    };
    let mut unspent = amount;
    while let Some(row) = rows.next()? {
        let due: i64 = row.get(2)?;
        let applied = unspent.min(due);
        unspent -= applied;
        let left = due - applied;
        plan.remaining = plan.remaining.checked_add(left).ok_or("Balance overflow")?;
        if applied > 0 {
            plan.parts.push(Allocation {
                invoice: row.get(0)?,
                label: row.get(1)?,
                amount: applied,
                left,
            });
        }
    }
    if unspent > 0 {
        return Err("Payment exceeds outstanding balance".into());
    }
    Ok(plan)
}

impl Payment {
    pub fn key(&self) -> String {
        text_id(self.submission)
    }
}

impl Session {
    pub fn receipt_document(&self, id: u64, buyer: &str, key: &str) -> Result<super::accounts::Entry> {
        let a = self.authorize(id, Operation::Export)?;
        let entry = self.ledger(id, buyer)?.into_iter()
            .find(|row| row.kind == "Receipt" && row.key == key)
            .ok_or("Receipt unavailable")?;
        // Legacy receipts may have no name snapshot. A current profile cannot prove the original.
        let mut query = a.books.prepare(
            "SELECT l.position,l.invoice,l.amount
             FROM customer_receipts r JOIN receipt_allocations l
             ON l.company=r.company AND l.receipt=r.id AND l.buyer=r.buyer
             WHERE r.company=? AND r.id=? AND r.buyer=?
             AND json_extract(cast(r.request as text),'$.customer_name')=?
             ORDER BY l.position"
        )?;
        let mut rows = query.query((&a.slots.company, key, buyer, &entry.party))?;
        for (position, part) in entry.parts.iter().enumerate() {
            let row = rows.next()?.ok_or("Missing allocation")?;
            if row.get::<_, usize>(0)? != position || row.get::<_, Option<String>>(1)? != part.invoice
                || row.get::<_, i64>(2)? != part.amount
            {
                return Err("Inconsistent allocation".into());
            }
        }
        if entry.parts.is_empty() || rows.next()?.is_some() {
            return Err("Unbalanced receipt".into());
        }
        Ok(entry)
    }

    pub fn reverse_payment(&self, id: u64, key: &str) -> Result<()> {
        self.reverse_with(id, key, || {})
    }

    fn reverse_with(&self, id: u64, key: &str, before_commit: impl FnOnce()) -> Result<()> {
        let a = self.authorize(id, Operation::ReverseReceipt)?;
        let company = &a.slots.company;
        let tx = Transaction::new_unchecked(&a.books, TransactionBehavior::Immediate)?;
        prepare(&tx)?;
        if tx
            .prepare("SELECT 1 FROM receipt_reversals WHERE company=? AND receipt=?")?
            .exists((company, key))?
        {
            return Ok(());
        }
        // A reference voucher has no locally posted request or live allocation plan.
        let (request, buyer, amount): (Vec<u8>, String, i64) = tx.query_row(
            "SELECT r.request,r.buyer,v.amount FROM customer_receipts r
             JOIN receipt_vouchers v ON v.company=r.company AND v.receipt=r.id
             WHERE r.company=? AND r.id=?",
            (company, key),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let saved: Payment = serde_json::from_slice(&request)?;
        if text_id(saved.submission) != key
            || saved.plan.buyer != buyer
            || saved.plan.amount != amount
            || saved.plan.parts.is_empty()
        {
            return Err("Not a local payment".into());
        }
        // Preserve the original request for audit and retry detection. Only live
        // allocations contribute to balances and prevent invoice deletion.
        let mut remaining = amount;
        for (pos, part) in saved.plan.parts.iter().enumerate() {
            if tx.execute(
                "DELETE FROM receipt_allocations WHERE company=? AND receipt=?
                AND buyer=? AND position=? AND invoice IS ? AND amount=?",
                params![company, key, buyer, pos, part.invoice, part.amount],
            )? != 1
            {
                return Err("Allocation changed".into());
            }
            remaining = remaining
                .checked_sub(part.amount)
                .ok_or("Invalid allocation")?;
        }
        if remaining != 0
            || tx
                .prepare("SELECT 1 FROM receipt_allocations WHERE company=? AND receipt=?")?
                .exists((company, key))?
        {
            return Err("Unbalanced receipt".into());
        }
        tx.execute(
            "DELETE FROM invoice_links WHERE company=? AND kind='allocation' AND source=?",
            (company, key),
        )?;
        tx.execute(
            "INSERT INTO receipt_reversals(company,receipt,actor) VALUES(?,?,?)",
            (company, key, &a.name),
        )?;
        before_commit();
        tx.commit()?;
        Ok(())
    }

    pub fn last_payment(&self, id: u64, buyer: &str) -> Result<Option<(String, i64)>> {
        let a = self.authorize(id, Operation::Billing)?;
        a.books.execute_batch(PROFILES)?;
        Ok(a.books
            .query_row(
                "SELECT v.number,v.amount FROM customer_receipts r
            JOIN receipt_vouchers v ON v.company=r.company AND v.receipt=r.id
            WHERE r.company=? AND r.buyer=? AND NOT EXISTS (SELECT 1 FROM receipt_reversals x WHERE x.company=r.company AND x.receipt=r.id) ORDER BY r.rowid DESC LIMIT 1",
                (&a.slots.company, buyer),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn preview_payment(&self, id: u64, buyer: &str, amount: i64) -> Result<Plan> {
        let a = self.authorize(id, Operation::Billing)?;
        let tx = a.books.unchecked_transaction()?;
        prepare(&tx)?;
        let plan = allocate(&tx, &a.slots.company, buyer, amount)?;
        tx.commit()?;
        Ok(plan)
    }

    pub fn collect_payment(&self, id: u64, p: &Payment) -> Result<String> {
        self.collect_with(id, p, || {})
    }

    fn collect_with(&self, id: u64, p: &Payment, before_commit: impl FnOnce()) -> Result<String> {
        let a = self.authorize(id, Operation::Billing)?;
        self.validate_date(id, &p.date)?;
        let date = normalize_date(&p.date).ok_or("Invalid date")?;
        if p.submission == [0; 16] || !matches!(p.method.as_str(), "Cash" | "UPI" | "Bank Transfer")
        {
            return Err("Invalid receipt".into());
        }
        let company = &a.slots.company;
        let key = text_id(p.submission);
        let mut request = serde_json::to_value(p)?;
        let tx = Transaction::new_unchecked(&a.books, TransactionBehavior::Immediate)?;
        prepare(&tx)?;
        let saved=tx.query_row("SELECT v.number,r.request,r.actor FROM customer_receipts r
          JOIN receipt_vouchers v ON v.company=r.company AND v.receipt=r.id WHERE r.company=? AND r.id=?",
          (company,&key),|r|Ok((r.get::<_,String>(0)?,r.get::<_,Vec<u8>>(1)?,r.get::<_,String>(2)?))).optional()?;
        if let Some((number, original, actor)) = saved {
            if tx
                .prepare("SELECT 1 FROM receipt_reversals WHERE company=? AND receipt=?")?
                .exists((company, &key))?
            {
                return Err("Receipt already reversed".into());
            }
            let mut saved: serde_json::Value = serde_json::from_slice(&original)?;
            if let Some(fields) = saved.as_object_mut() {
                fields.remove("customer_name");
            }
            if saved != request || actor != a.name {
                return Err("Receipt submission already used".into());
            }
            return Ok(number);
        }
        let buyer = &p.plan.buyer;
        if allocate(&tx, company, buyer, p.plan.amount)? != p.plan {
            return Err("Balance changed. Preview again".into());
        }
        let customer: String = tx.query_row(
            "SELECT name FROM buyer_profiles WHERE company=? AND id=?",
            (company, buyer), |row| row.get(0),
        )?;
        request["customer_name"] = customer.into();
        let request = serde_json::to_vec(&request)?;
        let seq:i64=tx.query_row("SELECT coalesce(max(sequence),0)+1 FROM receipt_vouchers WHERE company=? AND business_date=?",(company,&date),|r|r.get(0))?;
        let number = format!("RCPT/{}/{seq:03}", date.replace('-', ""));
        tx.execute(
            "INSERT INTO customer_receipts(company,id,buyer,actor,request) VALUES(?,?,?,?,?)",
            (company, &key, buyer, &a.name, request),
        )?;
        tx.execute(
            "INSERT INTO receipt_vouchers VALUES(?,?,?,?,?,?,?,?)",
            params![
                company,
                key,
                date,
                seq,
                number,
                p.method,
                p.note,
                p.plan.amount
            ],
        )?;
        for (pos, part) in p.plan.parts.iter().enumerate() {
            tx.execute(
                "INSERT INTO receipt_allocations VALUES(?,?,?,?,?,?)",
                params![company, key, buyer, pos, part.invoice, part.amount],
            )?;
            if let Some(invoice) = &part.invoice {
                tx.execute(
                    "INSERT INTO invoice_links VALUES(?,?,'allocation',?)",
                    (company, invoice, &key),
                )?;
            }
        }
        before_commit();
        tx.commit()?;
        Ok(number)
    }
}
