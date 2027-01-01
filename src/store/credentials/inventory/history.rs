use super::{Item, Operation, Result, Session, checkout::DraftLine, draft::Draft};
use rusqlite::{Connection, Row, params};

pub const PAGE: usize = 50;

#[derive(Hash)]
pub struct Summary {
    pub more: bool,
    pub matches: usize,
    pub phone: String,
    pub tax_parts: [i64; 3],
    pub key: String,
    pub number: String,
    pub date: String,
    pub buyer: String,
    pub total: i64,
    pub due: i64,
    pub first: String,
    pub taxable: i64,
    pub gst: i64,
    pub model: String,
    pub lines: usize,
}

pub struct Invoice {
    pub header: Summary,
    pub lines: Vec<DraftLine>,
    pub tax: [i64; 4],
    pub supply: String,
    pub cashier: String,
    pub payment: String,
    pub received: i64,
    pub previous: Option<i64>,
    pub seller: String,
    pub amounts: Vec<[i64; 5]>,
}

const SUMMARY: &str = "WITH summary AS (
 SELECT h.invoice,h.number,h.business_date,
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.buyer.New.name'),
          json_extract(nullif(cast(s.request as text),''),'$.buyer.Existing.label'),
          b.name,'Walk-in') AS customer,
 v.amount,v.amount-s.collected-coalesce((SELECT sum(amount) FROM receipt_allocations
 WHERE company=h.company AND buyer=s.buyer AND invoice=h.invoice),0) AS due,
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.lines[0].product.name'),
    (SELECT description FROM billed_lines WHERE company=h.company AND invoice=h.invoice AND position=0),'') AS first,
 h.taxable,h.cgst,h.sgst,h.igst,h.supply,h.cashier,s.number AS sequence,
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.lines[0].product.model'),''),
 coalesce(json_array_length(nullif(cast(s.request as text),''),'$.lines'),0),
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.buyer.New.phone'),b.phone,'') AS phone
 FROM posted_invoices h JOIN sales s ON s.company_id=h.company AND s.invoice_id=h.invoice
 JOIN sales_vouchers v ON v.company=h.company AND v.invoice=h.invoice
 LEFT JOIN buyer_profiles b ON b.company=h.company AND b.id=s.buyer WHERE h.company=?1)
";

fn header(r: &Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        more: false,
        matches: r.get(17)?,
        phone: r.get(16)?,
        tax_parts: [r.get(8)?, r.get(9)?, r.get(10)?],
        key: r.get(0)?,
        number: r.get(1)?,
        date: r.get(2)?,
        buyer: r.get(3)?,
        total: r.get(4)?,
        due: r.get(5)?,
        first: r.get(6)?,
        taxable: r.get(7)?,
        gst: r.get::<_, i64>(8)? + r.get::<_, i64>(9)? + r.get::<_, i64>(10)?,
        model: r.get(14)?,
        lines: r.get(15)?,
    })
}

impl Session {
    pub fn invoices(
        &self,
        id: u64,
        term: &str,
        page: usize,
        by_number: bool,
    ) -> Result<Vec<Summary>> {
        let a = self.authorize(id, Operation::Billing)?;
        if !a.books.table_exists(None, "posted_invoices")? {
            return Ok(vec![]);
        }
        a.books.execute_batch(super::billing::PROFILES)?;
        let order = if by_number {
            "number COLLATE NOCASE"
        } else {
            "business_date DESC, sequence DESC"
        };
        // Keep the common unfiltered page lazy. A window over the entire
        // projection decodes every invoice before SQLite can apply LIMIT.
        let count = if term.trim().is_empty() {
            "(SELECT count(*) FROM posted_invoices h JOIN sales s ON s.company_id=h.company AND s.invoice_id=h.invoice JOIN sales_vouchers v ON v.company=h.company AND v.invoice=h.invoice WHERE h.company=?1)"
        } else {
            "count(*) OVER ()"
        };
        let sql=format!("{SUMMARY} SELECT *,{count} FROM summary WHERE ?2='' OR instr(lower(number||' '||business_date||' '||customer||' '||phone||' '||first),lower(?2))
            OR EXISTS(SELECT 1 FROM billed_lines l WHERE l.company=?1 AND l.invoice=summary.invoice
                AND instr(lower(l.description),lower(?2)))
            ORDER BY {order},invoice LIMIT ?3 OFFSET ?4");
        let mut q = a.books.prepare(&sql)?;
        let rows = q.query_map(
            params![
                a.slots.company,
                term.trim(),
                PAGE + 1,
                page.checked_mul(PAGE).ok_or("Invalid page")?
            ],
            header,
        )?;
        let mut rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.len() > PAGE {
            rows.pop();
            rows[0].more = true;
        }
        Ok(rows)
    }

    /// Payment instructions for exported bills use the company's current deposit account.
    pub fn invoice_bank(&self, id: u64) -> Result<[String; 4]> {
        let db = &self.authorize(id, Operation::Export)?.books;
        if !db.table_exists(None, "company_settings")? {
            return Ok(Default::default());
        }
        Ok(db.query_row(
            "SELECT holder,bank,account,branch_ifsc FROM company_settings WHERE id=1",
            [],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )?)
    }

    pub fn invoice(&self, id: u64, key: &str) -> Result<Invoice> {
        let a = self.authorize(id, Operation::Billing)?;
        let tx = a.books.unchecked_transaction()?;
        let result = Self::read_invoice(&tx, &a.slots.company, key)?;
        tx.commit()?;
        Ok(result)
    }

    pub(super) fn read_invoice(tx: &Connection, company: &str, key: &str) -> Result<Invoice> {
        tx.execute_batch(super::billing::PROFILES)?;
        let mut result = tx.query_row(
            &format!("{SUMMARY} SELECT *,1 FROM summary WHERE invoice=?2"),
            (company, key),
            |r| {
                Ok(Invoice {
                    header: header(r)?,
                    lines: vec![],
                    tax: [r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?],
                    supply: r.get(11)?,
                    cashier: r.get(12)?,
                    payment: String::new(),
                    received: 0,
                    previous: None,
                    seller: String::new(),
                    amounts: vec![],
                })
            },
        )?;
        let (bytes, received): (Vec<u8>, i64) = tx.query_row(
            "SELECT request,collected FROM sales WHERE company_id=? AND invoice_id=?",
            (company, key),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        result.received = received;
        if tx.table_exists(None, "invoice_context")? {
            use rusqlite::OptionalExtension;
            if let Some((previous, seller)) = tx
                .query_row(
                    "SELECT previous,seller FROM invoice_context WHERE company=? AND invoice=?",
                    (company, key),
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
            {
                result.previous = previous;
                result.seller = seller;
            }
        }
        result.amounts = tx
            .prepare(
                "SELECT taxable,cgst,sgst,igst,total FROM billed_lines
            WHERE company=? AND invoice=? ORDER BY position",
            )?
            .query_map((company, key), |r| {
                Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])
            })?
            .collect::<rusqlite::Result<_>>()?;
        if !bytes.is_empty() {
            let mut snapshot: Draft = serde_json::from_slice(&bytes)?;
            if let Some(entry) = snapshot.entry {
                for value in [entry.phone, entry.address, entry.gstin] {
                    if !value.is_empty() {
                        result.header.buyer.push_str(&format!(" · {value}"));
                    }
                }
                if !entry.terms.is_empty() {
                    snapshot.payment.push_str(&format!(" · {}", entry.terms));
                }
            }
            result.lines = snapshot.lines;
            result.payment = snapshot.payment;
        }
        if result.lines.is_empty() {
            result.lines = normalized(tx, company, key)?;
            if tx.table_exists(None,"invoice_links")? && tx.prepare("SELECT 1 FROM invoice_links WHERE company=? AND invoice=? AND kind='import'")?.exists((company,key))? {
                result.payment="Paid · Tally".into();
            }
        }
        Ok(result)
    }
}

fn normalized(db: &Connection, company: &str, key: &str) -> Result<Vec<DraftLine>> {
    let mut q=db.prepare("SELECT l.line,l.product,l.description,l.model,l.hsn,l.price,l.gst,l.discount,l.note,cast(i.quantity AS INTEGER)
        FROM billed_lines l JOIN invoice_items i ON i.company_id=l.company AND i.id=l.line AND i.invoice_id=l.invoice
        WHERE l.company=? AND l.invoice=? ORDER BY position")?;
    let mut serials =
        db.prepare("SELECT serial FROM billed_serials WHERE company=? AND line=? ORDER BY rowid")?;
    let mut rows = q.query((company, key))?;
    let mut lines = vec![];
    while let Some(r) = rows.next()? {
        let line: String = r.get(0)?;
        lines.push(DraftLine {
            product: Item {
                id: r.get(1)?,
                name: r.get(2)?,
                model: r.get(3)?,
                code: r.get(4)?,
                price: r.get(5)?,
                gst: r.get(6)?,
                ..Default::default()
            },
            discount: r.get(7)?,
            note: r.get(8)?,
            units: r.get(9)?,
            serials: serials
                .query_map((company, line), |s| s.get(0))?
                .collect::<rusqlite::Result<_>>()?,
        });
    }
    Ok(lines)
}

// Receipt allocation and Tally import writers must add their link in the same
// transaction. The foreign key also prevents removing a linked header.
pub(super) const GUARDS:&str="
CREATE TABLE IF NOT EXISTS invoice_links(
 company TEXT, invoice TEXT, kind TEXT CHECK(kind IN ('allocation','import')), source TEXT,
 PRIMARY KEY(company,invoice,kind,source),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice)) STRICT;
CREATE TABLE IF NOT EXISTS deleted_invoices(
 company TEXT, invoice TEXT, number TEXT NOT NULL COLLATE NOCASE, actor TEXT NOT NULL,
 removed TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, PRIMARY KEY(company,invoice), UNIQUE(company,number)) STRICT;
CREATE TRIGGER IF NOT EXISTS prevent_reposting BEFORE INSERT ON invoices
 WHEN EXISTS(SELECT 1 FROM deleted_invoices WHERE company=new.company_id AND invoice=new.id)
 BEGIN SELECT RAISE(ABORT,'Sale already deleted'); END;";

impl Session {
    pub fn delete_invoice(&self, id: u64, key: &str) -> Result<()> {
        let a = self.authorize(id, Operation::DeleteInvoice)?;
        let tx = rusqlite::Transaction::new_unchecked(
            &a.books,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        tx.execute_batch(GUARDS)?;
        let args = (&a.slots.company, key);
        if tx
            .prepare("SELECT 1 FROM deleted_invoices WHERE company=? AND invoice=?")?
            .exists(args)?
        {
            return Ok(());
        }
        if tx
            .prepare("SELECT 1 FROM invoice_links WHERE company=? AND invoice=?")?
            .exists(args)?
        {
            return Err("Cannot delete an allocated or imported invoice".into());
        }
        if tx.execute(
            "INSERT INTO deleted_invoices(company,invoice,number,actor)
            SELECT company,invoice,number,?3 FROM posted_invoices WHERE company=?1 AND invoice=?2",
            (&a.slots.company, key, &a.name),
        )? != 1
        {
            return Err("Invoice unavailable".into());
        }
        {
            super::checkout::prepare_stock(&tx)?;
            // Reverse the original issues even if the catalog has since changed.
            let mut q=tx.prepare("SELECT m.product,m.units,m.item_id FROM stock_issues m JOIN invoice_items i
                ON i.company_id=m.company_id AND i.id=m.item_id WHERE i.company_id=? AND i.invoice_id=?")?;
            let mut rows = q.query(args)?;
            while let Some(r) = rows.next()? {
                let product: String = r.get(0)?;
                let units: i64 = r.get(1)?;
                if units <= 0
                    || tx.execute(
                        "UPDATE balances SET units=units+? WHERE company=? AND item=?",
                        (units, &a.slots.company, &product),
                    )? != 1
                {
                    return Err("Missing stock balance".into());
                }
                tx.execute(
                    "INSERT INTO adjustments(company,item,delta,reason,actor,sale_invoice,sale_line) VALUES(?,?,?,?,?,?,?)",
                    (
                        &a.slots.company,
                        product,
                        units,
                        format!("Reverse sale {key}"),
                        &a.name,key,r.get::<_,String>(2)?,
                    ),
                )?;
            }
        }
        for sql in [
            "DELETE FROM billed_serials WHERE company=?1 AND line IN (SELECT line FROM billed_lines WHERE company=?1 AND invoice=?2)",
            "DELETE FROM stock_issues WHERE company_id=?1 AND item_id IN (SELECT id FROM invoice_items WHERE company_id=?1 AND invoice_id=?2)",
            "DELETE FROM billed_lines WHERE company=? AND invoice=?",
            "DELETE FROM invoice_items WHERE company_id=? AND invoice_id=?",
        ] {
            tx.execute(sql, args)?;
        }
        for sql in [
            "DELETE FROM sales_vouchers WHERE company=? AND invoice=?",
            "DELETE FROM posted_invoices WHERE company=? AND invoice=?",
            "DELETE FROM sales WHERE company_id=? AND invoice_id=?",
            "DELETE FROM invoices WHERE company_id=? AND id=?",
        ] {
            if tx.execute(sql, args)? != 1 {
                return Err("Incomplete sale. Deletion cancelled".into());
            }
        }
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn protect(db: &Connection) -> Result<()> {
    db.execute_batch(
        super::super::backup::known_table("invoice_seals").ok_or("Missing invoice schema")?,
    )?;
    db.execute(
        "INSERT OR IGNORE INTO invoice_seals SELECT company,invoice FROM posted_invoices",
        [],
    )?;
    for (table, company, invoice) in [
        ("invoices", "company_id", "row.id"),
        ("invoice_items", "company_id", "row.invoice_id"),
        ("sales", "company_id", "row.invoice_id"),
        ("posted_invoices", "company", "row.invoice"),
        ("billed_lines", "company", "row.invoice"),
        ("sales_vouchers", "company", "row.invoice"),
        ("invoice_context", "company", "row.invoice"),
        (
            "billed_serials",
            "company",
            "(SELECT invoice FROM billed_lines WHERE company=row.company AND line=row.line)",
        ),
        (
            "stock_issues",
            "company_id",
            "(SELECT invoice_id FROM invoice_items WHERE company_id=row.company_id AND id=row.item_id)",
        ),
    ] {
        let sealed = |row: &str| {
            let key = invoice.replace("row.", &format!("{row}."));
            format!(
                "EXISTS(SELECT 1 FROM invoice_seals WHERE company={row}.{company} AND invoice={key})"
            )
        };
        let old = sealed("old");
        let new = sealed("new");
        let key = invoice.replace("row.", "old.");
        db.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS immutable_{table} BEFORE UPDATE ON {table}
             WHEN {old} OR {new}
             BEGIN SELECT RAISE(ABORT,'Posted invoices are read-only'); END;
             CREATE TRIGGER IF NOT EXISTS guarded_delete_{table} BEFORE DELETE ON {table}
             WHEN {old} AND NOT EXISTS(SELECT 1 FROM deleted_invoices WHERE company=old.{company} AND invoice={key})
             BEGIN SELECT RAISE(ABORT,'Use eligible Admin deletion'); END;
             CREATE TRIGGER IF NOT EXISTS sealed_insert_{table} BEFORE INSERT ON {table}
             WHEN {new}
             BEGIN SELECT RAISE(ABORT,'Posted invoices are read-only'); END;"
        ))?;
    }
    Ok(())
}
