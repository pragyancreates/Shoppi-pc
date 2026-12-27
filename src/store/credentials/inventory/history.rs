use super::{Item, Operation, Result, Session, checkout::DraftLine, draft::Draft};
use rusqlite::{Connection, Row, params};

pub const PAGE: usize = 50;

pub struct Summary {
    pub key: String,
    pub number: String,
    pub date: String,
    pub buyer: String,
    pub total: i64,
    pub due: i64,
    pub first: String,
}

pub struct Invoice {
    pub header: Summary,
    pub lines: Vec<DraftLine>,
    pub tax: [i64; 4],
    pub supply: String,
    pub cashier: String,
    pub payment: String,
}

const SUMMARY: &str = "WITH summary AS (
 SELECT h.invoice,h.number,h.business_date,
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.buyer.New.name'),
          json_extract(nullif(cast(s.request as text),''),'$.buyer.Existing.label'),
          b.name,'Walk-in') AS customer,
 v.amount,v.amount-s.collected AS due,
 coalesce(json_extract(nullif(cast(s.request as text),''),'$.lines[0].product.name'),
    (SELECT description FROM billed_lines WHERE company=h.company AND invoice=h.invoice AND position=0),'') AS first,
 h.taxable,h.cgst,h.sgst,h.igst,h.supply,h.cashier,s.number AS sequence
 FROM posted_invoices h JOIN sales s ON s.company_id=h.company AND s.invoice_id=h.invoice
 JOIN sales_vouchers v ON v.company=h.company AND v.invoice=h.invoice
 LEFT JOIN buyer_profiles b ON b.company=h.company AND b.id=s.buyer WHERE h.company=?1)
 SELECT * FROM summary";

fn header(r: &Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        key: r.get(0)?,
        number: r.get(1)?,
        date: r.get(2)?,
        buyer: r.get(3)?,
        total: r.get(4)?,
        due: r.get(5)?,
        first: r.get(6)?,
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
        let order = if by_number {
            "number COLLATE NOCASE"
        } else {
            "business_date DESC, sequence DESC"
        };
        let sql=format!("{SUMMARY} WHERE instr(lower(number||' '||business_date||' '||customer||' '||first),lower(?2))
            ORDER BY {order} LIMIT ?3 OFFSET ?4");
        let mut q = a.books.prepare(&sql)?;
        let rows = q.query_map(
            params![
                a.slots.company,
                term.trim(),
                PAGE,
                page.checked_mul(PAGE).ok_or("Invalid page")?
            ],
            header,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn invoice(&self, id: u64, key: &str) -> Result<Invoice> {
        let a = self.authorize(id, Operation::Billing)?;
        let tx = a.books.unchecked_transaction()?;
        let company = &a.slots.company;
        let mut result = tx.query_row(
            &format!("{SUMMARY} WHERE invoice=?2"),
            (company, key),
            |r| {
                Ok(Invoice {
                    header: header(r)?,
                    lines: vec![],
                    tax: [r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?],
                    supply: r.get(11)?,
                    cashier: r.get(12)?,
                    payment: String::new(),
                })
            },
        )?;
        let bytes: Vec<u8> = tx.query_row(
            "SELECT request FROM sales WHERE company_id=? AND invoice_id=?",
            (company, key),
            |r| r.get(0),
        )?;
        if !bytes.is_empty() {
            let snapshot: Draft = serde_json::from_slice(&bytes)?;
            result.lines = snapshot.lines;
            result.payment = snapshot.payment;
        }
        if result.lines.is_empty() {
            result.lines = normalized(&tx, company, key)?;
        }
        tx.commit()?;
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
