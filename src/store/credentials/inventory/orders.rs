use super::*;

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn submitted_order_survives_restart_without_moving_stock() -> Result<()> {
    use super::super::Store;
    let owner = ("owner", "synthetic owner");
    if let Some(root) = std::env::var_os("SHOPPI_DELIVERY_PROBE") {
        let s = Store::new(std::path::Path::new(&root), 72)?.unlock(owner)?;
        let o = s.order(72, "PO/1")?;
        let batch = [Line::new(&o.lines[0].item, 2, 8000)];
        s.receive(72, "PO/1", 3, "first", &batch)?;
        std::process::exit(75);
    }
    let root = std::env::temp_dir().join(new_id()?);
    let store = Store::new(&root, 72)?;
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let mill = s.save_supplier(72, "", "Mill", "")?;
    let leaf = s.save_item(
        72,
        &Item {
            name: "Leaf".into(),
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    let lines = [Line::new(&leaf, 5, 8000)];
    assert!(s.purchase_matches(72, "Leaf")?.is_empty());
    let mut product = s.catalog_item(72, &leaf)?;
    product.model = "M-72".into();
    product.sku = "Leaf-72".into();
    s.save_item(72, &product, &[])?;
    assert_eq!(s.purchase_matches(72, "m-72")?, [leaf.clone()]);
    assert_eq!(s.purchase_matches(72, "leaf-72")?, [leaf.clone()]);
    assert!(s.submit_order(73, None, &mill, "", &lines).is_err());
    let number = s.submit_order(72, None, &mill, "", &lines)?;
    assert_eq!(number, "PO/1");
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.order(72, &number)?.status, "Submitted");
    assert_eq!(s.history(72, &leaf)?.0, 0);
    let service = s.save_item(
        72,
        &Item {
            name: "Delivery".into(),
            kind: "Service".into(),
            code: "9987".into(),
            ..Item::default()
        },
        &[],
    )?;
    let mut revised = lines.to_vec();
    revised.push(Line::new(&service, 1, 2000));
    s.submit_order(72, Some((&number, 1)), &mill, "", &revised)?;
    s.submit_order(72, Some((&number, 2)), &mill, "", &lines)?;
    assert_eq!(s.order(72, &number)?.lines.len(), 1);
    assert_eq!(s.order_history(72, &number)?.removed[0].name, "Delivery");
    assert!(s.order_history(73, &number).is_err());
    let other = s.submit_order(72, None, &mill, "", &revised)?;
    let cancelled = s.submit_order(72, None, &mill, "", &lines)?;
    s.cancel_order(72, &cancelled, 1)?;
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.order(72, &cancelled)?.status, "Cancelled");
    assert_eq!(s.history(72, &leaf)?.0, 0);
    let first = [Line::new(&leaf, 2, 8000)];
    drop(s);
    for code in [74, 75] {
        let mut child = std::process::Command::new(std::env::current_exe()?);
        child
            .arg("submitted_order_survives_restart_without_moving_stock")
            .env("SHOPPI_DELIVERY_PROBE", &root);
        if code == 74 {
            child.env("SHOPPI_STOP_DELIVERY", "1");
        }
        assert_eq!(child.status()?.code(), Some(code));
        let s = store.unlock(owner)?;
        assert_eq!(s.history(72, &leaf)?.0, if code == 74 { 0 } else { 2 });
        assert_eq!(
            s.daybook(72, ("", ""), "Purchase", "")?.credit,
            if code == 74 { 0 } else { 16000 }
        );
    }
    let s = store.unlock(owner)?;
    assert_eq!(s.order(72, &number)?.status, "Submitted");
    assert_eq!(s.history(72, &leaf)?.0, 2);
    assert_eq!(s.receive(72, &number, 3, "first", &first)?, "PO/1");
    assert!(s.receive(72, &other, 1, "first", &first).is_err());
    assert!(
        s.submit_order(72, Some((&number, 4)), &mill, "", &lines)
            .is_err()
    );
    assert!(
        s.receive(72, &number, 4, "too many", &[Line::new(&leaf, 4, 8000)])
            .is_err()
    );
    assert_eq!(
        s.receive(72, &number, 4, "second", &[Line::new(&leaf, 3, 8000)])?,
        "PO/1/R2"
    );
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.order(72, &number)?.status, "Received");
    assert_eq!(s.history(72, &leaf)?.0, 5);
    assert_eq!(s.catalog_item(72, &leaf)?.cost, 8000);
    let book = s.daybook(72, ("", ""), "Purchase", "")?;
    assert_eq!(book.rows.len(), 2);
    assert_eq!(book.credit, 40000);
    let activity = s.supplier_history(72, &mill)?;
    assert_eq!(activity.total, 40000);
    assert_eq!(activity.deliveries.len(), 2);
    assert!(activity.orders.iter().any(|o| o.status == "Cancelled"));
    assert!(s.supplier_history(73, &mill).is_err());
    assert!(
        book.rows
            .iter()
            .any(|v| v.number == "PO/1" && v.credit == 16000)
    );
    let db = &s.authorize(72, Operation::Inventory)?.books;
    db.execute_batch("CREATE TEMP TRIGGER interrupt BEFORE INSERT ON deliveries BEGIN SELECT RAISE(ABORT,'interruption'); END;")?;
    assert!(s.receive(72, &other, 1, "third", &first).is_err());
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.history(72, &leaf)?.0, 5);
    assert_eq!(s.order(72, &other)?.deliveries, 0);
    s.receive(
        72,
        &other,
        1,
        "third",
        &[Line::new(&service, 1, 2500), Line::new(&leaf, 2, 8000)],
    )?;
    assert_eq!(s.catalog_item(72, &service)?.cost, 2500);
    assert!(s.history(72, &service).is_err());
    s.cancel_order(72, &other, 2)?;
    assert_eq!(s.order(72, &other)?.lines[1].received, 1);
    let partial = s.submit_order(72, None, &mill, "", &lines)?;
    s.receive(72, &partial, 1, "fourth", &first)?;
    s.cancel_order(72, &partial, 2)?;
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.order(72, &partial)?.status, "Cancelled");
    assert_eq!(s.history(72, &leaf)?.0, 9);
    assert_eq!(s.daybook(72, ("", ""), "Purchase", &partial)?.credit, 16000);
    let history = s.order_history(72, &partial)?;
    assert_eq!(history.deliveries[0].amount, 16000);
    assert_eq!(history.deliveries[0].lines[0].qty, 2);
    Ok(())
}

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

pub(super) const ORDERS: &str = "
CREATE TABLE IF NOT EXISTS order_dates(company TEXT, number TEXT,created TEXT NOT NULL,PRIMARY KEY(company,number)) STRICT;
CREATE TABLE IF NOT EXISTS purchase_versions(
 company TEXT, number TEXT, revision INTEGER, snapshot TEXT NOT NULL,
 PRIMARY KEY(company,number,revision)) STRICT;
CREATE TABLE IF NOT EXISTS deliveries(
 company TEXT, token TEXT, number TEXT NOT NULL, voucher TEXT NOT NULL,
 supplier TEXT NOT NULL, day TEXT NOT NULL, amount INTEGER NOT NULL,
 request TEXT NOT NULL, actor TEXT NOT NULL,
 PRIMARY KEY(company,token), UNIQUE(company,voucher)) STRICT;";

#[derive(Clone, Serialize, Deserialize)]
pub struct Line {
    pub item: String,
    pub name: String,
    pub qty: i64,
    pub cost: i64,
    pub received: i64,
}

impl Line {
    pub fn new(item: &str, qty: i64, cost: i64) -> Self {
        Self {
            item: item.into(),
            name: String::new(),
            qty,
            cost,
            received: 0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Order {
    pub number: String,
    pub revision: i64,
    pub supplier: String,
    pub party: String,
    pub due: String,
    pub status: String,
    pub lines: Vec<Line>,
    pub deliveries: i64,
}

pub struct Delivery {
    pub voucher: String,
    pub day: String,
    pub amount: i64,
    pub lines: Vec<Line>,
}

#[derive(Default)]
pub struct History {
    pub deliveries: Vec<Delivery>,
    pub removed: Vec<Line>,
}

fn load(db: &Connection, company: &str, number: &str) -> Result<Order> {
    let json:String=db.query_row("SELECT snapshot FROM purchase_versions WHERE company=? AND number=? ORDER BY revision DESC LIMIT 1",(company,number),|r|r.get(0))?;
    Ok(serde_json::from_str(&json)?)
}

fn save(db: &Connection, company: &str, o: &mut Order) -> Result<()> {
    o.revision += 1;
    db.execute(
        "INSERT INTO purchase_versions VALUES(?,?,?,?)",
        (company, &o.number, o.revision, serde_json::to_string(o)?),
    )?;
    Ok(())
}

fn total(lines: &[Line]) -> Result<i64> {
    let mut seen = std::collections::HashSet::new();
    if lines.is_empty() {
        return Err("Add at least one item".into());
    }
    let mut sum = 0i64;
    for l in lines {
        if l.qty <= 0 || l.cost < 0 || !seen.insert(&l.item) {
            return Err("Check quantity, cost and duplicate items".into());
        }
        sum = sum
            .checked_add(l.qty.checked_mul(l.cost).ok_or("Amount overflow")?)
            .ok_or("Total overflow")?;
    }
    Ok(sum)
}

impl Session {
    pub fn orders(&self, id: u64) -> Result<Vec<Order>> {
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        if !db.table_exists(None, "purchase_versions")? {
            return Ok(Vec::new());
        }
        let mut q=db.prepare("SELECT snapshot FROM purchase_versions v WHERE company=? AND revision=(SELECT max(revision) FROM purchase_versions WHERE company=v.company AND number=v.number) ORDER BY rowid DESC")?;
        q.query_map([&a.slots.company], |r| r.get::<_, String>(0))?
            .map(|j| Ok(serde_json::from_str(&j?)?))
            .collect()
    }

    pub fn order(&self, id: u64, number: &str) -> Result<Order> {
        let a = self.authorize(id, Operation::Inventory)?;
        load(&a.books, &a.slots.company, number)
    }

    pub fn order_history(&self, id: u64, number: &str) -> Result<History> {
        let a = self.authorize(id, Operation::Inventory)?;
        let args = (&a.slots.company, number);
        let mut history = History::default();
        let mut previous = Vec::<Line>::new();
        let mut q = a.books.prepare(
            "SELECT snapshot FROM purchase_versions WHERE company=? AND number=? ORDER BY revision",
        )?;
        for json in q.query_map(args, |r| r.get::<_, String>(0))? {
            let order: Order = serde_json::from_str(&json?)?;
            history.removed.extend(
                previous
                    .into_iter()
                    .filter(|l| !order.lines.iter().any(|current| current.item == l.item)),
            );
            previous = order.lines;
        }
        let mut q=a.books.prepare("SELECT voucher,day,amount,request FROM deliveries WHERE company=? AND number=? ORDER BY rowid")?;
        let mut rows = q.query(args)?;
        while let Some(r) = rows.next()? {
            let (_, _, mut lines): (String, i64, Vec<Line>) =
                serde_json::from_str(&r.get::<_, String>(3)?)?;
            for line in &mut lines {
                let source = previous
                    .iter()
                    .find(|o| o.item == line.item)
                    .ok_or("Order line missing")?;
                line.name.clone_from(&source.name);
            }
            history.deliveries.push(Delivery {
                voucher: r.get(0)?,
                day: r.get(1)?,
                amount: r.get(2)?,
                lines,
            });
        }
        Ok(history)
    }

    pub fn submit_order(
        &self,
        id: u64,
        edit: Option<(&str, i64)>,
        supplier: &str,
        due: &str,
        lines: &[Line],
    ) -> Result<String> {
        let a = self.authorize(id, Operation::Inventory)?;
        total(lines)?;
        let due = if due.trim().is_empty() {
            String::new()
        } else {
            self.validate_date(id, due)?;
            billing::normalize_date(due).ok_or("Invalid due date")?
        };
        let c = &a.slots.company;
        let tx = a.books.unchecked_transaction()?;
        tx.execute_batch(ORDERS)?;
        let party = tx.query_row(
            "SELECT name FROM suppliers WHERE company=? AND id=? AND active",
            (c, supplier),
            |r| r.get(0),
        )?;
        let (number, revision) = if let Some((n, rev)) = edit {
            let old = load(&tx, c, n)?;
            if old.status != "Submitted" || old.deliveries != 0 || old.revision != rev {
                return Err("Order locked or changed".into());
            }
            (old.number, rev)
        } else {
            let n: i64 = tx.query_row(
                "SELECT count(*)+1 FROM purchase_versions WHERE company=? AND revision=1",
                [c],
                |r| r.get(0),
            )?;
            (format!("PO/{n}"), 0)
        };
        let mut o = Order {
            number,
            revision,
            supplier: supplier.into(),
            party,
            due,
            status: "Submitted".into(),
            lines: lines.to_vec(),
            deliveries: 0,
        };
        for l in &mut o.lines {
            l.name = tx.query_row(
                "SELECT name FROM stock_items WHERE company_id=? AND id=? AND NOT archived",
                (c, &l.item),
                |r| r.get(0),
            )?;
            l.received = 0;
        }
        if revision==0{
            tx.execute("INSERT INTO order_dates VALUES(?,?,date('now','localtime'))",(c,&o.number))?;
        }
        save(&tx, c, &mut o)?;
        tx.commit()?;
        Ok(o.number)
    }

    pub fn cancel_order(&self, id: u64, number: &str, revision: i64) -> Result<()> {
        let a = self.authorize(id, Operation::Inventory)?;
        let tx = a.books.unchecked_transaction()?;
        let c = &a.slots.company;
        let mut o = load(&tx, c, number)?;
        if o.status != "Submitted" || o.revision != revision {
            return Err("Order locked or changed".into());
        }
        o.status = "Cancelled".into();
        save(&tx, c, &mut o)?;
        tx.commit()?;
        Ok(())
    }
}

impl Session {
    pub fn receive(
        &self,
        id: u64,
        number: &str,
        revision: i64,
        token: &str,
        lines: &[Line],
    ) -> Result<String> {
        let a = self.authorize(id, Operation::Inventory)?;
        let c = &a.slots.company;
        if token.trim().is_empty() {
            return Err("Missing delivery ID".into());
        }
        let amount = total(lines)?;
        let request = serde_json::to_string(&(number, revision, lines))?;
        let tx = rusqlite::Transaction::new_unchecked(
            &a.books,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some((saved, actor, voucher)) = tx
            .query_row(
                "SELECT request,actor,voucher FROM deliveries WHERE company=? AND token=?",
                (c, token),
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?
        {
            if saved != request || actor != a.name {
                return Err("Delivery ID already used".into());
            }
            return Ok(voucher);
        }
        let mut o = load(&tx, c, number)?;
        if o.status != "Submitted" || o.revision != revision {
            return Err("Reload the order".into());
        }
        tx.execute_batch(MOVEMENTS)?;
        o.deliveries += 1;
        let voucher = if o.deliveries == 1 {
            number.to_owned()
        } else {
            format!("{number}/R{}", o.deliveries)
        };
        for line in lines {
            let ordered = o
                .lines
                .iter_mut()
                .find(|l| l.item == line.item)
                .ok_or("Unknown order line")?;
            if line.qty > ordered.qty - ordered.received {
                return Err("Quantity exceeds outstanding order".into());
            }
            ordered.received += line.qty;
            let kind:String=tx.query_row("UPDATE stock_items SET cost=? WHERE company_id=? AND id=? AND NOT archived RETURNING kind",
                (line.cost,c,&line.item),|r|r.get(0))?;
            if kind == "Tracked" {
                tx.execute("INSERT INTO balances SELECT company_id,id,opening+? FROM stock_items WHERE company_id=? AND id=?
                    ON CONFLICT(company,item) DO UPDATE SET units=units+?",(line.qty,c,&line.item,line.qty))?;
                tx.execute(
                    "INSERT INTO adjustments(company,item,delta,reason,actor) VALUES(?,?,?,?,?)",
                    (c, &line.item, line.qty, &voucher, &a.name),
                )?;
            }
        }
        if o.lines.iter().all(|l| l.received == l.qty) {
            o.status = "Received".into()
        }
        save(&tx, c, &mut o)?;
        tx.execute(
            "INSERT INTO deliveries VALUES(?,?,?,?,?,date('now','localtime'),?,?,?)",
            params![c, token, number, voucher, o.party, amount, request, a.name],
        )?;
        #[cfg(test)]
        if std::env::var_os("SHOPPI_STOP_DELIVERY").is_some() {
            std::process::exit(74)
        }
        tx.commit()?;
        Ok(voucher)
    }
}

impl Session {
    pub fn purchase_matches(&self, id: u64, code: &str) -> Result<Vec<String>> {
        let a = self.authorize(id, Operation::Inventory)?;
        if code.trim().is_empty() || !a.books.table_exists(None, "stock_items")? {
            return Ok(vec![]);
        }
        Ok(a.books.prepare("SELECT id FROM stock_items WHERE company_id=?1 AND NOT archived AND
        (barcode=?2 COLLATE NOCASE OR model=?2 COLLATE NOCASE OR sku=?2 COLLATE NOCASE) ORDER BY name,id")?
        .query_map((&a.slots.company,code.trim()),|r|r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }
}
