mod query;
use super::{Operation, Result, Session, uuid};
pub use query::PaletteQuery;
use rusqlite::{Connection, params};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn supplier_history_and_stock_survive_reopening() -> Result<()> {
    use super::Store;
    let root = std::env::temp_dir().join(format!("inventory-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    assert!(session.save_supplier(id ^ 1, "", "North", "").is_err());
    let supplier = session.save_supplier(id, "", "North", "123")?;
    session.save_supplier(id, &supplier, "Mill", "123")?;
    assert_eq!(session.suppliers(id, "mill", false, 0)?[0].id, supplier);
    let db = &session.authorize(id, Operation::Inventory)?.books;
    db.execute_batch(
        "CREATE TABLE purchases(supplier TEXT REFERENCES suppliers(id));
        CREATE TABLE customers(id TEXT PRIMARY KEY);",
    )?;
    db.execute("INSERT INTO purchases VALUES(?)", [&supplier])?;
    db.execute("INSERT INTO customers VALUES(?)", [&supplier])?;
    assert!(
        db.execute("DELETE FROM suppliers WHERE id=?", [&supplier])
            .is_err()
    );
    session.deactivate_supplier(id, &supplier)?;
    assert!(session.suppliers(id, "", false, 0)?.is_empty());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM customers JOIN purchases ON supplier=id",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        1
    );
    let current_supplier = session.save_supplier(id, "", "Orchard", "456")?;
    session.set_classification(id, "group:grocery", true)?;
    let mut item = Item {
        supplier: current_supplier.clone(),
        preset: "tea_coffee".into(),
        name: "Leaf".into(),
        barcode: "001".into(),
        kind: "Tracked".into(),
        opening: 12,
        price: 12345,
        model: "Spring".into(),
        brand: "Mountain".into(),
        ..Item::default()
    };
    let key = session.save_item(id, &item, &[])?;
    assert_eq!(
        session.catalog(id, "Grocery & Staples", "Active", false, 0)?[0].id,
        key
    );
    let categories = session.catalog_choices(id, 0)?;
    let category = categories.first().ok_or("Missing tea category")?.0.as_str();
    assert_eq!(session.catalog_counts(id)?, (1, 0));
    let filters = [category, "Mountain", current_supplier.as_str()];
    assert_eq!(
        session.catalog_filtered(id, "spring", "Active", false, 0, None, filters)?[0].id,
        key
    );
    assert!(
        session
            .export_filtered_catalog(id, "spring", "Active", &[], filters)?
            .contains("Leaf")
    );
    for n in 0..3 {
        let mut mismatch = filters;
        mismatch[n] = "missing";
        assert!(
            session
                .catalog_filtered(id, "", "Active", false, 0, None, mismatch)?
                .is_empty()
        );
        assert!(
            !session
                .export_filtered_catalog(id, "", "Active", &[], mismatch)?
                .contains("Leaf")
        );
    }
    session.deactivate_supplier(id, &current_supplier)?;
    item.supplier.clear();
    item.preset.clear();
    assert!(session.save_item(id, &item, &[]).is_err());
    db.execute_batch(
        "CREATE TEMP TRIGGER fail BEFORE INSERT ON opening_movements
        BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
    )?;
    item.barcode = "002".into();
    assert!(session.save_item(id, &item, &[]).is_err());
    drop(session);
    let session = store.unlock(owner)?;
    assert!(session.catalog(id, "002", "Active", false, 0)?.is_empty());
    let mut saved = session
        .catalog(id, "spring", "Tracked", false, 0)?
        .remove(0);
    assert_eq!((saved.opening, saved.price), (12, 12345));
    assert_eq!(saved.supplier, current_supplier);
    let db = &session.authorize(id, Operation::Inventory)?.books;
    assert_eq!(
        db.query_row(
            "SELECT sum(quantity) FROM opening_movements WHERE item=?",
            [&key],
            |r| r.get::<_, i64>(0)
        )?,
        12
    );
    let mut other = Store::prepare(&root, "South", owner)?;
    other.confirm()?;
    let south = Store::new(&root, other.id())?.unlock(owner)?;
    assert!(south.suppliers(other.id(), "", true, 0)?.is_empty());
    item.barcode = "001".into();
    south.save_item(other.id(), &item, &[])?;
    drop(south);
    for kind in ["Service", "Untracked"] {
        item.kind = kind.into();
        item.barcode.clear();
        assert!(session.save_item(id, &item, &[]).is_err());
        item.opening = 0;
        item.code = if kind == "Service" { "9987" } else { "8517" }.into();
        session.save_item(id, &item, &[])?;
        item.opening = 12;
    }
    saved.needs = true;
    session.save_item(id, &saved, &[])?;
    session.archive_item(id, &key)?;
    drop(session);
    let session = store.unlock(owner)?;
    for kind in ["Service", "Untracked"] {
        assert_eq!(session.catalog(id, "", kind, false, 0)?[0].opening, 0);
    }
    assert!(session.search_items(id, "001")?.is_empty());
    let preset = session.save_custom(id, None, "Blend", "chai", "Origin", "")?;
    assert!(
        session
            .save_specs(id, &key, &preset, &[("Origin", "Hidden")])
            .is_err()
    );
    let mut service = Item {
        kind: "Service".into(),
        name: "Delivery".into(),
        preset,
        code: "9987".into(),
        brand: "Parcel".into(),
        sku: "S-42".into(),
        ..Item::default()
    };
    assert!(session.save_item(id, &service, &[]).is_err());
    session.save_item(id, &service, &[("Origin", "Assam")])?;
    for term in ["Chai", "assam", "parcel", "S-42"] {
        assert_eq!(
            session.catalog(id, term, "Service", false, 0)?[0].name,
            "Delivery"
        );
    }
    service.preset.clear();
    for n in 0..13 {
        service.name = format!("Row {n:02}");
        session.save_item(id, &service, &[])?;
    }
    assert_eq!(
        session.catalog(id, "Row", "Active", false, 10)?[0].name,
        "Row 10"
    );
    assert_eq!(
        session.catalog(id, "Row", "Active", true, 0)?[0].name,
        "Row 12"
    );
    assert!(session.catalog(id, "001", "Archived", false, 0)?[0].needs);
    let db = &session.authorize(id, Operation::Inventory)?.books;
    assert_eq!(
        db.query_row("SELECT count(*) FROM opening_movements", [], |r| r
            .get::<_, i64>(0))?,
        1
    );
    drop(session);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

fn new_id() -> Result<String> {
    Ok(format!("{:032x}", u128::from_be_bytes(uuid()?)))
}

#[derive(Clone)]
pub struct Supplier {
    pub id: String,
    pub name: String,
    pub contact: String,
    pub terms: SupplierTerms,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct SupplierTerms {
    pub phone: String,
    pub email: String,
    pub address: String,
    pub notes: String,
    pub payment: String,
    pub lead_days: Option<i64>,
    pub minimum_milliunits: Option<i64>,
}

fn ensure_suppliers(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS suppliers(
        id TEXT PRIMARY KEY, company TEXT NOT NULL, name TEXT NOT NULL,
        contact TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 1,
        UNIQUE(company,id)) STRICT;
        CREATE TRIGGER IF NOT EXISTS preserve_supplier BEFORE DELETE ON suppliers
        BEGIN SELECT RAISE(ABORT,'Deactivate suppliers to preserve history'); END;",
    )?;
    Ok(())
}

impl Session {
    pub fn preset_group(key: &str) -> &'static str {
        super::registry::PRESETS
            .iter()
            .find(|entry| entry.0 == key)
            .and_then(|entry| {
                super::registry::GROUPS
                    .iter()
                    .find(|group| group.0 == entry.3)
            })
            .map_or("Custom preset", |group| group.1)
    }

    pub fn inventory_supplier_name(&self, company: u64, key: &str) -> Result<String> {
        let active = self.authorize(company, Operation::Inventory)?;
        if key.is_empty() {
            return Ok("None".into());
        }
        Ok(active.books.query_row(
            "SELECT name FROM suppliers WHERE company=? AND id=?",
            (&active.slots.company, key),
            |r| r.get(0),
        )?)
    }

    pub fn supplier_links(&self, company: u64) -> Result<std::collections::HashMap<String, i64>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !db.table_exists(None, "stock_items")? {
            return Ok(Default::default());
        }
        let mut query = db.prepare(
            "SELECT supplier,count(*) FROM stock_items
            WHERE company_id=? AND supplier IS NOT NULL GROUP BY supplier",
        )?;
        Ok(query
            .query_map([&active.slots.company], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn suppliers(
        &self,
        company: u64,
        term: &str,
        inactive: bool,
        offset: usize,
    ) -> Result<Vec<Supplier>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !db.table_exists(None, "suppliers")? {
            return Ok(Vec::new());
        }
        let mut rows = db.prepare("SELECT id,name,contact FROM suppliers WHERE company=?1 AND active=?2
            AND instr(lower(name||' '||contact),lower(?3)) ORDER BY name COLLATE NOCASE,id LIMIT 11 OFFSET ?4")?
            .query_map((&active.slots.company,!inactive,term.trim(),offset), |r| Ok(Supplier {
                id:r.get(0)?, name:r.get(1)?, contact:r.get(2)?, terms: SupplierTerms::default(),
            }))?.collect::<rusqlite::Result<Vec<_>>>()?;
        if db.table_exists(None, "supplier_terms")? {
            use rusqlite::OptionalExtension;
            let mut query = db.prepare(
                "SELECT coalesce(phone,''),coalesce(email,''),coalesce(address,''),
                coalesce(notes,''),coalesce(payment,''),minimum_milliunits
                FROM supplier_terms WHERE company=? AND supplier=?",
            )?;
            for row in &mut rows {
                row.terms = query
                    .query_row((&active.slots.company, &row.id), |r| {
                        Ok(SupplierTerms {
                            phone: r.get(0)?,
                            email: r.get(1)?,
                            address: r.get(2)?,
                            notes: r.get(3)?,
                            payment: r.get(4)?,
                            lead_days: None,
                            minimum_milliunits: r.get(5)?,
                        })
                    })
                    .optional()?
                    .unwrap_or_default();
            }
        }
        if db.table_exists(None, "lead_times")? {
            use rusqlite::OptionalExtension;
            let mut query =
                db.prepare("SELECT days FROM lead_times WHERE company=? AND supplier=?")?;
            for row in &mut rows {
                row.terms.lead_days = query
                    .query_row((&active.slots.company, &row.id), |r| r.get(0))
                    .optional()?
                    .flatten();
            }
        }
        Ok(rows)
    }

    pub fn save_supplier(
        &self,
        company: u64,
        id: &str,
        name: &str,
        contact: &str,
    ) -> Result<String> {
        self.write_supplier(company, id, name, contact, None)
    }

    pub fn save_profile(
        &self,
        company: u64,
        id: &str,
        name: &str,
        contact: &str,
        terms: &SupplierTerms,
        enabled: bool,
    ) -> Result<String> {
        self.write_supplier(company, id, name, contact, Some((terms, enabled)))
    }

    fn write_supplier(
        &self,
        company: u64,
        id: &str,
        name: &str,
        contact: &str,
        terms: Option<(&SupplierTerms, bool)>,
    ) -> Result<String> {
        let active = self.authorize(company, Operation::Inventory)?;
        let name = name.trim();
        if name.is_empty() {
            return Err("Supplier name required".into());
        }
        let tx = active.books.unchecked_transaction()?;
        ensure_suppliers(&tx)?;
        let owner = &active.slots.company;
        let key = if id.is_empty() {
            let key = new_id()?;
            tx.execute(
                "INSERT INTO suppliers(id,company,name,contact) VALUES(?,?,?,?)",
                (&key, owner, name, contact.trim()),
            )?;
            key
        } else {
            if tx.execute(
                "UPDATE suppliers SET name=?,contact=? WHERE company=? AND id=? AND active",
                (name, contact.trim(), owner, id),
            )? != 1
            {
                return Err("Unknown supplier".into());
            }
            id.to_owned()
        };
        if let Some((t, enabled)) = terms {
            if !enabled {
                tx.execute(
                    "UPDATE suppliers SET active=0 WHERE company=? AND id=?",
                    (owner, &key),
                )?;
            }
            tx.execute_batch(
                super::backup::known_table("supplier_terms").ok_or("Missing supplier schema")?,
            )?;
            tx.execute_batch(
                super::backup::known_table("lead_times").ok_or("Missing planning schema")?,
            )?;
            tx.execute(
                "DELETE FROM lead_times WHERE company=? AND supplier=?",
                (owner, &key),
            )?;
            if let Some(days) = t.lead_days {
                if !(0..=i64::from(i32::MAX)).contains(&days) {
                    return Err("Invalid lead time".into());
                }
                tx.execute("INSERT INTO lead_times VALUES(?,?,?)", (owner, &key, days))?;
            }
            tx.execute("INSERT INTO supplier_terms VALUES(?,?,nullif(?,''),nullif(?,''),nullif(?,''),nullif(?,''),nullif(?,''),?)
                ON CONFLICT(company,supplier) DO UPDATE SET phone=excluded.phone,email=excluded.email,
                address=excluded.address,notes=excluded.notes,payment=excluded.payment,
                minimum_milliunits=excluded.minimum_milliunits",
                params![owner, key, t.phone, t.email, t.address, t.notes, t.payment, t.minimum_milliunits])?;
        }
        tx.commit()?;
        Ok(key)
    }

    pub fn deactivate_supplier(&self, company: u64, id: &str) -> Result<()> {
        self.set_supplier_active(company, id, false)
    }

    pub fn reactivate_supplier(&self, company: u64, id: &str) -> Result<()> {
        self.set_supplier_active(company, id, true)
    }

    fn set_supplier_active(&self, company: u64, id: &str, enabled: bool) -> Result<()> {
        let active = self.authorize(company, Operation::Inventory)?;
        if active.books.execute(
            "UPDATE suppliers SET active=?1 WHERE company=?2 AND id=?3 AND active<>?1",
            (enabled, &active.slots.company, id),
        )? != 1
        {
            return Err("Unknown supplier".into());
        }
        Ok(())
    }
}

// Prices are paise and GST is in basis points. Codes retain leading zeros.
mod billing;
pub use billing::{Contact, Customer};
pub mod accounts;
pub mod checkout;
pub mod draft;
mod exchange;
pub mod history;
pub mod receipts;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub source: String,
    pub brand: String,
    pub model: String,
    pub sku: String,
    pub barcode: String,
    pub supplier: String,
    pub preset: String,
    pub specs: String,
    pub price: i64,
    pub cost: i64,
    pub gst: i64,
    pub code: String,
    pub kind: String,
    pub opening: i64,
    pub needs: bool,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub point: Option<i64>,
    #[serde(default)]
    pub quantity: Option<i64>,
    #[serde(default)]
    pub lead: Option<u32>,
    #[serde(default)]
    pub safety: Option<f64>,
    #[serde(default)]
    pub archived: bool,
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn new_item_defaults_are_snapshots_and_zero_overrides_survive_reopening() -> Result<()> {
    let root = std::env::temp_dir().join(new_id()?);
    let owner = ("owner", "synthetic owner");
    let store = super::Store::new(&root, 107)?;
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let mut settings = s.settings(107)?;
    settings.name = "North".into();
    settings.state = "18".into();
    settings.point = 17;
    settings.quantity = 31;
    settings.days = 12;
    settings.safety = 2.;
    s.save_settings(107, &settings)?;
    let first = s.save_item(
        107,
        &Item {
            name: "First".into(),
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    let zero = s.save_item(
        107,
        &Item {
            name: "Zero".into(),
            kind: "Tracked".into(),
            point: Some(0),
            quantity: Some(0),
            ..Item::default()
        },
        &[],
    )?;
    settings.point = 5;
    settings.quantity = 9;
    settings.days = 2;
    settings.safety = 1.;
    s.save_settings(107, &settings)?;
    drop(s);
    store.enroll(owner, ("clerk", "synthetic clerk"))?;
    let s = store.unlock(("clerk", "synthetic clerk"))?;
    assert!(s.save_settings(107, &settings).is_err());
    let second = s.save_item(
        107,
        &Item {
            name: "Second".into(),
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    let a = s.catalog_item(107, &first)?;
    assert_eq!(
        (a.point, a.quantity, a.lead, a.safety),
        (Some(17), Some(31), Some(12), Some(2.))
    );
    let mut z = s.catalog_item(107, &zero)?;
    z.name = "Zero edited".into();
    s.save_item(107, &z, &[])?;
    let z = s.catalog_item(107, &zero)?;
    assert_eq!((z.point, z.quantity), (Some(0), Some(0)));
    let b = s.catalog_item(107, &second)?;
    assert_eq!(
        (b.point, b.quantity, b.lead, b.safety),
        (Some(5), Some(9), Some(2), Some(1.))
    );
    let other = super::Store::new(&root, 108)?;
    other.setup(owner)?;
    let t = other.unlock(owner)?;
    assert!(s.catalog_item(108, &first).is_err());
    let key = t.save_item(
        108,
        &Item {
            name: "Other".into(),
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    assert_eq!(t.catalog_item(108, &key)?.point, Some(10));
    Ok(())
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS stock_items(
    company_id TEXT, id TEXT, name TEXT NOT NULL, source TEXT NOT NULL, brand TEXT NOT NULL,
    model TEXT NOT NULL, sku TEXT NOT NULL, barcode TEXT NOT NULL, supplier TEXT,
    preset_key TEXT, specs TEXT NOT NULL, price INTEGER NOT NULL CHECK(price>=0),
    cost INTEGER NOT NULL CHECK(cost>=0), gst INTEGER NOT NULL CHECK(gst BETWEEN 0 AND 10000),
    code TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('Tracked','Untracked','Service')),
    opening INTEGER NOT NULL CHECK(opening>=0 AND (kind='Tracked' OR opening=0)),
    needs INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0, category TEXT NOT NULL,
    PRIMARY KEY(company_id,id), FOREIGN KEY(company_id,supplier) REFERENCES suppliers(company,id)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS item_barcode ON stock_items(company_id,barcode) WHERE barcode<>'';
CREATE INDEX IF NOT EXISTS item_order ON stock_items(company_id,archived,name COLLATE NOCASE,id);
CREATE TABLE IF NOT EXISTS opening_movements(
    company TEXT,item TEXT,quantity INTEGER NOT NULL CHECK(quantity>0),
    PRIMARY KEY(company,item), FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)
) STRICT;";

impl Session {
    pub fn save_item(&self, company: u64, i: &Item, values: &[(&str, &str)]) -> Result<String> {
        self.save_catalog_item(company, i, values, None)
    }

    fn save_catalog_item(
        &self,
        company: u64,
        i: &Item,
        values: &[(&str, &str)],
        source: Option<(&str, &str)>,
    ) -> Result<String> {
        let active = self.authorize(company, Operation::Inventory)?;
        let owner = &active.slots.company;
        if i.name.trim().is_empty()
            || (!i.code.is_empty()
                && (!matches!(i.code.len(), 2 | 4 | 6 | 8)
                    || i.code.starts_with("99") != (i.kind == "Service")
                    || !i.code.bytes().all(|v| v.is_ascii_digit())))
        {
            return Err("Check name and classification code".into());
        }
        let tx = active.books.unchecked_transaction()?;
        ensure_suppliers(&tx)?;
        tx.execute_batch(SCHEMA)?;
        tx.execute_batch(super::backup::known_table("item_details").ok_or("Missing item schema")?)?;
        tx.execute_batch(planning::PLANS)?;
        if i.point.is_some_and(|v| v < 0)
            || i.quantity.is_some_and(|v| v < 0)
            || i.lead == Some(0)
            || i.safety.is_some_and(|v| !v.is_finite() || v < 1.)
        {
            return Err("Invalid reorder values".into());
        }
        let creating = i.id.is_empty();
        let id = if creating { new_id()? } else { i.id.clone() };
        let (old_supplier, old_preset) = if creating {
            (String::new(), String::new())
        } else {
            tx.query_row(
                "SELECT coalesce(supplier,''),coalesce(preset_key,'') FROM stock_items
                WHERE company_id=? AND id=? AND kind=? AND opening=?",
                (owner, &id, &i.kind, i.opening),
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )?
        };
        if !i.supplier.is_empty() && i.supplier != old_supplier {
            tx.query_row(
                "SELECT id FROM suppliers WHERE company=? AND id=? AND active",
                (owner, &i.supplier),
                |_| Ok(()),
            )?;
        }
        if !i.preset.is_empty()
            && i.preset != old_preset
            && !self.item_presets(company)?.iter().any(|p| p.0 == i.preset)
        {
            return Err("Unavailable preset".into());
        }
        let mut category = i.category.clone();
        if let Some(&(_, label, slug, _)) =
            super::registry::PRESETS.iter().find(|p| p.0 == i.preset)
        {
            let alias: String =
                tx.query_row("SELECT name FROM categories WHERE slug=?", [slug], |r| {
                    r.get(0)
                })?;
            let original = super::registry::CATEGORIES
                .iter()
                .find(|c| c.0 == slug)
                .map_or(slug, |c| c.1);
            category = format!("{label} {slug} {original} {alias}");
        }
        tx.execute(
            "INSERT INTO stock_items(company_id,id,name,source,brand,model,sku,barcode,supplier,
            preset_key,specs,price,cost,gst,code,kind,opening,needs,category)
            VALUES(?,?,?,?,?,?,?,?,nullif(?,''),nullif(?,''),?,?,?,?,?,?,?,?,?)
            ON CONFLICT(company_id,id) DO UPDATE SET name=excluded.name,source=excluded.source,
            brand=excluded.brand,model=excluded.model,sku=excluded.sku,barcode=excluded.barcode,
            supplier=excluded.supplier,preset_key=excluded.preset_key,specs=excluded.specs,
            price=excluded.price,cost=excluded.cost,gst=excluded.gst,code=excluded.code,
            needs=excluded.needs,category=excluded.category",
            params![
                owner,
                id,
                i.name.trim(),
                i.source.trim(),
                i.brand.trim(),
                i.model.trim(),
                i.sku.trim(),
                i.barcode.trim(),
                i.supplier,
                i.preset,
                i.specs,
                i.price,
                i.cost,
                i.gst,
                i.code,
                i.kind,
                i.opening,
                i.needs,
                category
            ],
        )?;
        if i.preset.starts_with("custom:") {
            super::custom::write_specs(&tx, owner, &id, &i.preset, values)?;
        }
        let (point, quantity, lead, safety): (i64, i64, u32, f64) =
            if tx.table_exists(None, "company_settings")? {
                tx.query_row(
                    "SELECT point,quantity,days,safety FROM company_settings WHERE id=1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?
            } else {
                (10, 25, 7, 1.5)
            };
        tx.execute(
            "INSERT INTO item_details(company,item,unit,description,lead,safety)
            VALUES(?,?,?,?,?,?) ON CONFLICT(company,item) DO UPDATE SET
            unit=excluded.unit,description=excluded.description,
            lead=coalesce(?7,item_details.lead),safety=coalesce(?8,item_details.safety)",
            params![
                owner,
                id,
                i.unit,
                i.description,
                i.lead.unwrap_or(lead),
                i.safety.unwrap_or(safety),
                i.lead,
                i.safety
            ],
        )?;
        tx.execute("INSERT INTO plans(company,item,point,qty) VALUES(?,?,?,?)
            ON CONFLICT(company,item) DO UPDATE SET point=coalesce(?5,plans.point),qty=coalesce(?6,plans.qty)",
            params![owner,id,i.point.unwrap_or(point),i.quantity.unwrap_or(quantity),i.point,i.quantity])?;
        tx.execute(
            "UPDATE stock_items SET archived=? WHERE company_id=? AND id=?",
            params![i.archived, owner, id],
        )?;
        if creating && i.opening > 0 {
            tx.execute(
                "INSERT INTO opening_movements VALUES(?,?,?)",
                (owner, &id, i.opening),
            )?;
        }
        if let Some((source, source_item)) = source {
            tx.execute_batch(
                super::backup::known_table("catalog_imports").ok_or("Missing import schema")?,
            )?;
            tx.execute(
                "INSERT INTO catalog_imports VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
                (owner, source, source_item, &id),
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn archive_item(&self, company: u64, id: &str) -> Result<()> {
        let active = self.authorize(company, Operation::Inventory)?;
        if active.books.execute(
            "UPDATE stock_items SET archived=1 WHERE company_id=? AND id=? AND NOT archived",
            (&active.slots.company, id),
        )? != 1
        {
            return Err("Unknown item".into());
        }
        Ok(())
    }

    pub fn catalog(
        &self,
        company: u64,
        term: &str,
        filter: &str,
        descending: bool,
        offset: usize,
    ) -> Result<Vec<Item>> {
        self.catalog_page(company, term, filter, descending, offset, None)
    }

    fn catalog_page(
        &self,
        company: u64,
        term: &str,
        filter: &str,
        descending: bool,
        offset: usize,
        key: Option<&str>,
    ) -> Result<Vec<Item>> {
        self.catalog_filtered(company, term, filter, descending, offset, key, [""; 3])
    }

    pub fn catalog_choices(&self, company: u64, facet: usize) -> Result<Vec<(String, String)>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !db.table_exists(None, "stock_items")? {
            return Ok(Vec::new());
        }
        let sql = match facet {
            0 => {
                "SELECT DISTINCT category,category FROM stock_items WHERE company_id=?1 AND category<>'' ORDER BY category COLLATE NOCASE"
            }
            1 => {
                "SELECT DISTINCT brand,brand FROM stock_items WHERE company_id=?1 AND brand<>'' ORDER BY brand COLLATE NOCASE"
            }
            2 if db.table_exists(None, "suppliers")? => {
                "SELECT id,name FROM suppliers WHERE company=?1 ORDER BY name COLLATE NOCASE,id"
            }
            _ => return Ok(Vec::new()),
        };
        let mut stmt = db.prepare(sql)?;
        Ok(stmt
            .query_map([&active.slots.company], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn catalog_counts(&self, company: u64) -> Result<(usize, usize)> {
        let active = self.authorize(company, Operation::Inventory)?;
        if !active.books.table_exists(None, "stock_items")? {
            return Ok((0, 0));
        }
        Ok(active.books.query_row("SELECT count(*),coalesce(sum(needs),0) FROM stock_items WHERE company_id=?1 AND archived=0",[&active.slots.company],|r|Ok((r.get(0)?,r.get(1)?)))?)
    }

    pub fn catalog_filtered(
        &self,
        company: u64,
        term: &str,
        filter: &str,
        descending: bool,
        offset: usize,
        key: Option<&str>,
        facets: [&str; 3],
    ) -> Result<Vec<Item>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !count_table(db, "opening_movements")? {
            return Ok(Vec::new());
        }
        let custom = if count_table(db, "custom_presets")? {
            "OR EXISTS(SELECT 1 FROM custom_names n WHERE n.key=i.preset_key AND instr(lower(n.name),lower(?3)))
             OR EXISTS(SELECT 1 FROM item_specs s WHERE s.company=i.company_id AND s.item=i.id
                AND s.key=i.preset_key AND instr(lower(s.field||' '||s.value),lower(?3)))"
        } else {
            ""
        };
        // Legacy books may have either optional table. Each join is unique on
        // (company, item), so duplicates and the lookahead row keep their order.
        let (details, detail_join) = if count_table(db, "item_details")? {
            (
                "coalesce(d.unit,''),coalesce(d.description,''),d.lead,d.safety",
                "LEFT JOIN item_details d ON d.company=i.company_id AND d.item=i.id",
            )
        } else {
            ("'','',NULL,NULL", "")
        };
        let (plan, plan_join) = if count_table(db, "plans")? {
            ("p.point,p.qty", "LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id")
        } else {
            ("NULL,NULL", "")
        };
        let order = if descending { "DESC" } else { "ASC" };
        let sql = format!(
            "SELECT id,name,source,brand,model,sku,barcode,coalesce(supplier,''),
            coalesce(preset_key,''),specs,price,cost,gst,code,kind,opening,needs,
            category,archived,{details},{plan}
            FROM stock_items i {detail_join} {plan_join}
            WHERE company_id=?1 AND (?5 IS NULL OR id=?5) AND archived=(?2='Archived')
            AND (?6='' OR category=?6) AND (?7='' OR brand=?7) AND (?8='' OR supplier=?8)
            AND (?2 IN ('Active','Archived') OR kind=?2 OR (?2='Needs Details' AND needs))
            AND (?3='' OR instr(lower(name||' '||source||' '||brand||' '||model||' '||sku||' '||
                barcode||' '||category||' '||specs||' '||code),lower(?3)) {custom})
            ORDER BY name COLLATE NOCASE {order},id {order} LIMIT 11 OFFSET ?4"
        );
        let items: Vec<Item> = db
            .prepare(&sql)?
            .query_map(
                (
                    &active.slots.company,
                    filter,
                    term.trim(),
                    offset,
                    key,
                    facets[0],
                    facets[1],
                    facets[2],
                ),
                |r| {
                    Ok(Item {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        source: r.get(2)?,
                        brand: r.get(3)?,
                        model: r.get(4)?,
                        sku: r.get(5)?,
                        barcode: r.get(6)?,
                        supplier: r.get(7)?,
                        preset: r.get(8)?,
                        specs: r.get(9)?,
                        price: r.get(10)?,
                        cost: r.get(11)?,
                        gst: r.get(12)?,
                        code: r.get(13)?,
                        kind: r.get(14)?,
                        opening: r.get(15)?,
                        needs: r.get(16)?,
                        category: r.get(17)?,
                        archived: r.get(18)?,
                        unit: r.get(19)?,
                        description: r.get(20)?,
                        lead: r.get(21)?,
                        safety: r.get(22)?,
                        point: r.get(23)?,
                        quantity: r.get(24)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn catalog_preserves_lookahead_and_legacy_item_defaults() -> Result<()> {
    let store = super::Store::new(&std::env::temp_dir().join(new_id()?), 30)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let session = store.unlock(owner)?;
    let mut expected = vec![];
    for n in 0..12 {
        let mut item = Item {
            name: "Tea".into(),
            kind: "Tracked".into(),
            sku: format!("tea-{n}"),
            brand: "Estate".into(),
            category: "Drinks".into(),
            unit: "box".into(),
            description: format!("Batch {n}"),
            lead: Some(3),
            safety: Some(1.5),
            point: Some(n),
            quantity: Some(0),
            archived: n == 11,
            ..Item::default()
        };
        item.id = session.save_item(30, &item, &[])?;
        expected.push(item);
    }
    let archived = expected.pop().unwrap();
    expected.sort_by(|a, b| b.id.cmp(&a.id));
    let db = &session.authorize(30, Operation::Inventory)?.books;
    for details in [true, false] {
        for plans in [true, false] {
            let tx = db.unchecked_transaction()?;
            if !details {
                tx.execute_batch("DROP TABLE item_details")?;
            }
            if !plans {
                tx.execute_batch("DROP TABLE plans")?;
            }
            let legacy = |mut item: Item| {
                if !details {
                    item.unit.clear();
                    item.description.clear();
                    item.lead = None;
                    item.safety = None;
                }
                if !plans {
                    item.point = None;
                    item.quantity = None;
                }
                item
            };
            let rows = session.catalog_filtered(
                30, "tea", "Active", true, 0, None, ["Drinks", "Estate", ""],
            )?;
            assert!(rows.into_iter().eq(expected.iter().cloned().map(legacy)));
            assert!(session.catalog(30, "", "Archived", false, 0)? == [legacy(archived.clone())]);
            tx.rollback()?;
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn bulk_prices_preserve_unselected_items_and_report_each_failure() -> Result<()> {
    use super::Store;
    let root = std::env::temp_dir().join(format!("bulk-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    let mut item = Item {
        name: "Tea".into(),
        price: 115,
        kind: "Tracked".into(),
        ..Item::default()
    };
    let tea = session.save_item(id, &item, &[])?;
    item.name = "Milk".into();
    session.save_item(id, &item, &[])?;
    let rows = [tea.clone(), "missing".into()];
    assert!(session.bulk_price(id ^ 1, &rows, 200, false).is_err());
    let preview = session.bulk_price(id, &rows, 200, false)?;
    assert!(preview[0].is_ok() && preview[1].is_err());
    assert_eq!(
        session.catalog(id, "Tea", "Active", false, 0)?[0].price,
        115
    );
    let results = session.bulk_price(id, &rows, 200, true)?;
    assert!(results[0].is_ok() && results[1].is_err());
    drop(session);
    let session = store.unlock(owner)?;
    let items = session.catalog(id, "", "Active", false, 0)?;
    assert_eq!((items[0].price, items[1].price), (115, 200));
    assert_eq!(items[1].id, tea);
    Ok(())
}

impl Session {
    pub fn bulk_price(
        &self,
        company: u64,
        selected: &[String],
        price: i64,
        apply: bool,
    ) -> Result<Vec<Result<String>>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        let owner = &active.slots.company;
        Ok(selected.iter().map(|key| {
            if price<0 {return Err("Negative price".into())}
            let (name,old):(String,i64)= db.query_row("SELECT name,price FROM stock_items WHERE company_id=? AND id=? AND NOT archived",
                (owner,key),|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"Item unavailable")?;
            if apply && db.execute("UPDATE stock_items SET price=? WHERE company_id=? AND id=? AND NOT archived AND price=?",
                (price,owner,key,old))? != 1 {return Err("Item changed".into())}
            Ok(format!("{name} · {}.{:02} → {}.{:02}",old/100,old%100,price/100,price%100))
        }).collect())
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn failed_movement_rolls_back_balance() -> Result<()> {
    use super::Store;
    let root = std::env::temp_dir().join(format!("history-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    let key = session.save_item(
        id,
        &Item {
            name: "Leaf".into(),
            kind: "Tracked".into(),
            opening: 7,
            ..Item::default()
        },
        &[],
    )?;
    session.adjust(id, &key, 5, "Quick Entry")?;
    session.adjust(id, &key, -2, "Damage")?;
    assert!(session.adjust(id, &key, -11, "Damage").is_err());
    assert!(session.history(id ^ 1, &key).is_err());
    session.authorize(id,Operation::Inventory)?.books.execute_batch(
        "CREATE TEMP TRIGGER fail BEFORE INSERT ON adjustments BEGIN SELECT RAISE(ABORT,'failure'); END;")?;
    assert!(session.adjust(id, &key, 4, "Quick Entry").is_err());
    drop(session);
    let session = store.unlock(owner)?;
    let (balance, events) = session.history(id, &key)?;
    assert_eq!(balance, 10);
    assert_eq!(
        events,
        vec![
            ("Opening".into(), 7),
            ("Quick Entry".into(), 5),
            ("Damage".into(), -2)
        ]
    );
    Ok(())
}

const MOVEMENTS:&str="
CREATE TABLE IF NOT EXISTS balances(company TEXT,item TEXT,units INTEGER NOT NULL,
 PRIMARY KEY(company,item),FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)) STRICT;
CREATE TABLE IF NOT EXISTS adjustments(company TEXT,item TEXT,delta INTEGER NOT NULL,reason TEXT NOT NULL,
 actor TEXT NOT NULL,created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
 FOREIGN KEY(company,item) REFERENCES balances(company,item)) STRICT;";

impl Session {
    pub fn adjust(&self, company: u64, key: &str, delta: i64, reason: &str) -> Result<()> {
        let a = self.authorize(company, Operation::Inventory)?;
        if delta == 0 || reason.trim().is_empty() {
            return Err("Enter a change and reason".into());
        }
        let tx = a.books.unchecked_transaction()?;
        tx.execute_batch(MOVEMENTS)?;
        let owner = &a.slots.company;
        tx.execute(
            "INSERT INTO balances SELECT company_id,id,opening FROM stock_items
             WHERE company_id=?1 AND id=?2 AND kind='Tracked' AND NOT archived
             ON CONFLICT(company,item) DO NOTHING",
            (owner, key),
        )?;
        if tx.execute("UPDATE balances SET units=units+?1 WHERE company=?2 AND item=?3 AND (?1>0 OR units+?1>=0) AND EXISTS
            (SELECT 1 FROM stock_items WHERE company_id=?2 AND id=?3 AND kind='Tracked' AND NOT archived)", (delta,owner,key))?!=1 {return Err("Select an active tracked item".into())}
        tx.execute(
            "INSERT INTO adjustments(company,item,delta,reason,actor) VALUES(?,?,?,?,?)",
            (owner, key, delta, reason.trim(), &a.name),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn history(&self, company: u64, key: &str) -> Result<(i64, Vec<(String, i64)>)> {
        let a = self.authorize(company, Operation::Inventory)?;
        let db = &a.books;
        db.execute_batch(MOVEMENTS)?;
        let args = (&a.slots.company, key);
        let units=db.query_row("SELECT coalesce(b.units,i.opening) FROM stock_items i LEFT JOIN balances b
            ON i.company_id=b.company AND i.id=b.item WHERE i.company_id=? AND i.id=? AND kind='Tracked'",args,|r|r.get(0))?;
        // Legacy opening_movements allows positive quantities only. A linked Tally
        // item with zero opening still has one historical baseline.
        let zero_baseline=db.table_exists(None,"tally_sources")? && db.prepare(
            "SELECT 1 FROM tally_sources t JOIN stock_items i ON i.id=t.record_id AND i.company_id=t.company
             WHERE t.company=? AND t.record_id=? AND t.kind='Stock' AND i.opening=0")?.exists(args)?;
        let events=db.prepare("SELECT 'Opening',quantity FROM opening_movements WHERE company=?1 AND item=?2
            UNION ALL SELECT 'Opening',0 WHERE ?3
            UNION ALL SELECT reason,delta FROM (SELECT * FROM adjustments WHERE company=?1 AND item=?2 ORDER BY rowid)")?
            .query_map((args.0,args.1,zero_baseline),|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok((units, events))
    }
}
pub mod dashboard;
pub mod orders;
pub mod planning;
pub mod tally;

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn supplier_terms_follow_the_id_across_restart_and_reactivation() -> Result<()> {
    let root = std::env::temp_dir().join(format!("terms-{:x?}", uuid()?));
    let owner = ("owner", "synthetic password");
    let store = super::Store::new(&root, 42)?;
    store.setup(owner)?;
    let s = store.unlock(owner)?;
    let first = s.save_supplier(42, "", "Mill", "Mira")?;
    let second = s.save_supplier(42, "", "Mill", "Ari")?;
    let neighbor = super::Store::new(&root, 43)?;
    neighbor.setup(owner)?;
    let other = neighbor.unlock(owner)?;
    other.save_supplier(43, "", "Mill", "Mira")?;
    let item = s.save_item(
        42,
        &Item {
            name: "Leaf".into(),
            kind: "Tracked".into(),
            ..Item::default()
        },
        &[],
    )?;
    let lines = [orders::Line::new(&item, 5, 8000)];
    let number = s.submit_order(42, None, &first, "", &lines)?;
    let original = s.order(42, &number)?.party;
    let mut terms = SupplierTerms {
        phone: "00123".into(),
        email: "m@example.org".into(),
        address: "North".into(),
        notes: "Gate 2".into(),
        payment: "Net 30".into(),
        lead_days: Some(0),
        minimum_milliunits: None,
    };
    assert!(
        s.save_profile(43, &first, "Mill", "Mira", &terms, true)
            .is_err()
    );
    s.save_profile(42, &first, "Mill", "Mira", &terms, true)?;
    terms.minimum_milliunits = Some(-1);
    assert!(
        s.save_profile(42, &first, "Wrong", "", &terms, true)
            .is_err()
    );
    terms.minimum_milliunits = None;
    s.deactivate_supplier(42, &first)?;
    assert!(s.submit_order(42, None, &first, "", &lines).is_err());
    assert_eq!(s.order(42, &number)?.party, original);
    assert_eq!(
        other.suppliers(43, "Mira", false, 0)?[0].terms,
        SupplierTerms::default()
    );
    drop(other);
    drop(s);
    let s = store.unlock(owner)?;
    let rows = s.suppliers(42, "Mill", false, 0)?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, second);
    assert_eq!(rows[0].terms, SupplierTerms::default());
    s.reactivate_supplier(42, &first)?;
    assert_eq!(s.suppliers(42, "Mira", false, 0)?[0].terms, terms);
    let inactive = s.save_profile(42, "", "Mill", "Ina", &terms, false)?;
    assert_eq!(s.suppliers(42, "Ina", true, 0)?[0].id, inactive);
    assert!(s.suppliers(42, "Ina", false, 0)?.is_empty());
    terms.lead_days = Some(-1);
    assert!(
        s.save_profile(42, &first, "Wrong", "", &terms, true)
            .is_err()
    );
    terms.lead_days = None;
    terms.minimum_milliunits = Some(2075);
    s.save_profile(42, &first, "New name", "Mira", &terms, true)?;
    assert_eq!(s.order(42, &number)?.party, original);
    assert_eq!(s.suppliers(42, "Mira", false, 0)?[0].terms, terms);
    drop(s);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

impl Session {
    pub fn search_stock(&self, company: u64, key: &str) -> Result<(String, String, i64, i64)> {
        let a = self.authorize(company, Operation::Inventory)?;
        let db = &a.books;
        let point = if db.table_exists(None, "company_settings")? {
            db.query_row("SELECT point FROM company_settings WHERE id=1", [], |r| {
                r.get::<_, i64>(0)
            })?
        } else {
            10
        };
        Ok(db.query_row(
            "SELECT i.name,i.sku,coalesce(b.units,i.opening),coalesce(p.point,?3)
            FROM stock_items i LEFT JOIN balances b ON b.company=i.company_id AND b.item=i.id
            LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id
            WHERE i.company_id=?1 AND i.id=?2 AND NOT i.archived",
            (&a.slots.company, key, point),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?)
    }
}

#[cfg(test)]
impl Session {
    pub fn baseline_catalog_filtered(
        &self,
        company: u64,
        term: &str,
        filter: &str,
        descending: bool,
        offset: usize,
        key: Option<&str>,
        facets: [&str; 3],
    ) -> Result<Vec<Item>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !count_table(db, "opening_movements")? {
            return Ok(Vec::new());
        }
        let custom = if count_table(db, "custom_presets")? {
            "OR EXISTS(SELECT 1 FROM custom_names n WHERE n.key=i.preset_key AND instr(lower(n.name),lower(?3)))
             OR EXISTS(SELECT 1 FROM item_specs s WHERE s.company=i.company_id AND s.item=i.id
                AND s.key=i.preset_key AND instr(lower(s.field||' '||s.value),lower(?3)))"
        } else {
            ""
        };
        let order = if descending { "DESC" } else { "ASC" };
        let sql = format!(
            "SELECT id,name,source,brand,model,sku,barcode,coalesce(supplier,''),
            coalesce(preset_key,''),specs,price,cost,gst,code,kind,opening,needs FROM stock_items i
            WHERE company_id=?1 AND (?5 IS NULL OR id=?5) AND archived=(?2='Archived')
            AND (?6='' OR category=?6) AND (?7='' OR brand=?7) AND (?8='' OR supplier=?8)
            AND (?2 IN ('Active','Archived') OR kind=?2 OR (?2='Needs Details' AND needs))
            AND (?3='' OR instr(lower(name||' '||source||' '||brand||' '||model||' '||sku||' '||
                barcode||' '||category||' '||specs||' '||code),lower(?3)) {custom})
            ORDER BY name COLLATE NOCASE {order},id {order} LIMIT 11 OFFSET ?4"
        );
        let mut items: Vec<Item> = db
            .prepare(&sql)?
            .query_map(
                (
                    &active.slots.company,
                    filter,
                    term.trim(),
                    offset,
                    key,
                    facets[0],
                    facets[1],
                    facets[2],
                ),
                |r| {
                    Ok(Item {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        source: r.get(2)?,
                        brand: r.get(3)?,
                        model: r.get(4)?,
                        sku: r.get(5)?,
                        barcode: r.get(6)?,
                        supplier: r.get(7)?,
                        preset: r.get(8)?,
                        specs: r.get(9)?,
                        price: r.get(10)?,
                        cost: r.get(11)?,
                        gst: r.get(12)?,
                        code: r.get(13)?,
                        kind: r.get(14)?,
                        opening: r.get(15)?,
                        needs: r.get(16)?,
                        ..Item::default()
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        for item in &mut items {
            (item.category, item.archived) = db.query_row(
                "SELECT category,archived FROM stock_items WHERE company_id=? AND id=?",
                (&active.slots.company, &item.id),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if count_table(db, "item_details")? {
                use rusqlite::OptionalExtension;
                if let Some((unit,description,lead,safety)) = db.query_row(
                    "SELECT unit,description,lead,safety FROM item_details WHERE company=? AND item=?",
                    (&active.slots.company,&item.id), |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()? {
                    item.unit=unit; item.description=description; item.lead=lead; item.safety=safety;
                }
            }
            if count_table(db, "plans")? {
                use rusqlite::OptionalExtension;
                if let Some((point, quantity)) = db
                    .query_row(
                        "SELECT point,qty FROM plans WHERE company=? AND item=?",
                        (&active.slots.company, &item.id),
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?
                {
                    item.point = point;
                    item.quantity = quantity;
                }
            }
        }
        Ok(items)
    }
}

#[cfg(test)]
pub(crate) static METADATA: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn count_table(db: &Connection, table: &str) -> rusqlite::Result<bool> {
    #[cfg(test)]
    METADATA.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    db.table_exists(None, table)
}
