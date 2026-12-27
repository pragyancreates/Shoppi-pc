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
    let event = s.inbox(77)?.events.remove(0);
    assert!(!event.read);
    s.alert(77, Action::Toggle(4))?;
    assert!(s.inbox(77)?.events.is_empty());
    s.alert(77, Action::Toggle(4))?;
    s.alert(77, Action::ReadAll)?;
    drop(s);
    let s = store.unlock(owner)?;
    assert!(s.inbox(77)?.events[0].read);
    s.alert(77, Action::Dismiss(event.id))?;
    assert!(s.inbox(77)?.events.is_empty());
    drop(s);
    let clerk = ("clerk", "synthetic clerk");
    store.enroll(owner, clerk)?;
    let staff = store.unlock(clerk)?;
    assert!(!staff.inbox(77)?.events[0].read);
    assert!(staff.stock_report(77, 90).is_err());
    assert!(staff.spend(77).is_err());
    assert!(staff.change_plan(77, &key, Change::Apply).is_err());
    Ok(())
}

pub struct Alert {
    pub id: i64,
    pub label: String,
    pub read: bool,
}
#[derive(Default)]
pub struct Inbox {
    pub events: Vec<Alert>,
    pub muted: i64,
}
#[derive(Clone, Copy)]
pub enum Action {
    Read(i64),
    ReadAll,
    Dismiss(i64),
    Toggle(i64),
}

const ALERTS: &str = "CREATE TABLE IF NOT EXISTS alert_state(
 account BLOB,event INTEGER,state INTEGER NOT NULL,PRIMARY KEY(account,event)) STRICT;";

impl Session {
    pub fn inbox(&self, id: u64) -> Result<Inbox> {
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        let mut inbox = Inbox::default();
        if db.table_exists(None, "alert_state")? {
            inbox.muted = db.query_row(
                "SELECT coalesce(max(state),0) FROM alert_state WHERE account=? AND event=0",
                [&a.account],
                |r| r.get(0),
            )?;
        }
        if db.table_exists(None, "adjustments")? {
            db.execute_batch(ALERTS)?;
            inbox.events=db.prepare("SELECT m.rowid,i.name,m.reason,m.delta,coalesce(s.state,0),m.created
                FROM adjustments m JOIN stock_items i ON i.company_id=m.company AND i.id=m.item
                LEFT JOIN alert_state s ON s.event=m.rowid AND s.account=?1
                WHERE m.company=?2 AND coalesce(s.state,0)<2 AND
                (?3 & CASE WHEN m.reason LIKE 'Sale %' THEN 1 WHEN m.reason LIKE 'PO/%' THEN 2 ELSE 4 END)=0
                ORDER BY m.rowid DESC")?.query_map(params![a.account,a.slots.company,inbox.muted],|r|{
                    let (name,reason,delta,at):(String,String,i64,String)=(r.get(1)?,r.get(2)?,r.get(3)?,r.get(5)?);
                    Ok(Alert{id:r.get(0)?,label:format!("{name} · {delta:+} · {reason} · {at} UTC"),read:r.get::<_,i64>(4)?==1})
                })?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(inbox)
    }
    pub fn alert(&self, id: u64, action: Action) -> Result<()> {
        let a = self.authorize(id, Operation::Inventory)?;
        let tx = a.books.unchecked_transaction()?;
        tx.execute_batch(ALERTS)?;
        let inbox = self.inbox(id)?;
        let save = |key: i64, value: i64| {
            tx.execute(
                "INSERT OR REPLACE INTO alert_state VALUES(?,?,?)",
                params![a.account, key, value],
            )
        };
        match action {
            Action::Toggle(bit) if matches!(bit, 1 | 2 | 4) => {
                save(0, inbox.muted ^ bit)?;
            }
            Action::ReadAll => {
                for event in inbox.events {
                    save(event.id, 1)?;
                }
            }
            Action::Read(k) | Action::Dismiss(k) if inbox.events.iter().any(|e| e.id == k) => {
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
    pub fn value(&self) -> i128 {
        i128::from(self.units) * i128::from(self.cost)
    }
    pub fn turnover(&self) -> f64 {
        self.moves
            .iter()
            .filter(|m| m.reason.starts_with("Sale "))
            .map(|m| -(m.units as f64))
            .sum::<f64>()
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
        let mut rows=db.prepare("SELECT i.id,i.name,i.sku,i.category,coalesce(v.name,''),coalesce(i.supplier,''),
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
    Ok(())
}

#[derive(Default)]
pub struct Spend {
    pub name: String,
    pub amount: i128,
    pub complete: usize,
    pub punctual: usize,
    pub dated: usize,
    pub deliveries: Vec<orders::Delivery>,
}
impl Session {
    pub fn spend(&self, id: u64) -> Result<Vec<Spend>> {
        self.authorize(id, Operation::Settings)?;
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
