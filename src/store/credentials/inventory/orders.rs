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
    assert!(s.supplier_history(72, &mill)?.orders.is_empty());
    let leaf = s.save_item(
        72,
        &Item {
            name: "Leaf".into(),
            supplier: mill.clone(),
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
    s.deactivate_supplier(72, &mill)?;
    drop(s);
    let s = store.unlock(owner)?;
    let activity = s.supplier_history(72, &mill)?;
    assert_eq!(activity.items[0].0, leaf);
    assert_eq!(activity.total, 40000);
    s.reactivate_supplier(72, &mill)?;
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
    let partial = s.submit_order(72, None, &mill, "2026-12-31", &lines)?;
    product.name = "Renamed".into();
    product.cost = 7000;
    s.save_item(72, &product, &[])?;
    s.save_supplier(72, &mill, "New mill", "")?;
    s.receive(72, &partial, 1, "fourth", &first)?;
    s.cancel_order(72, &partial, 2)?;
    drop(s);
    let s = store.unlock(owner)?;
    let snapshot = s.order(72, &partial)?;
    assert_eq!(snapshot.status, "Cancelled");
    assert_eq!(snapshot.party, "Mill");
    assert_eq!(snapshot.due, "2026-12-31");
    assert_eq!(snapshot.lines[0].name, "Leaf");
    assert_eq!(snapshot.lines[0].unit, "unit");
    assert_eq!(total(&snapshot.lines)?, 40000);
    assert_eq!(s.history(72, &leaf)?.0, 9);
    assert_eq!(s.daybook(72, ("", ""), "Purchase", &partial)?.credit, 16000);
    let history = s.order_history(72, &partial)?;
    assert_eq!(history.deliveries[0].amount, 16000);
    assert_eq!(history.deliveries[0].lines[0].qty, 2);
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn only_active_company_operators_can_receive_an_open_order() -> Result<()> {
    use super::super::{Role, StaffChange, Store};
    let root = std::env::temp_dir().join(new_id()?);
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    let store = Store::new(&root, 105)?;
    store.setup(owner)?;
    let admin = store.unlock(owner)?;
    admin.manage(105, StaffChange::Create(clerk, Role::Inventor))?;
    let supplier = admin.save_supplier(105, "", "Mill", "")?;
    let other = Store::new(&root, 106)?;
    other.setup(owner)?;
    let neighbor = other.unlock(owner)?;
    let same_name = neighbor.save_supplier(106, "", "Mill", "")?;
    assert!(admin.supplier_history(105, &same_name).is_err());
    let item = admin.save_item(
        105,
        &Item {
            name: "Tea".into(),
            kind: "Tracked".into(),
            cost: 5000,
            ..Item::default()
        },
        &[],
    )?;
    let number = admin.submit_order(105, None, &supplier, "", &[Line::new(&item, 5, 8000)])?;
    let batch = [Line::new(&item, 2, 8000)];
    let mut staff = store.unlock(clerk)?;
    assert_eq!(staff.orders(105)?.len(), 1);
    let mut summaries = vec![];
    staff.visit_orders(105, |row, _| summaries.push(row))?;
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].number, number);
    assert_eq!(summaries[0].lines, (1, Some(40000)));
    assert!(staff.visit_orders(106, |_, _| {}).is_err());
    let order = staff.order(105, &number)?;
    assert!(staff.receive(106, &number, 1, "foreign", &batch).is_err());
    staff.logout();
    assert!(
        staff
            .receive(105, &number, 1, "signed-out", &batch)
            .is_err()
    );
    let staff = store.unlock(clerk)?;
    admin.manage(105, StaffChange::Disable(clerk.0))?;
    assert!(staff.orders(105).is_err());
    assert!(staff.order(105, &number).is_err());
    assert!(
        staff
            .receive(105, &number, order.revision, "disabled", &batch)
            .is_err()
    );
    drop(staff);
    drop(admin);
    let admin = store.unlock(owner)?;
    let unchanged = admin.order(105, &number)?;
    assert_eq!(unchanged.revision, 1);
    assert_eq!(unchanged.status, "Submitted");
    assert_eq!(unchanged.lines[0].received, 0);
    assert_eq!(admin.catalog_item(105, &item)?.cost, 5000);
    assert_eq!(admin.history(105, &item)?, (0, vec![]));
    assert!(admin.order_history(105, &number)?.deliveries.is_empty());
    assert!(
        admin
            .daybook(105, ("", ""), "Purchase", "")?
            .rows
            .is_empty()
    );
    admin.manage(105, StaffChange::Edit(clerk.0, clerk, Role::Inventor))?;
    let staff = store.unlock(clerk)?;
    for _ in 0..2 {
        assert_eq!(staff.receive(105, &number, 1, "accepted", &batch)?, number);
    }
    assert_eq!(neighbor.supplier_history(106, &same_name)?.total, 0);
    assert_eq!(admin.history(105, &item)?.0, 2);
    assert_eq!(admin.order(105, &number)?.deliveries, 1);
    assert_eq!(admin.daybook(105, ("", ""), "Purchase", "")?.credit, 16000);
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    pub qty: i64,
    pub cost: i64,
    pub received: i64,
}

impl Line {
    pub fn new(item: &str, qty: i64, cost: i64) -> Self {
        Self {
            item: item.into(),
            name: String::new(),
            unit: String::new(),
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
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

// Avoid building a map for short orders or a single lookup on a large one.
// Reuse the first line for duplicate IDs, as the original linear search did.
const INDEX_MIN_LINES: usize = 128;

pub(super) struct OrderLines<'a> {
    lines: &'a [Line],
    index: Option<std::collections::HashMap<&'a str, &'a Line>>,
    probes: usize,
}

impl<'a> OrderLines<'a> {
    pub(super) fn new(lines: &'a [Line]) -> Self {
        Self { lines, index: None, probes: 0 }
    }

    fn lookup(&mut self, item: &str) -> Option<&'a Line> {
        if self.lines.len() < INDEX_MIN_LINES || self.probes < INDEX_MIN_LINES / 2 {
            self.probes = self.probes.saturating_add(1);
            return self.lines.iter().find(|line| line.item == item);
        }
        let lines = self.lines;
        let index = self.index.get_or_insert_with(|| {
            let mut map = std::collections::HashMap::with_capacity(lines.len());
            for line in lines {
                map.entry(line.item.as_str()).or_insert(line);
            }
            map
        });
        index.get(item).copied()
    }
}

fn collect_removed(removed: &mut Vec<Line>, previous: Vec<Line>, current: &[Line]) {
    if previous.len() < INDEX_MIN_LINES / 2 || current.len() < INDEX_MIN_LINES {
        removed.extend(previous.into_iter().filter(|l| !current.iter().any(|c| c.item == l.item)));
        return;
    }
    let present: std::collections::HashSet<_> =
        current.iter().map(|line| line.item.as_str()).collect();
    removed.extend(previous.into_iter().filter(|line| !present.contains(line.item.as_str())));
}

#[test]
fn revision_lookup_preserves_removal_order_and_first_labels() {
    for n in [1, 8, 32, 64, 128, 512, 1024] {
        let mut ordered: Vec<_> = (0..n).map(|i| {
            let mut line = Line::new(&format!("item-{i}"), 1, 500);
            line.name = format!("First {i}");
            line.unit = "box".into();
            line
        }).collect();
        ordered.push(Line::new("item-0", 2, 900));
        let mut previous = ordered.clone();
        previous.reverse();
        for line in previous.iter_mut().skip(1).step_by(3) {
            line.item.push_str("-removed");
        }
        let expected: Vec<_> = previous.iter()
            .filter(|l| !ordered.iter().any(|o| o.item == l.item))
            .map(|l| l.item.clone()).collect();
        let mut removed = vec![];
        collect_removed(&mut removed, previous, &ordered);
        assert!(removed.iter().map(|l| &l.item).eq(&expected));

        let mut source = OrderLines::new(&ordered);
        for line in ordered.iter().rev() {
            let first = ordered.iter().find(|o| o.item == line.item).unwrap();
            let found = source.lookup(&line.item).unwrap();
            assert_eq!((&found.name, &found.unit), (&first.name, &first.unit));
        }
        assert!(source.lookup("missing").is_none());
    }
}

impl Delivery {
    // Both the order detail and supplier report display names and units from
    // the order snapshot, even if the current catalog has since changed.
    pub(super) fn from_row(row: &rusqlite::Row<'_>, ordered: &mut OrderLines<'_>) -> Result<Self> {
        let (_, _, mut lines): (String, i64, Vec<Line>) =
            serde_json::from_str(&row.get::<_, String>(3)?)?;
        for line in &mut lines {
            let source = ordered.lookup(&line.item).ok_or("Order line missing")?;
            line.name.clone_from(&source.name);
            line.unit.clone_from(&source.unit);
        }
        Ok(Self {
            voucher: row.get(0)?,
            day: row.get(1)?,
            amount: row.get(2)?,
            lines,
        })
    }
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

pub fn total(lines: &[Line]) -> Result<i64> {
    checked_cost(lines.iter().map(|l| (l.item.as_str(), l.qty, l.cost)))
}

fn checked_cost<'a>(lines: impl ExactSizeIterator<Item = (&'a str, i64, i64)>) -> Result<i64> {
    let mut seen = std::collections::HashSet::new();
    if lines.len() == 0 {
        return Err("Add at least one item".into());
    }
    let mut sum = 0i64;
    for (item, qty, cost) in lines {
        if qty <= 0 || cost < 0 || !seen.insert(item) {
            return Err("Check quantity, cost and duplicate items".into());
        }
        sum = sum
            .checked_add(qty.checked_mul(cost).ok_or("Amount overflow")?)
            .ok_or("Total overflow")?;
    }
    Ok(sum)
}

// Purchase list totals need quantities, costs and duplicate detection, but
// never product labels, notes, delivery history or line editor state.
#[derive(Deserialize)]
struct CostLine {
    item: String,
    qty: i64,
    cost: i64,
}

#[derive(Deserialize)]
pub struct OrderSummary {
    pub number: String,
    pub supplier: String,
    pub party: String,
    pub due: String,
    pub status: String,
    #[serde(deserialize_with = "read_cost")]
    pub lines: (usize, Option<i64>),
}

fn read_cost<'de, D: serde::Deserializer<'de>>(input: D) -> std::result::Result<(usize, Option<i64>), D::Error> {
    let lines = Vec::<CostLine>::deserialize(input)?;
    let cost = checked_cost(lines.iter().map(|l| (l.item.as_str(), l.qty, l.cost)));
    Ok((lines.len(), cost.ok()))
}

impl Session {
    pub fn visit_orders(&self, id: u64, mut visit: impl FnMut(OrderSummary, Option<String>)) -> Result<()> {
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        if !db.table_exists(None, "purchase_versions")? {
            return Ok(());
        }
        // Same tie-break as the original stable sort on newest revisions.
        // Sort keys only so the sorter does not hold every JSON document.
        let dates = if db.table_exists(None, "order_dates")? {
            "SELECT company,number,created FROM order_dates"
        } else {
            "SELECT NULL AS company,NULL AS number,NULL AS created WHERE 0"
        };
        let mut q = db.prepare(&format!("SELECT (SELECT snapshot FROM purchase_versions WHERE rowid=list.k),list.created FROM (
            SELECT v.rowid AS k,d.created FROM purchase_versions v
            LEFT JOIN ({dates}) d USING(company,number)
            WHERE v.company=?1 AND v.revision=(SELECT max(revision) FROM purchase_versions
                WHERE company=v.company AND number=v.number)
            ORDER BY d.created DESC,v.rowid DESC LIMIT -1
        ) list"))?;
        let mut rows = q.query([&a.slots.company])?;
        while let Some(row) = rows.next()? {
            visit(serde_json::from_str(row.get_ref(0)?.as_str()?)?, row.get(1)?);
        }
        Ok(())
    }
}

pub struct ImportedPurchase {
    pub id: String,
    pub number: String,
    pub date: String,
    pub note: String,
    pub amount: i64,
}

pub struct SupplierHistory {
    pub items: Vec<(String, String)>,
    pub orders: Vec<Order>,
    pub deliveries: Vec<Delivery>,
    pub imports: Vec<ImportedPurchase>,
    pub total: i64,
}

impl Session {
    pub fn order_suppliers(&self, id: u64) -> Result<Vec<(String, String)>> {
        let a = self.authorize(id, Operation::Inventory)?;
        if !a.books.table_exists(None, "suppliers")? {
            return Ok(vec![]);
        }
        Ok(a.books
            .prepare(
                "SELECT id,name FROM suppliers WHERE company=? ORDER BY name COLLATE NOCASE,id",
            )?
            .query_map([&a.slots.company], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn supplier_history(&self, id: u64, supplier: &str) -> Result<SupplierHistory> {
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        let c = &a.slots.company;
        let name: String = db.query_row(
            "SELECT name FROM suppliers WHERE company=? AND id=?",
            (c, supplier),
            |r| r.get(0),
        )?;
        let mut items = vec![];
        if db.table_exists(None, "stock_items")? {
            items = db.prepare("SELECT id,name FROM stock_items WHERE company_id=? AND supplier=? ORDER BY name,id")?
                .query_map((c, supplier), |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
        }
        let orders: Vec<_> = self
            .orders(id)?
            .into_iter()
            .filter(|o| o.supplier == supplier)
            .collect();
        let mut deliveries = vec![];
        for order in &orders {
            if order.deliveries > 0 {
                deliveries.extend(self.order_history(id, &order.number)?.deliveries);
            }
        }
        // Older reference vouchers carry only a name. Include inactive names in the ambiguity check.
        let mut imports = vec![];
        if db.table_exists(None, "reference_vouchers")? {
            imports = db.prepare("SELECT id,number,business_date,particulars,max(debit,credit)
                FROM reference_vouchers WHERE company=?1 AND kind='Purchase' AND party=?2 COLLATE NOCASE
                AND (SELECT count(*) FROM suppliers WHERE company=?1 AND name=?2 COLLATE NOCASE)=1
                ORDER BY business_date DESC,id")?
                .query_map((c, name), |r| Ok(ImportedPurchase {
                    id: r.get(0)?, number: r.get(1)?, date: r.get(2)?, note: r.get(3)?, amount: r.get(4)?,
                }))?.collect::<rusqlite::Result<_>>()?;
        }
        let total = deliveries
            .iter()
            .map(|d| d.amount)
            .chain(imports.iter().map(|v| v.amount))
            .try_fold(0i64, i64::checked_add)
            .ok_or("Purchase total overflow")?;
        Ok(SupplierHistory {
            items,
            orders,
            deliveries,
            imports,
            total,
        })
    }

    pub fn order_dates(&self, id: u64) -> Result<std::collections::HashMap<String, String>> {
        let a = self.authorize(id, Operation::Inventory)?;
        if !a.books.table_exists(None, "order_dates")? {
            return Ok(Default::default());
        }
        let mut q = a
            .books
            .prepare("SELECT number,created FROM order_dates WHERE company=?")?;
        Ok(
            q.query_map([&a.slots.company], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?,
        )
    }

    pub fn order_filter_date(&self, id: u64, input: &str) -> Result<String> {
        if input.trim().is_empty() {
            return Ok(String::new());
        }
        self.validate_date(id, input)?;
        billing::normalize_date(input).ok_or_else(|| "Invalid date".into())
    }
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
            collect_removed(&mut history.removed, previous, &order.lines);
            previous = order.lines;
        }
        let mut q=a.books.prepare("SELECT voucher,day,amount,request FROM deliveries WHERE company=? AND number=? ORDER BY rowid")?;
        let mut rows = q.query(args)?;
        let mut source = OrderLines::new(&previous);
        while let Some(r) = rows.next()? {
            history.deliveries.push(Delivery::from_row(r, &mut source)?);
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
        self.submit_order_with_notes(id, edit, supplier, due, lines, None)
    }

    pub fn submit_order_with_notes(
        &self,
        id: u64,
        edit: Option<(&str, i64)>,
        supplier: &str,
        due: &str,
        lines: &[Line],
        notes: Option<&str>,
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
        let (number, revision, previous_notes) = if let Some((n, rev)) = edit {
            let old = load(&tx, c, n)?;
            if old.status != "Submitted" || old.deliveries != 0 || old.revision != rev {
                return Err("Order locked or changed".into());
            }
            (old.number, rev, old.notes)
        } else {
            let n: i64 = tx.query_row(
                "SELECT count(*)+1 FROM purchase_versions WHERE company=? AND revision=1",
                [c],
                |r| r.get(0),
            )?;
            (format!("PO/{n}"), 0, String::new())
        };
        let mut o = Order {
            number,
            revision,
            supplier: supplier.into(),
            notes: notes.map_or(previous_notes, |s| s.trim().to_owned()),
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
            // Local stock is recorded in whole units, including untracked items.
            l.unit = "unit".into();
            l.received = 0;
        }
        if revision == 0 {
            tx.execute(
                "INSERT INTO order_dates VALUES(?,?,date('now','localtime'))",
                (c, &o.number),
            )?;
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
        // Serialize with staff changes through the books commit. Recheck after waiting.
        let _access = rusqlite::Transaction::new_unchecked(
            &a.slots.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        self.authorize(id, Operation::Inventory)?;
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
#[test]
fn measure_order_paths() {
    use std::{time::Instant, hint::black_box};
    for n in [4usize,32,64,128,256,512,1024,2048] {
        let mut lines: Vec<_> = (0..n).map(|i| Line::new(&format!("00000000-0000-0000-0000-{i:012}"),1,1)).collect();
        lines[n-1].item = lines[0].item.clone();
        let mut prior = lines.clone();
        prior.reverse();
        for x in prior.iter_mut().step_by(5) { x.item.push('x'); }
        for probes in [1,n] {
            for round in 0..7 {
                let iters = 1+1000000/(n*probes);
                let mut ns = [0;4];
                for j in 0..4 {
                    let k = (j+round)%4;
                    let mut elapsed=0;
                    if k>=2 && probes==1 {continue}
                    for _ in 0..iters.min(5000) {
                        let ordered = black_box(&lines);
                        if k<2 {
                            let start=Instant::now();
                            let mut src = OrderLines::new(ordered);
                            for x in &prior[..probes] {
                                black_box(if k==0 {ordered.iter().find(|y|y.item==x.item)} else {src.lookup(&x.item)});
                            }
                            drop(src);
                            elapsed+=start.elapsed().as_nanos();
                        } else {
                            let prev = prior.clone();
                            let mut out = vec![];
                            let start=Instant::now();
                            if k==2 {
                                out.extend(prev.into_iter().filter(|l| !ordered.iter().any(|c| c.item==l.item)));
                            } else {
                                collect_removed(&mut out,prev,ordered);
                            }
                            elapsed+=start.elapsed().as_nanos();
                            black_box(out);
                        }
                    }
                    ns[k]=elapsed/iters.min(5000) as u128;
                }
                println!("LOOKUP {n} {probes} {ns:?}");
            }
        }
    }
}
