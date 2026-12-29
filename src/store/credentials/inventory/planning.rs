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

pub struct Alert {
    pub id: String,
    pub label: String,
    pub read: bool,
}
#[derive(Default)]
pub struct Inbox {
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
        let mut emit = |bit: i64, source: String, label: std::fmt::Arguments<'_>| {
            let id = format!("{bit}-{source}");
            let state = states.get(&id).copied().unwrap_or_default();
            if state != 2 && muted & bit == 0 {
                unread += usize::from(state != 1);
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
    pub units: i64,
    age: usize,
    weekend: bool,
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
    pub archived: bool,
    pub kind: String,
    pub applied: bool,
    pub hidden: bool,
    pub moves: Vec<Movement>,
}
impl Row {
    pub fn recent_alerts(&self) -> Vec<&'static str> {
        let start = self.moves.partition_point(|m| m.age > 30);
        forecast(&self.moves[start..], None, self.units).alerts
    }
    pub fn value(&self) -> i128 {
        i128::from(self.units) * i128::from(self.cost)
    }
    pub fn turnover(&self) -> f64 {
        self.moves
            .iter()
            .filter(|m| m.reason.starts_with("Sale "))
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
        db.execute_batch(PLANS)?;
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
            coalesce(p.applied,0),coalesce(p.hidden,0)
            FROM stock_items i LEFT JOIN balances b ON b.company=i.company_id AND b.item=i.id
            LEFT JOIN suppliers v ON v.company=i.company_id AND v.id=i.supplier
            LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id
            LEFT JOIN lead_times l ON l.company=i.company_id AND l.supplier=i.supplier
            WHERE i.company_id=?1 ORDER BY i.name,i.id")?.query_map(params![a.slots.company,defaults.point,defaults.quantity],|r|
            Ok(Row{key:r.get(0)?,name:r.get(1)?,sku:r.get(2)?,category:r.get(3)?,supplier:r.get(4)?,vendor:r.get(5)?,
            units:r.get(6)?,cost:r.get(7)?,point:r.get(8)?,qty:r.get(9)?,lead:r.get(10)?,archived:r.get(11)?,
            kind:r.get(12)?,applied:r.get(13)?,hidden:r.get(14)?,moves:vec![]}))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for row in &mut rows {
            row.category = super::super::registry::PRESETS
                .iter()
                .find(|p| p.0 == row.category)
                .and_then(|p| categories.get(p.2))
                .cloned()
                .unwrap_or_default();
        }
        let mut q=db.prepare("SELECT item,created,reason,delta,cast(julianday('now')-julianday(created) as integer),
                strftime('%w',created,'localtime') IN ('0','6') FROM adjustments
                WHERE company=? AND julianday('now')-julianday(created) BETWEEN 0 AND ? ORDER BY created,rowid")?;
        let mut index: std::collections::HashMap<_, _> = rows
            .iter_mut()
            .map(|r| (r.key.as_str(), &mut r.moves))
            .collect();
        let mut cursor = q.query((&a.slots.company, days))?;
        while let Some(r) = cursor.next()? {
            if let Some(list) = index.get_mut(r.get::<_, String>(0)?.as_str()) {
                list.push(Movement {
                    day: r.get(1)?,
                    reason: r.get(2)?,
                    units: r.get(3)?,
                    age: r.get(4)?,
                    weekend: r.get(5)?,
                });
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
        (375, 1, Some(1), Some(100), Some(100))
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
    assert_eq!(
        records
            .iter()
            .filter(|r| &r[0] == "Delivery")
            .map(|r| r[6].parse::<i64>().unwrap())
            .sum::<i64>(),
        375
    );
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
    matched: usize,
    lines: usize,
    pub deliveries: Vec<orders::Delivery>,
}
impl Spend {
    pub fn lead(&self) -> Option<u64> {
        (self.lead_count > 0).then(|| (self.lead_days + self.lead_count / 2) / self.lead_count)
    }
    pub fn accuracy(&self) -> Option<usize> {
        (self.lines > 0).then(|| (100 * self.matched + self.lines / 2) / self.lines)
    }
    pub fn on_time(&self) -> Option<usize> {
        (self.dated > 0).then(|| (100 * self.punctual + self.dated / 2) / self.dated)
    }
}
impl Session {
    pub fn spend(&self, id: u64) -> Result<Vec<Spend>> {
        let a = self.authorize(id, Operation::Settings)?;
        let mut by_supplier = std::collections::BTreeMap::new();
        for order in self.orders(id)? {
            let history = self.order_history(id, &order.number)?;
            if history.deliveries.is_empty() {
                continue;
            }
            let entry = by_supplier
                .entry(order.supplier)
                .or_insert_with(Spend::default);
            entry.name = order.party;
            if order.status == "Received" {
                entry.complete += 1;
                entry.lines += order.lines.len();
                entry.matched += order.lines.iter().filter(|l| l.qty == l.received).count();
                if let Some(last) = history.deliveries.last()
                    && a.books.table_exists(None, "order_dates")?
                {
                    let days:Option<u64>=a.books.query_row("SELECT max(1,cast(julianday(?)-julianday(min(created)) as integer)) FROM order_dates WHERE company=? AND number=?",(&last.day,&a.slots.company,&order.number),|r|r.get(0))?;
                    if let Some(days) = days {
                        entry.lead_days += days;
                        entry.lead_count += 1
                    }
                }
                if !order.due.is_empty()
                    && let Some(last) = history.deliveries.last()
                {
                    entry.dated += 1;
                    entry.punctual += usize::from(last.day <= order.due);
                }
            }
            for delivery in history.deliveries {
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
        })
        .collect();
    assert_eq!(forecast(&moves, None, 0).suggested, None);
    moves.push(Movement {
        age: 0,
        units: -85,
        reason: "Sale A".into(),
        day: String::new(),
        weekend: true,
    });
    let f = forecast(&moves, Some(2), 0);
    assert_eq!(f.suggested.map(|x| x.1), Some(33));
    assert_eq!(f.alerts.len(), 3);
    assert_eq!(f.remaining, Some(0));
    assert_eq!(forecast(&[], Some(2), 0).suggested, Some((0, 1)));
}
pub struct Forecast {
    pub mean: f64,
    pub deviation: f64,
    pub remaining: Option<i64>,
    pub confidence: &'static str,
    pub suggested: Option<(i64, i64)>,
    pub alerts: Vec<&'static str>,
}
pub fn forecast(moves: &[Movement], lead: Option<i64>, units: i64) -> Forecast {
    let mut daily = [0.; 90];
    let (mut total, mut weekends, mut counts) = (0., 0, 0);
    let mut alerts = vec![];
    for (n, m) in moves.iter().enumerate() {
        let qty = (m.units as f64).abs();
        if m.age <= 90 && m.units < 0 {
            daily[m.age.min(89)] += qty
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
            (mean * days + 1.5 * deviation * days.max(1.).sqrt()).ceil() as i64,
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
        let row = self
            .stock_report(id, 90)?
            .into_iter()
            .find(|r| r.key == key && !r.archived && r.kind == "Tracked")
            .ok_or("Inactive item")?;
        let c = &a.slots.company;
        tx.execute(
            "INSERT OR IGNORE INTO plans(company,item) VALUES(?,?)",
            (c, key),
        )?;
        match change {
            Change::Lead(days) if (0..=365).contains(&days) && !row.vendor.is_empty() => {
                tx.execute(
                    "INSERT OR REPLACE INTO lead_times VALUES(?,?,?)",
                    (c, row.vendor, days),
                )?;
            }
            Change::Hide(h) => {
                tx.execute(
                    "UPDATE plans SET hidden=? WHERE company=? AND item=?",
                    (h, c, key),
                )?;
            }
            Change::Apply if !row.applied => {
                let (point, qty) = forecast(&row.moves, row.lead, row.units)
                    .suggested
                    .ok_or("Missing lead time")?;
                tx.execute("UPDATE plans SET previous_point=point,previous_qty=qty,point=?,qty=?,applied=1 WHERE company=? AND item=?",(point,qty,c,key))?;
            }
            Change::Undo if row.applied => {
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
