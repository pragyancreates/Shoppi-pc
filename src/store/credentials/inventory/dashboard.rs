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
    let mut settings = s.settings(76)?;
    settings.name = "North".into();
    settings.state = "18".into();
    settings.point = 0;
    s.save_settings(76, &settings)?;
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
        let a = self.authorize(id, Operation::Inventory)?;
        let db = &a.books;
        let today = self.draft_defaults(id)?.0;
        let overdue = self
            .orders(id)?
            .into_iter()
            .filter(|o| o.status == "Submitted" && !o.due.is_empty() && o.due < today)
            .collect();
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
