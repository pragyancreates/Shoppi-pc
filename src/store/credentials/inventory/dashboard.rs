use super::*;

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn dashboard_respects_tracking_and_reorder_boundary() -> Result<()> {
    use super::super::Store;
    let root = std::env::temp_dir().join(new_id()?);
    let store = Store::new(&root, 76)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    for (name, kind, opening) in [
        ("Empty", "Tracked", 0),
        ("Low", "Tracked", 10),
        ("OK", "Tracked", 11),
        ("Old", "Tracked", 4),
        ("Other", "Untracked", 0),
    ] {
        let key = s.save_item(
            76,
            &Item {
                name: name.into(),
                kind: kind.into(),
                opening,
                ..Item::default()
            },
            &[],
        )?;
        if name == "Old" {
            s.archive_item(76, &key)?
        }
    }
    assert!(s.dashboard(77).is_err());
    let board = s.dashboard(76)?;
    assert_eq!(board.counts(), [3, 1, 1, 1, 0]);
    let before = s.display_dashboard(76)?;
    assert!(s.display_dashboard(77).is_err());
    assert!(Arc::ptr_eq(&before, &s.display_dashboard(76)?));
    let mut settings = s.settings(76)?;
    settings.name = "North".into();
    settings.state = "18".into();
    settings.point = 0;
    s.save_settings(76, &settings)?;
    assert!(!Arc::ptr_eq(&before, &s.display_dashboard(76)?));
    drop(s);
    let reopened = store.unlock(owner)?;
    assert_eq!(reopened.dashboard(76)?.counts(), [3, 1, 1, 1, 0]);
    reopened.save_item(76, &Item {
        name: "New".into(), kind: "Tracked".into(), opening: 10,
        ..Item::default()
    }, &[])?;
    assert_eq!(reopened.dashboard(76)?.counts(), [4, 2, 1, 1, 0]);
    Ok(())
}

use std::sync::Arc;

// One unlocked account owns this display-only cache. Commands always read
// fresh state, including inside transactions. Logout drops the entire cache.
#[derive(Default)]
pub(crate) struct Cache {
    stamp: Option<(u64, i64, String)>,
    orders: Option<Arc<Vec<orders::Order>>>,
    inbox: Option<(bool, Arc<planning::Inbox>)>,
    overview: Option<(std::time::Instant, Arc<Overview>)>,
}

pub struct Overview {
    pub board: Dashboard,
    pub presets: Vec<(String, String)>,
    pub plans: std::collections::HashMap<String, planning::Row>,
    pub alerts: Vec<String>,
}

impl Session {
    pub fn discard_overview(&self) {
        if let Some(a) = &self.0 {
            *a.overview.borrow_mut() = Cache::default();
        }
    }

    fn display_cache(&self, id: u64) -> Result<std::cell::RefMut<'_, Cache>> {
        let a = self.authorize(id, Operation::Inventory)?;
        let stamp = Self::book_revision(&a.books)?;
        let mut cache = a.overview.borrow_mut();
        if cache.stamp.as_ref() != Some(&stamp) {
            *cache = Cache { stamp: Some(stamp), ..Cache::default() };
        }
        Ok(cache)
    }

    pub fn display_revision(&self, id: u64, op: Operation) -> Result<(u64, i64, String)> {
        Self::book_revision(&self.authorize(id, op)?.books)
    }

    fn book_revision(db: &rusqlite::Connection) -> Result<(u64, i64, String)> {
        if !db.is_autocommit() { return Err("Display during write".into()); }
        // total_changes sees local writes, data_version sees other connections.
        Ok((
            db.total_changes(),
            db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))?,
            db.query_row("SELECT date('now','localtime')", [], |r| r.get::<_, String>(0))?,
        ))
    }

    pub(super) fn due_orders(&self, id: u64) -> Result<Arc<Vec<orders::Order>>> {
        let mut cache = self.display_cache(id)?;
        if let Some(orders) = &cache.orders { return Ok(orders.clone()); }
        let mut orders = self.orders(id)?;
        orders.retain(|o| o.status == "Submitted" && !o.due.is_empty());
        let orders = Arc::new(orders);
        cache.orders = Some(orders.clone());
        Ok(orders)
    }

    pub fn display_inbox(&self, id: u64, open: bool) -> Result<Arc<planning::Inbox>> {
        {
            let cache = self.display_cache(id)?;
            if let Some((detailed, inbox)) = &cache.inbox
                && (!open || *detailed) {
                return Ok(inbox.clone());
            }
        }
        let inbox = Arc::new(self.read_inbox(id, open, true)?);
        if !inbox.orders_unavailable {
            self.authorize(id, Operation::Inventory)?.overview.borrow_mut().inbox = Some((open, inbox.clone()));
        }
        Ok(inbox)
    }

    pub fn display_dashboard(&self, id: u64) -> Result<Arc<Overview>> {
        // Rolling movement age can change even without writes.
        let now = std::time::Instant::now();
        {
            let cache = self.display_cache(id)?;
            if let Some((at, view)) = &cache.overview
                && now.duration_since(*at).as_secs() < 1 {
                return Ok(view.clone());
            }
        }
        let orders = self.due_orders(id)?;
        let board = self.read_dashboard(id, &orders)?;
        let mut presets = self.item_presets(id).unwrap_or_default();
        presets.insert(0, (String::new(), "New item".into()));
        let mut plans = std::collections::HashMap::new();
        let mut alerts = vec![];
        if let Ok(rows) = self.stock_report(id, 90) {
            for mut row in rows {
                if row.archived || row.kind != "Tracked" { continue; }
                let messages = row.recent_alerts();
                if !messages.is_empty() {
                    alerts.push(format!("Last 30 days · {} · {}", row.name, messages.join(", ")));
                }
                if row.units <= row.point || row.units <= 0 {
                    plans.insert(std::mem::take(&mut row.key), row);
                }
            }
        }
        let view = Arc::new(Overview { board, presets, plans, alerts });
        // A cold read on a large book can itself take longer than the reuse
        // interval. Start the interval only once the snapshot is available.
        self.authorize(id, Operation::Inventory)?.overview.borrow_mut().overview =
            Some((std::time::Instant::now(), view.clone()));
        Ok(view)
    }
}

pub struct Stock {
    pub key: String,
    pub name: String,
    pub sku: String,
    pub point: i64,
    pub units: i64,
    pub group: usize,
    pub quantity:i64,
}
pub struct Dashboard {
    pub stock: Vec<Stock>,
    pub activity: Vec<(String, String, String, i64)>,
    pub overdue: Vec<orders::Order>,
    pub point: i64,
    pub quantity: i64,
}
fn bucket(units: i64, point: i64) -> usize {
    match units {
        ..0 => 4,
        0 => 3,
        n if n <= point => 2,
        _ => 1,
    }
}
impl Dashboard {
    pub fn counts(&self) -> [usize; 5] {
        let mut result = [self.stock.len(), 0, 0, 0, 0];
        for i in &self.stock {
            result[i.group] += 1
        }
        result
    }
}

impl Session {
    pub fn dashboard(&self, id: u64) -> Result<Dashboard> {
        self.read_dashboard(id, &self.orders(id)?)
    }

    fn read_dashboard(&self, id: u64, orders: &[orders::Order]) -> Result<Dashboard> {
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        let today = self.draft_defaults(id)?.0;
        let overdue = orders.iter()
            .filter(|o| o.status == "Submitted" && !o.due.is_empty() && o.due < today)
            .cloned().collect();
        let (point, quantity) = if db.table_exists(None, "company_settings")? {
            db.query_row(
                "SELECT point,quantity FROM company_settings WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
        } else {
            (10, 25)
        };
        let mut board = Dashboard {
            stock: vec![],
            activity: vec![],
            overdue,
            point,
            quantity,
        };
        if db.table_exists(None, "opening_movements")? {
            db.execute_batch(MOVEMENTS)?;
            db.execute_batch(planning::PLANS)?;
            board.stock=db.prepare("SELECT i.id,i.name,coalesce(b.units,i.opening),p.point,p.qty,i.sku FROM stock_items i LEFT JOIN balances b
              ON i.company_id=b.company AND i.id=b.item LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id WHERE i.company_id=? AND NOT archived AND kind='Tracked' ORDER BY 3,2,i.id")?
                .query_map([&a.slots.company],|r|{
                    let units=r.get(2)?;
                    let point = r.get::<_, Option<i64>>(3)?.unwrap_or(point);
                    Ok(Stock {
                        key: r.get(0)?, name: r.get(1)?, sku: r.get(5)?, units, point,
                        group: bucket(units, point), quantity: r.get::<_, Option<i64>>(4)?.unwrap_or(quantity),
                    })
                })?.collect::<rusqlite::Result<_>>()?;
            board.activity=db.prepare("SELECT i.id,i.name,m.reason,m.delta FROM adjustments m JOIN stock_items i
                ON i.company_id=m.company AND i.id=m.item WHERE m.company=? AND NOT i.archived ORDER BY m.rowid DESC LIMIT 6")?
                .query_map([&a.slots.company],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(board)
    }
}
