use super::*;

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn inbox_follows_activity_and_account() -> Result<()> {
    let store = super::super::Store::new(&std::env::temp_dir().join(new_id()?), 77)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    assert!(s.inbox(77)?.events.is_empty());
    let key = s.save_item(
        77,
        &Item {
            name: "Tea".into(),
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    s.adjust(77, &key, 3, "Count")?;
    assert!(s.inbox(78).is_err());
    let badge = s.display_inbox(77, false)?;
    assert!(badge.events.is_empty());
    assert_eq!(badge.unread, 1);
    let event = s.display_inbox(77, true)?.events[0].id.clone();
    assert_eq!(event, s.inbox(77)?.events[0].id);
    let event = s.inbox(77)?.events.remove(0);
    assert!(event.label.starts_with("Low Stock"));
    assert!(!event.read);
    s.alert(77, Action::Toggle(1))?;
    assert_eq!(s.display_inbox(77, false)?.unread, 0);
    assert!(s.inbox(77)?.events.is_empty());
    s.alert(77, Action::Toggle(1))?;
    s.alert(77, Action::ReadAll)?;
    drop(s);
    let s = store.unlock(owner)?;
    assert!(s.inbox(77)?.events[0].read);
    s.alert(77, Action::Dismiss(event.id))?;
    assert!(s.inbox(77)?.events.is_empty());
    s.alert(77, Action::Toggle(4))?;
    drop(s);
    let s = store.unlock(owner)?;
    assert_eq!(s.inbox(77)?.muted, 4);
    assert!(s.inbox(77)?.events.is_empty());
    s.adjust(77, &key, 12, "Restock")?;
    assert!(s.inbox(77)?.events.is_empty());
    s.adjust(77, &key, -15, "Count")?;
    let zero = s.inbox(77)?.events.remove(0);
    assert!(zero.label.starts_with("Out of Stock"));
    s.alert(77, Action::Read(zero.id))?;
    s.adjust(77, &key, 3, "Return")?;
    let fresh = s.inbox(77)?.events.remove(0);
    assert!(fresh.label.starts_with("Low Stock") && !fresh.read);
    let mill = s.save_supplier(77, "", "Mill", "")?;
    s.submit_order(
        77,
        None,
        &mill,
        "2024-01-01",
        &[orders::Line::new(&key, 2, 500)],
    )?;
    assert!(
        s.inbox(77)?
            .events
            .iter()
            .any(|e| e.label.starts_with("PO Overdue"))
    );
    // Shadow the order table for this connection only.
    s.authorize(77, Operation::Inventory)?
        .books
        .execute_batch("CREATE TEMP TABLE purchase_versions(broken TEXT);")?;
    let partial = s.inbox(77)?;
    assert!(partial.orders_unavailable);
    assert_eq!(partial.events.len(), 1);
    assert_eq!(partial.events[0].id, fresh.id);
    drop(s);
    let clerk = ("clerk", "synthetic clerk");
    store.enroll(owner, clerk)?;
    let staff = store.unlock(clerk)?;
    assert_eq!(staff.inbox(77)?.muted, 0);
    assert!(!staff.inbox(77)?.events[0].read);
    let other = super::super::Store::new(&std::env::temp_dir().join(new_id()?), 78)?;
    other.setup(owner)?;
    let separate = other.unlock(owner)?.inbox(78)?;
    assert_eq!(separate.muted, 0);
    assert!(separate.events.is_empty());
    assert!(staff.stock_report(77, 90).is_err());
    assert!(staff.spend(77).is_err());
    assert!(staff.change_plan(77, &key, Change::Apply).is_err());
    Ok(())
}

#[derive(Hash)]
pub struct Alert {
    pub id: String,
    pub label: String,
    pub read: bool,
}
#[derive(Default)]
pub struct Inbox {
    pub low_stock: usize,
    pub unread: usize,
    pub events: Vec<Alert>,
    pub muted: i64,
    pub orders_unavailable: bool,
}
#[derive(Clone)]
pub enum Action {
    Read(String),
    ReadAll,
    Dismiss(String),
    Toggle(i64),
    Preferences(i64),
}
const ALERTS: &str = "CREATE TABLE IF NOT EXISTS alert_state(
 account BLOB,event TEXT,state INTEGER NOT NULL,PRIMARY KEY(account,event)) STRICT;";

impl Session {
    pub fn inbox(&self, id: u64) -> Result<Inbox> {
        self.read_inbox(id, true, false)
    }

    pub(super) fn read_inbox(&self, id: u64, detailed: bool, display: bool) -> Result<Inbox> {
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        let mut states = std::collections::HashMap::<String, i64>::new();
        if db.table_exists(None, "alert_state")? {
            states = db
                .prepare("SELECT event,state FROM alert_state WHERE account=?")?
                .query_map([&a.account], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
        }
        let muted = states.remove("preferences").unwrap_or_default();
        let mut events = Vec::new();
        let mut unread = 0;
        let mut low_stock = 0;
        let mut emit = |bit: i64, source: String, label: std::fmt::Arguments<'_>| {
            let id = format!("{bit}-{source}");
            let state = states.get(&id).copied().unwrap_or_default();
            if state != 2 && muted & bit == 0 {
                unread += usize::from(state != 1);
                low_stock += usize::from(bit == 1);
                if !detailed { return; }
                events.push(Alert {
                    id,
                    label: label.to_string(),
                    read: state == 1,
                })
            }
        };
        if db.table_exists(None, "opening_movements")? {
            db.execute_batch(MOVEMENTS)?;
            db.execute_batch(PLANS)?;
            let point = if db.table_exists(None, "company_settings")? {
                db.query_row("SELECT point FROM company_settings WHERE id=1", [], |r| {
                    r.get::<_, i64>(0)
                })?
            } else {
                10
            };
            let mut q=db.prepare("WITH recent AS (SELECT item,max(rowid) AS stamp FROM adjustments WHERE company=?1 GROUP BY item)
                SELECT i.id,i.name,coalesce(b.units,i.opening),coalesce(p.point,?2),coalesce(m.stamp,0)
                FROM stock_items i LEFT JOIN balances b ON b.company=i.company_id AND b.item=i.id
                LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id LEFT JOIN recent m ON m.item=i.id
                WHERE i.company_id=?1 AND NOT i.archived AND kind='Tracked' AND coalesce(b.units,i.opening)<=coalesce(p.point,?2)
                ORDER BY 5 DESC,i.name")?;
            let mut rows = q.query((&a.slots.company, point))?;
            while let Some(r) = rows.next()? {
                let (key, name, qty, point, stamp): (String, String, i64, i64, i64) =
                    (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
                let source = format!("{key}-{stamp}");
                if qty <= 0 {
                    emit(2, source, format_args!("Out of Stock · {name} · {qty} on hand"))
                } else {
                    emit(
                        1,
                        source,
                        format_args!("Low Stock · {name} · {qty} on hand · reorder at {point}"),
                    )
                }
            }
        }
        let (today, soon): (String, String) = db.query_row(
            "SELECT date('now','localtime'),date('now','localtime','+3 days')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let orders = if display { self.due_orders(id) } else { self.orders(id).map(std::sync::Arc::new) };
        let Ok(orders) = orders else {
            return Ok(Inbox {
                low_stock,
                events,
                muted,
                unread,
                orders_unavailable: true,
            });
        };
        for o in orders.iter() {
            if o.status == "Submitted" && !o.due.is_empty() && o.due <= soon {
                let (bit, kind) = if o.due < today {
                    (8, "PO Overdue")
                } else {
                    (4, "PO Reminder")
                };
                emit(
                    bit,
                    format!("{}-{}-{}", o.number, o.due, o.revision),
                    format_args!("{kind} · {} · {} · {}", o.number, o.party, o.due),
                );
            }
        }
        Ok(Inbox {
            low_stock,
            events,
            muted,
            unread,
            orders_unavailable: false,
        })
    }
    pub fn alert(&self, id: u64, action: Action) -> Result<()> {
        let a = self.authorize(id, Operation::Inventory)?;
        let tx = a.books.unchecked_transaction()?;
        tx.execute_batch(ALERTS)?;
        let inbox = self.inbox(id)?;
        let save = |key: &str, value: i64| {
            tx.execute(
                "INSERT OR REPLACE INTO alert_state VALUES(?,?,?)",
                params![a.account, key, value],
            )
        };
        match &action {
            Action::Preferences(mask) if (0..=15).contains(mask) => {
                save("preferences", *mask)?;
            }
            Action::Toggle(bit) if matches!(bit, 1 | 2 | 4 | 8) => {
                save("preferences", inbox.muted ^ bit)?;
            }
            Action::ReadAll => {
                for event in inbox.events {
                    save(&event.id, 1)?;
                }
            }
            Action::Read(k) | Action::Dismiss(k) if inbox.events.iter().any(|e| &e.id == k) => {
                save(
                    k,
                    if matches!(action, Action::Read(_)) {
                        1
                    } else {
                        2
                    },
                )?;
            }
            _ => return Err("Unknown notification".into()),
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn report_includes_inactive_and_untracked_and_uses_strict_threshold() -> Result<()> {
    let store = super::super::Store::new(&std::env::temp_dir().join(new_id()?), 78)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    for (name, kind, opening) in [
        ("Tea", "Tracked", 10),
        ("Tin", "Untracked", 0),
        ("Old", "Tracked", 1),
    ] {
        let k = s.save_item(
            78,
            &Item {
                name: name.into(),
                kind: kind.into(),
                opening,
                cost: 100,
                ..Default::default()
            },
            &[],
        )?;
        if name == "Old" {
            s.archive_item(78, &k)?;
        }
    }
    let rows = s.stock_report(78, 30)?;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().filter(|r| r.units < r.point).count(), 2);
    assert_eq!(rows.iter().map(|r| r.value()).sum::<i128>(), 1100);
    assert!(s.stock_report(79, 30).is_err());
    let key = &rows.iter().find(|r| r.name == "Tea").unwrap().key;
    s.adjust(78, key, -1, "Sale A")?;
    s.adjust(78, key, 1, "Cycle count")?;
    let a = s.authorize(78, Operation::Settings)?;
    a.books.execute(
        "UPDATE adjustments SET created=datetime('now','-50 days') WHERE reason='Cycle count'",
        [],
    )?;
    let month = s.stock_report(78, 30)?;
    let quarter = s.stock_report(78, 90)?;
    assert_eq!(month.iter().map(|r| r.moves.len()).sum::<usize>(), 1);
    assert_eq!(quarter.iter().map(|r| r.moves.len()).sum::<usize>(), 2);
    assert!(month.iter().zip(&quarter).all(|(m, q)| m.suggestion == q.suggestion));
    let bytes = stock_csv(&quarter)?;
    assert_eq!(
        csv::Reader::from_reader(bytes.as_slice())
            .records()
            .collect::<std::result::Result<Vec<_>, _>>()?
            .len(),
        5
    );
    Ok(())
}

pub(super) const PLANS:&str="CREATE TABLE IF NOT EXISTS plans(
 company TEXT,item TEXT,point INTEGER,qty INTEGER,previous_point INTEGER,previous_qty INTEGER,
 applied INTEGER DEFAULT 0,hidden INTEGER DEFAULT 0,PRIMARY KEY(company,item)) STRICT;
 CREATE TABLE IF NOT EXISTS lead_times(company TEXT,supplier TEXT,days INTEGER,PRIMARY KEY(company,supplier)) STRICT;";

pub struct Movement {
    pub day: String,
    pub reason: String,
    pub reversed: bool,
    pub unresolved: bool,
    pub units: i64,
    age: usize,
    weekend: bool,
}

const MOVEMENT_WINDOW: &str = "SELECT item,created,reason,delta,
    cast(julianday('now')-julianday(created) as integer),
    strftime('%w',created,'localtime') IN ('0','6'),
    sale_line IS NOT NULL AND EXISTS(SELECT 1 FROM adjustments r
        WHERE r.company=adjustments.company AND r.sale_line=adjustments.sale_line AND r.sale_line IS NOT NULL
          AND r.sale_invoice=adjustments.sale_invoice AND r.item=adjustments.item AND r.delta=-adjustments.delta),
    sale_line IS NULL AND (reason GLOB 'Sale *' OR reason GLOB 'Reverse sale *')
    FROM adjustments
    WHERE company=?1 AND julianday('now')-julianday(created) >= 0 AND julianday('now')-julianday(created) < ?2";

impl Movement {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            day: row.get(1)?,
            reason: row.get(2)?,
            units: row.get(3)?,
            age: row.get(4)?,
            weekend: row.get(5)?,
            reversed: row.get(6)?,
            unresolved: row.get(7)?,
        })
    }
}

pub struct Row {
    pub key: String,
    pub name: String,
    pub sku: String,
    pub category: String,
    pub supplier: String,
    pub vendor: String,
    pub units: i64,
    pub cost: i64,
    pub point: i64,
    pub qty: i64,
    pub lead: Option<i64>,
    pub supplier_lead: Option<i64>,
    pub lead_source: String,
    pub safety: f64,
    pub archived: bool,
    pub kind: String,
    pub applied: bool,
    pub hidden: bool,
    pub moves: Vec<Movement>,
    pub suggestion: Option<(i64, i64)>,
}
fn planning_schema(db: &rusqlite::Connection) -> Result<()> {
    db.execute_batch(PLANS)?;
    db.execute_batch(MOVEMENTS)?;
    checkout::upgrade_movements(db)?;
    db.execute_batch("CREATE INDEX IF NOT EXISTS movement_pair ON adjustments(company,sale_line) WHERE sale_line IS NOT NULL")?;
    for table in ["item_details", "item_lead_overrides"] {
        db.execute_batch(super::super::backup::known_table(table).unwrap())?;
    }
    // One precedence rule for the report and the transactional Apply read.
    db.execute_batch("CREATE TEMP VIEW IF NOT EXISTS effective_plans AS
        SELECT i.company_id,i.id,coalesce(o.days,l.days,d.lead) days,l.days supplier_days,
        coalesce(d.safety,1.5) safety,CASE WHEN o.days IS NOT NULL THEN 'Item override'
        WHEN l.days IS NOT NULL THEN 'Supplier' WHEN d.lead IS NOT NULL THEN 'Item default' ELSE 'Unknown' END source
        FROM stock_items i LEFT JOIN item_details d ON d.company=i.company_id AND d.item=i.id
        LEFT JOIN item_lead_overrides o ON o.company=i.company_id AND o.item=i.id
        LEFT JOIN lead_times l ON l.company=i.company_id AND l.supplier=i.supplier")?;
    Ok(())
}
impl Row {
    pub fn recent_alerts(&self) -> Vec<&'static str> {
        let start = self.moves.partition_point(|m| m.age > 30);
        movement_alerts(&self.moves[start..], |_, _| {})
    }
    pub fn value(&self) -> i128 {
        i128::from(self.units) * i128::from(self.cost)
    }
    pub fn turnover(&self) -> f64 {
        self.moves
            .iter()
            .filter(|m| !m.reversed && m.reason.starts_with("Sale "))
            .map(|m| -(m.units as f64))
            .fold(0.0, |sum, units| sum + units)
            / self.units.max(1) as f64
    }
}
impl Session {
    pub fn stock_report(&self, id: u64, days: i64) -> Result<Vec<Row>> {
        let a = self.authorize(id, Operation::Settings)?;
        if !matches!(days, 30 | 90 | 365) {
            return Err("Invalid interval".into());
        }
        let db = &a.books;
        if !db.table_exists(None, "opening_movements")? {
            return Ok(vec![]);
        }
        let defaults = self.settings(id)?;
        planning_schema(db)?;
        db.execute_batch(MOVEMENTS)?;
        let categories: std::collections::HashMap<String, String> =
            if db.table_exists(None, "categories")? {
                db.prepare("SELECT slug,name FROM categories")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            } else {
                Default::default()
            };
        let mut rows=db.prepare("SELECT i.id,i.name,i.sku,coalesce(i.preset_key,''),coalesce(v.name,''),coalesce(i.supplier,''),
            coalesce(b.units,i.opening),i.cost,coalesce(p.point,?2),coalesce(p.qty,?3),l.days,i.archived,i.kind,
            coalesce(p.applied,0),coalesce(p.hidden,0),l.source,l.supplier_days,l.safety
            FROM stock_items i LEFT JOIN balances b ON b.company=i.company_id AND b.item=i.id
            LEFT JOIN suppliers v ON v.company=i.company_id AND v.id=i.supplier
            LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id
            JOIN effective_plans l ON l.company_id=i.company_id AND l.id=i.id
            WHERE i.company_id=?1 ORDER BY i.name,i.id")?.query_map(params![a.slots.company,defaults.point,defaults.quantity],|r|
            Ok(Row{key:r.get(0)?,name:r.get(1)?,sku:r.get(2)?,category:r.get(3)?,supplier:r.get(4)?,vendor:r.get(5)?,
            units:r.get(6)?,cost:r.get(7)?,point:r.get(8)?,qty:r.get(9)?,lead:r.get(10)?,archived:r.get(11)?,
            kind:r.get(12)?,applied:r.get(13)?,hidden:r.get(14)?,lead_source:r.get(15)?,supplier_lead:r.get(16)?,safety:r.get(17)?,moves:vec![],suggestion:None}))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for row in &mut rows {
            row.category = super::super::registry::PRESETS
                .iter()
                .find(|p| p.0 == row.category)
                .and_then(|p| categories.get(p.2))
                .cloned()
                .unwrap_or_default();
        }
        let mut q = db.prepare(&format!("{MOVEMENT_WINDOW} ORDER BY created,rowid"))?;
        let mut index: std::collections::HashMap<_, _> = rows
            .iter_mut()
            .map(|r| (r.key.as_str(), &mut r.moves))
            .collect();
        // Analytics may show a shorter movement list, but reorder suggestions
        // always use the same 90 days as Insights and transactional Apply.
        let mut cursor = q.query((&a.slots.company, days.max(90)))?;
        while let Some(r) = cursor.next()? {
            if let Some(list) = index.get_mut(r.get::<_, String>(0)?.as_str()) {
                list.push(Movement::from_row(r)?);
            }
        }
        for row in &mut rows {
            row.suggestion = forecast(&row.moves, row.lead, row.units, row.safety).suggested;
            if days < 90 {
                row.moves.retain(|m| m.age < days as usize);
            }
        }
        Ok(rows)
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn cancelled_partial_spend_is_retained() -> Result<()> {
    let store = super::super::Store::new(&std::env::temp_dir().join(new_id()?), 79)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let vendor = s.save_supplier(79, "", "Mill", "")?;
    let key = s.save_item(
        79,
        &Item {
            name: "Tea".into(),
            kind: "Tracked".into(),
            supplier: vendor.clone(),
            ..Default::default()
        },
        &[],
    )?;
    s.change_plan(79, &key, Change::Lead(4))?;
    s.change_plan(79, &key, Change::Apply)?;
    drop(s);
    let s = store.unlock(owner)?;
    let row = s.stock_report(79, 90)?.remove(0);
    assert_eq!((row.point, row.qty), (0, 1));
    s.change_plan(79, &key, Change::Undo)?;
    assert_eq!(s.stock_report(79, 90)?[0].point, 10);
    let po = s.submit_order(79, None, &vendor, "", &[orders::Line::new(&key, 3, 100)])?;
    s.receive(79, &po, 1, "partial", &[orders::Line::new(&key, 2, 120)])?;
    s.cancel_order(79, &po, 2)?;
    let metrics = s.spend(79)?;
    assert_eq!(metrics[0].accuracy(), Some(67));
    assert_eq!(metrics[0].amount, 240);
    assert_eq!(metrics[0].complete, 0);
    let line = orders::Line::new(&key, 1, 135);
    let number = s.submit_order(79, None, &vendor, "2099-01-01", std::slice::from_ref(&line))?;
    s.receive(79, &number, 1, "full", &[line])?;
    let metrics = s.spend(79)?;
    let row = &metrics[0];
    assert_eq!(
        (
            row.amount,
            row.complete,
            row.lead(),
            row.accuracy(),
            row.on_time()
        ),
        (375, 1, Some(1), Some(75), Some(100))
    );
    let next = s.submit_order(
        79,
        None,
        &vendor,
        "2023-01-01",
        &[orders::Line::new(&key, 1, 135)],
    )?;
    assert!(
        s.inbox(79)?
            .events
            .iter()
            .any(|e| e.label.starts_with("PO Overdue") && e.label.contains(&next))
    );
    s.alert(79, Action::Toggle(8))?;
    assert!(
        !s.inbox(79)?
            .events
            .iter()
            .any(|e| e.label.starts_with("PO Overdue"))
    );
    let bytes = supplier_csv(&metrics)?;
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let records = reader
        .records()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    assert_eq!(records.len(), 3);
    assert_eq!(&records[0][11], "75");
    assert_eq!(
        records
            .iter()
            .filter(|r| &r[0] == "Delivery")
            .map(|r| r[6].parse::<i64>().unwrap())
            .sum::<i64>(),
        375
    );
    s.cancel_order(79, &next, 1)?;
    let open = s.submit_order(79, None, &vendor, "", &[orders::Line::new(&key, 10, 100)])?;
    s.receive(79, &open, 1, "unclosed", &[orders::Line::new(&key, 1, 100)])?;
    let rows = s.spend(79)?;
    assert_eq!((rows[0].accuracy(), rows[0].amount), (Some(75), 475));

    let second = s.save_item(79, &Item {
        name: "Coffee".into(), kind: "Tracked".into(), supplier: vendor.clone(),
        ..Default::default()
    }, &[])?;
    let mixed = s.submit_order(79, None, &vendor, "", &[
        orders::Line::new(&key, 1, 100),
        orders::Line::new(&second, 3, 100),
    ])?;
    s.receive(79, &mixed, 1, "mixed", &[orders::Line::new(&key, 1, 100)])?;
    s.cancel_order(79, &mixed, 2)?;
    let rows = s.spend(79)?;
    assert_eq!((rows[0].accuracy(), rows[0].complete), (Some(50), 1));
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn spend_keeps_order_labels_and_final_receipt_dates_across_500_orders() -> Result<()> {
    let store = super::super::Store::new(&std::env::temp_dir().join(new_id()?), 80)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let supplier = s.save_supplier(80, "", "Original", "")?;
    let item = s.save_item(80, &Item {
        name: "Tea, Assam".into(), kind: "Tracked".into(), ..Item::default()
    }, &[])?;
    let number = s.submit_order(80, None, &supplier, "2026-01-05", &[orders::Line::new(&item, 3, 10)])?;
    assert!(s.spend(80)?.is_empty());
    let first = s.receive(80, &number, 1, "first", &[orders::Line::new(&item, 1, 12)])?;
    let last = s.receive(80, &number, 2, "last", &[orders::Line::new(&item, 2, 13)])?;
    s.save_supplier(80, &supplier, "Renamed", "")?;
    let db = &s.authorize(80, Operation::Settings)?.books;
    db.execute("UPDATE order_dates SET created='2026-01-01'", [])?;
    db.execute("UPDATE deliveries SET day='2026-01-03' WHERE token='first'", [])?;
    db.execute("UPDATE deliveries SET day='2026-01-07' WHERE token='last'", [])?;
    let rows = s.spend(80)?;
    let row = &rows[0];
    assert_eq!(row.name, "Original");
    assert_eq!((row.amount, row.complete, row.lead(), row.accuracy(), row.on_time()),
               (38, 1, Some(6), Some(100), Some(0)));
    assert_eq!(row.deliveries[0].voucher, first);
    assert_eq!(row.deliveries[1].voucher, last);
    let bytes = supplier_csv(&rows)?;
    let history = s.order_history(80, &number)?;
    let mut expected = rows;
    expected[0].deliveries = history.deliveries;
    assert_eq!(bytes, supplier_csv(&expected)?);

    // Undelivered orders have no spend and require no history reconstruction.
    let mut open = s.order(80, &number)?;
    open.revision = 1;
    open.deliveries = 0;
    open.status = "Submitted".into();
    open.lines[0].received = 0;
    open.party = "Renamed".into();
    let tx = db.unchecked_transaction()?;
    for n in 2..=500 {
        open.number = format!("PO/{n}");
        tx.execute("INSERT INTO purchase_versions VALUES('80',?,1,?)",
                   (&open.number, serde_json::to_string(&open)?))?;
    }
    tx.commit()?;
    assert_eq!(s.orders(80)?.len(), 500);
    assert_eq!(supplier_csv(&s.spend(80)?)?, bytes);
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn single_plan_uses_only_its_own_movements_and_shares_vendor_lead() -> Result<()> {
    let store = super::super::Store::new(&std::env::temp_dir().join(new_id()?), 81)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let vendor = s.save_supplier(81, "", "Mill", "")?;
    let add = |name: &str| s.save_item(81, &Item {
        name: name.into(), kind: "Tracked".into(), opening: 1000,
        supplier: vendor.clone(), ..Item::default()
    }, &[]);
    let tea = add("Tea")?;
    let coffee = add("Coffee")?;
    s.adjust(81, &tea, -9, "Sale A")?;
    s.adjust(81, &coffee, -800, "Sale B")?;
    assert!(
        s.stock_report(81, 90)?
            .iter()
            .all(|r| r.lead == Some(7) && r.lead_source == "Item default")
    );
    let db = &s.authorize(81, Operation::Settings)?.books;
    let legacy = db.unchecked_transaction()?;
    legacy.execute("DELETE FROM item_details WHERE item=?", [&tea])?;
    assert!(
        s.stock_report(81, 90)?
            .iter()
            .any(|r| r.key == tea && r.lead.is_none())
    );
    legacy.rollback()?;
    s.change_plan(81, &tea, Change::Hide(true))?;
    s.change_plan(81, &tea, Change::Lead(5))?;
    let rows = s.stock_report(81, 90)?;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.lead == Some(5) && r.hidden == (r.key == tea)));
    let row = rows.iter().find(|r| r.key == tea).unwrap();
    let expected = forecast(&row.moves, row.lead, row.units, row.safety)
        .suggested
        .unwrap();
    s.change_plan(81, &tea, Change::Hide(false))?;
    s.change_plan(81, &tea, Change::Apply)?;
    assert!(s.change_plan(81, &tea, Change::Apply).is_err());
    let applied = s.stock_report(81, 90)?;
    let plan = applied.iter().find(|r| r.key == tea).unwrap();
    assert_eq!((plan.point, plan.qty), expected);
    assert!(plan.applied && !plan.hidden);
    assert!(applied.iter().any(|r| r.key == coffee && !r.applied));
    s.change_plan(81, &tea, Change::Undo)?;
    assert!(s.change_plan(81, &tea, Change::Undo).is_err());
    let restored = s.stock_report(81, 90)?.into_iter().find(|r| r.key == tea).unwrap();
    assert_eq!((restored.point, restored.qty), (row.point, row.qty));
    s.change_plan(81, &tea, Change::Lead(0))?;
    let mut item = s.catalog_item(81, &tea)?;
    item.lead = Some(4);
    item.safety = Some(2.);
    s.save_item(81, &item, &[])?;
    let plans = s.stock_report(81, 90)?;
    assert!(
        plans
            .iter()
            .any(|r| r.key == tea && r.lead == Some(4) && r.safety == 2.)
    );
    assert!(plans.iter().any(|r| r.key == coffee && r.lead == Some(0)));
    item.lead = None;
    s.save_item(81, &item, &[])?;
    assert!(s.stock_report(81, 90)?.iter().all(|r| r.lead == Some(0)));
    s.archive_item(81, &tea)?;
    assert!(s.change_plan(81, &tea, Change::Hide(true)).is_err());
    Ok(())
}

#[test]
fn fulfilment_rounds_once_and_exports_missing_as_blank() -> Result<()> {
    let mut row = Spend::default();
    assert_eq!(row.accuracy(), None);
    let bytes = supplier_csv(std::slice::from_ref(&row))?;
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    assert_eq!(&reader.records().next().unwrap()?[11], "");
    row.received_units = 1;
    row.ordered_units = 8;
    assert_eq!(row.accuracy(), Some(13));
    row.received_units = 8;
    assert_eq!(row.accuracy(), Some(100));
    Ok(())
}

#[derive(Default)]
pub struct Spend {
    pub name: String,
    pub amount: i128,
    pub complete: usize,
    pub punctual: usize,
    pub dated: usize,
    lead_days: u64,
    lead_count: u64,
    received_units: u128,
    ordered_units: u128,
    pub deliveries: Vec<orders::Delivery>,
}
impl Spend {
    pub fn lead(&self) -> Option<u64> {
        (self.lead_count > 0).then(|| (self.lead_days + self.lead_count / 2) / self.lead_count)
    }
    pub fn accuracy(&self) -> Option<usize> {
        (self.ordered_units > 0).then(|| {
            ((100 * self.received_units + self.ordered_units / 2) / self.ordered_units) as usize
        })
    }
    pub fn on_time(&self) -> Option<usize> {
        (self.dated > 0).then(|| (100 * self.punctual + self.dated / 2) / self.dated)
    }
}
impl Session {
    pub fn spend(&self, id: u64) -> Result<Vec<Spend>> {
        let a = self.authorize(id, Operation::Settings)?;
        // Keep the latest order snapshots and their delivery facts consistent.
        let tx = a.books.unchecked_transaction()?;
        let orders = self.orders(id)?;
        if orders.is_empty() {
            return Ok(vec![]);
        }
        let (lead, dates) = if tx.table_exists(None, "order_dates")? {
            (
                "max(1,cast(julianday(d.day)-julianday(o.created) as integer))",
                "LEFT JOIN order_dates o ON o.company=d.company AND o.number=d.number",
            )
        } else {
            ("NULL", "")
        };
        let mut by_order: std::collections::HashMap<_, _> = orders
            .iter()
            .map(|order| (order.number.as_str(), (orders::OrderLines::new(&order.lines), Vec::new(), None::<u64>)))
            .collect();
        let mut query = tx.prepare(&format!(
            "SELECT d.voucher,d.day,d.amount,d.request,d.number,{lead}
             FROM deliveries d {dates} WHERE d.company=? ORDER BY d.rowid"
        ))?;
        let mut rows = query.query([&a.slots.company])?;
        while let Some(row) = rows.next()? {
            let number: String = row.get(4)?;
            if let Some((lines, deliveries, last_lead)) = by_order.get_mut(number.as_str()) {
                deliveries.push(orders::Delivery::from_row(row, lines)?);
                *last_lead = row.get(5)?;
            }
        }

        // Preserve latest-revision order between purchases and insertion order
        // within a purchase. The last delivery determines lead time and punctuality.
        let mut by_supplier = std::collections::BTreeMap::new();
        for order in &orders {
            let Some((_, deliveries, days)) = by_order.remove(order.number.as_str()) else {
                continue;
            };
            let Some(last) = deliveries.last() else { continue };
            let entry = by_supplier
                .entry(&order.supplier)
                .or_insert_with(Spend::default);
            entry.name.clone_from(&order.party);
            if matches!(order.status.as_str(), "Received" | "Cancelled") {
                for line in &order.lines {
                    entry.ordered_units += u128::try_from(line.qty)?;
                    entry.received_units += u128::try_from(line.received)?;
                }
            }
            if order.status == "Received" {
                entry.complete += 1;
                if let Some(days) = days {
                    entry.lead_days += days;
                    entry.lead_count += 1;
                }
                if !order.due.is_empty() {
                    entry.dated += 1;
                    entry.punctual += usize::from(last.day <= order.due);
                }
            }
            for delivery in deliveries {
                entry.amount += i128::from(delivery.amount);
                entry.deliveries.push(delivery);
            }
        }
        Ok(by_supplier.into_values().collect())
    }
}

#[test]
fn sparse_history_needs_a_known_lead_time() {
    let mut moves: Vec<_> = (0..6)
        .map(|age| Movement {
            age,
            units: -1,
            reason: "Count".into(),
            day: String::new(),
            weekend: false,
            reversed: false,
            unresolved: false,
        })
        .collect();
    assert_eq!(forecast(&moves, None, 0, 1.5).suggested, None);
    moves.push(Movement {
        age: 0,
        units: -85,
        reason: "Sale A".into(),
        day: String::new(),
        weekend: true,
        reversed: false,
        unresolved: false,
    });
    let f = forecast(&moves, Some(2), 0, 1.5);
    assert_eq!(f.suggested.map(|x| x.1), Some(33));
    assert_eq!(f.alerts, ["Quantity spike", "Unusual weekend", "Frequent adjustments"]);
    assert_eq!(movement_alerts(&moves, |_, _| {}), f.alerts);
    assert!(movement_alerts(&moves[..4], |_, _| {}).is_empty());
    assert_eq!(movement_alerts(&moves[..5], |_, _| {}), ["Frequent adjustments"]);
    assert_eq!(f.remaining, Some(0));
    assert_eq!(forecast(&[], Some(2), 0, 1.5).suggested, Some((0, 1)));
}
pub struct Forecast {
    pub mean: f64,
    pub deviation: f64,
    pub remaining: Option<i64>,
    pub confidence: &'static str,
    pub suggested: Option<(i64, i64)>,
    pub alerts: Vec<&'static str>,
}
// The dashboard needs only alerts. Forecast cards also accumulate consumption
// in the same pass, without changing the order used for spike detection.
fn movement_alerts(
    moves: &[Movement],
    mut consumption: impl FnMut(usize, f64),
) -> Vec<&'static str> {
    let (mut total, mut weekends, mut counts) = (0., 0, 0);
    let mut alerts = vec![];
    for (n, m) in moves.iter().enumerate() {
        let qty = (m.units as f64).abs();
        if !m.reversed && m.age < 90 && m.units < 0 {
            consumption(m.age.min(89), qty)
        }
        if n >= 5 {
            if total > 0. && qty * n as f64 > total * 3. && !alerts.contains(&"Quantity spike") {
                alerts.push("Quantity spike")
            }
            if m.weekend && weekends * 10 < n && !alerts.contains(&"Unusual weekend") {
                alerts.push("Unusual weekend")
            }
        }
        if m.age <= 7 && !m.reason.starts_with("Sale ") && !m.reason.starts_with("PO/") {
            counts += 1
        }
        weekends += usize::from(m.weekend);
        total += qty;
    }
    if counts > 3 && moves.len() >= 5 {
        alerts.push("Frequent adjustments")
    }
    alerts
}

pub fn forecast(moves: &[Movement], lead: Option<i64>, units: i64, safety: f64) -> Forecast {
    let mut daily = [0.; 90];
    let alerts = movement_alerts(moves, |day, qty| daily[day] += qty);
    let mean = daily.iter().sum::<f64>() / 90.;
    let deviation = (daily.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 90.).sqrt();
    let confidence = match moves.iter().map(|m| m.age).max().unwrap_or(0) {
        60.. => "high",
        30.. => "medium",
        _ => "low",
    };
    let remaining = (mean > 0.).then(|| (units.max(0) as f64 / mean).floor() as i64);
    let suggested = lead.map(|days| {
        let days = days as f64;
        (
            (mean * days + safety * deviation * days.max(1.).sqrt()).ceil() as i64,
            (mean * (days + 30.)).ceil().max(1.) as i64,
        )
    });
    Forecast {
        mean,
        deviation,
        confidence,
        remaining,
        suggested,
        alerts,
    }
}
#[derive(Clone, Copy)]
pub enum Change {
    Lead(i64),
    Hide(bool),
    Apply,
    Undo,
}
impl Session {
    pub fn change_plan(&self, id: u64, key: &str, change: Change) -> Result<()> {
        let a = self.authorize(id, Operation::Settings)?;
        let tx = a.books.unchecked_transaction()?;
        use rusqlite::OptionalExtension;
        if !tx.table_exists(None, "opening_movements")? {
            return Err("Inactive item".into());
        }
        planning_schema(&tx)?;
        let c = &a.slots.company;
        let (vendor, applied): (String, bool) = tx
            .query_row(
                "SELECT coalesce(i.supplier,''),coalesce(p.applied,0)
                 FROM stock_items i LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id
                 WHERE i.company_id=? AND i.id=? AND i.archived=0 AND i.kind='Tracked'",
                (c, key),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or("Inactive item")?;
        tx.execute(
            "INSERT OR IGNORE INTO plans(company,item) VALUES(?,?)",
            (c, key),
        )?;
        match change {
            Change::Lead(days) if (0..=365).contains(&days) && !vendor.is_empty() => {
                tx.execute(
                    "INSERT OR REPLACE INTO lead_times VALUES(?,?,?)",
                    (c, vendor, days),
                )?;
            }
            Change::Hide(h) => {
                tx.execute(
                    "UPDATE plans SET hidden=? WHERE company=? AND item=?",
                    (h, c, key),
                )?;
            }
            Change::Apply if !applied => {
                tx.execute_batch(MOVEMENTS)?;
                let (units, lead,safety): (i64, Option<i64>,f64) = tx.query_row(
                    "SELECT coalesce(b.units,i.opening),l.days,l.safety
                     FROM stock_items i LEFT JOIN balances b ON b.company=i.company_id AND b.item=i.id
                     JOIN effective_plans l ON l.company_id=i.company_id AND l.id=i.id
                     WHERE i.company_id=? AND i.id=?",
                    (c, key),
                    |r| Ok((r.get(0)?, r.get(1)?,r.get(2)?)),
                )?;
                let moves = tx
                    .prepare(&format!("{MOVEMENT_WINDOW} AND item=?3 ORDER BY created,rowid"))?
                    .query_map((c, 90, key), Movement::from_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let (point, qty) = forecast(&moves, lead, units, safety)
                    .suggested
                    .ok_or("Missing lead time")?;
                tx.execute("UPDATE plans SET previous_point=point,previous_qty=qty,point=?,qty=?,applied=1 WHERE company=? AND item=?",(point,qty,c,key))?;
            }
            Change::Undo if applied => {
                tx.execute("UPDATE plans SET point=previous_point,qty=previous_qty,applied=0 WHERE company=? AND item=?",(c,key))?;
            }
            _ => return Err("Check reorder settings".into()),
        }
        tx.commit()?;
        Ok(())
    }
}

fn cell(s: &str) -> String {
    if s.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.into()
    }
}

pub fn supplier_csv(rows: &[Spend]) -> Result<Vec<u8>> {
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record([
        "Section",
        "Supplier",
        "Day",
        "Voucher",
        "Item",
        "Units",
        "Amount paise",
        "Unit cost paise",
        "Received orders",
        "Lead days",
        "On time %",
        "Fulfilled %",
    ])?;
    for r in rows {
        csv.serialize((
            "Supplier",
            cell(&r.name),
            "",
            "",
            "",
            "",
            r.amount.to_string(),
            "",
            r.complete,
            r.lead(),
            r.on_time(),
            r.accuracy(),
        ))?;
        for d in &r.deliveries {
            for l in &d.lines {
                csv.serialize((
                    "Delivery",
                    cell(&r.name),
                    &d.day,
                    cell(&d.voucher),
                    cell(&l.name),
                    l.qty,
                    l.qty.checked_mul(l.cost).ok_or("Cost overflow")?,
                    l.cost,
                    "",
                    "",
                    "",
                    "",
                ))?;
            }
        }
    }
    Ok(csv.into_inner()?)
}

pub fn stock_csv(rows: &[Row]) -> Result<Vec<u8>> {
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record([
        "Section",
        "Item ID",
        "Name",
        "SKU",
        "Category",
        "Supplier",
        "Units",
        "Cost paise",
        "Value paise",
        "Archived",
        "Turnover",
        "Point",
        "Time UTC",
        "Reason",
        "Change",
    ])?;
    for r in rows {
        csv.serialize((
            "Stock",
            &r.key,
            cell(&r.name),
            cell(&r.sku),
            cell(&r.category),
            cell(&r.supplier),
            r.units,
            r.cost,
            r.value().to_string(),
            r.archived,
            r.turnover(),
            r.point,
            "",
            "",
            "",
        ))?;
        for m in &r.moves {
            csv.serialize((
                "Movement",
                &r.key,
                cell(&r.name),
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                &m.day,
                cell(&m.reason),
                m.units,
            ))?;
        }
    }
    Ok(csv.into_inner()?)
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn catalog_search_text_and_reporting_categories() -> Result<()> {
    use super::super::Store;
    let owner = ("owner", "synthetic owner");
    let root = std::env::temp_dir().join(new_id()?);
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    session.set_classification(id, "group:grocery", true)?;
    let preset = session.save_custom(id, None, "Blend", "chai", "Origin", "")?;
    let mut keys = vec![];
    for (name, category, key) in [
        ("Built-in", "", "tea_coffee"),
        ("Stored", "Spices", ""),
        ("Custom", "Blends", preset.as_str()),
        ("None", "", ""),
    ] {
        let values: &[(&str, &str)] = if key == preset {
            &[("Origin", "Assam")]
        } else {
            &[]
        };
        keys.push(session.save_item(
            id,
            &Item {
                name: name.into(),
                category: category.into(),
                preset: key.into(),
                kind: "Tracked".into(),
                opening: 2,
                cost: 25,
                ..Item::default()
            },
            values,
        )?);
    }
    let check = |label: &str| -> Result<()> {
        let rows = session.stock_report(id, 30)?;
        let catalog = session.catalog(id, "", "Active", false, 0)?;
        let bytes = stock_csv(&rows)?;
        let csv = csv::Reader::from_reader(bytes.as_slice()).records()
            .collect::<std::result::Result<Vec<_>,_>>()?;
        assert_eq!(catalog.len(), 4);
        assert_eq!(rows.len(), 4);
        assert_eq!(csv.len(), 4);
        assert_eq!(rows.iter().map(Row::value).sum::<i128>(), 200);
        for term in ["Spices", "Blends", label] {
            let found = session.catalog(id, term, "Active", false, 0)?;
            assert_eq!(found.len(), 1);
            assert!(found[0].category.contains(term));
        }
        for (index, key) in keys.iter().enumerate() {
            let item = catalog.iter().find(|i| i.id == *key).ok_or("Missing catalog item")?;
            let row = rows.iter().find(|r| r.key == *key).ok_or("Missing report item")?;
            let exported = csv.iter().find(|r| r.get(1) == Some(key.as_str())).ok_or("Missing CSV row")?;
            assert_eq!(row.category, &exported[4]);
            assert_eq!(row.value(), 50);
            assert_eq!(&exported[8], "50");
            if index == 0 {
                assert!(item.category.ends_with(label));
                assert_eq!(row.category, label);
            } else {
                // The catalog includes searchable text. Reports group by
                // registered built-in category, even for a named custom preset.
                assert_eq!(item.category, ["", "Spices", "Blends", ""][index]);
                assert!(row.category.is_empty());
            }
        }
        Ok(())
    };
    let slug = super::super::registry::PRESETS
        .iter()
        .find(|p| p.0 == "tea_coffee")
        .unwrap()
        .2;
    let db = &session.authorize(id, Operation::Inventory)?.books;
    let original: String = db.query_row("SELECT name FROM categories WHERE slug=?", [slug], |r| r.get(0))?;
    check(&original)?;
    session.change_category(id, Some(slug), Some("Pantry"))?;
    check("Pantry")?;
    session.set_classification(id, "group:grocery", false)?;
    check("Pantry")?;
    Ok(())
}

#[test]
fn forty_five_days_of_two_and_forty_five_zero_days() {
    let moves: Vec<_> = (0..45)
        .map(|age| Movement {
            age,
            units: -2,
            day: String::new(),
            reason: "Sale".into(),
            weekend: false,
            reversed: false,
            unresolved: false,
        })
        .collect();
    assert_eq!(forecast(&moves, Some(4), 10, 1.).suggested, Some((6, 34)));
    assert_eq!(forecast(&moves, Some(4), 10, 2.).suggested, Some((8, 34)));
}
