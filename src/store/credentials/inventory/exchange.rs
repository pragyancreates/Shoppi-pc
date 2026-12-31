use super::{Item, Operation, Result, Session};
use csv::StringRecord;

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn catalog_moves_between_books_without_changing_text_or_supplier_identity() -> Result<()> {
    use super::super::{Store, uuid};
    let root = std::env::temp_dir().join(format!("catalog-roundtrip-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let source = Store::new(&root, 106)?;
    let target = Store::new(&root, 107)?;
    source.setup(owner)?;
    target.setup(owner)?;
    let s = source.unlock(owner)?;
    let supplier = s.save_supplier(106, "", "Mill", "")?;
    s.save_item(
        106,
        &Item {
            name: "=茶,\"leaf\"\n新".into(),
            barcode: "00123".into(),
            sku: "'literal".into(),
            brand: "+Brand".into(),
            model: "@Model".into(),
            source: "-description".into(),
            supplier,
            kind: "Tracked".into(),
            opening: 7,
            price: 11370,
            cost: 5000,
            gst: 0,
            code: "0902".into(),
            unit: "001".into(),
            description: "quoted \"description\"\n新".into(),
            category: "Tea".into(),
            lead: Some(4),
            safety: Some(2.),
            point: Some(0),
            quantity: Some(0),
            ..Item::default()
        },
        &[],
    )?;
    let key = s.catalog(106, "00123", "Active", false, 0)?[0].id.clone();
    s.save_item(106, &Item {
        name: "Other".into(), barcode: "00124".into(), kind: "Tracked".into(),
        price: 100, ..Item::default()
    }, &[])?;
    let data = s.export_catalog(106, "0012", "Tracked", std::slice::from_ref(&key))?;
    let t = target.unlock(owner)?;
    let supplier = t.save_supplier(107, "", "Mill", "")?;
    for _ in 0..2 {
        let report = t.import_items(107, &data)?;
        assert!(report.iter().all(|r| r.contains("Saved")), "{report:?}");
    }
    drop(t);
    let t = target.unlock(owner)?;
    let items = t.catalog(107, "", "Active", false, 0)?;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!((&item.name, &item.barcode, &item.sku, &item.brand, &item.model),
        (&"=茶,\"leaf\"\n新".to_string(), &"00123".to_string(),
         &"'literal".to_string(), &"+Brand".to_string(), &"@Model".to_string()));
    assert_eq!(item.supplier, supplier);
    assert_eq!(
        (item.lead, item.default_lead, item.safety),
        (Some(4), Some(7), Some(2.))
    );
    assert_eq!((item.gst, item.price, item.cost), (0, 11370, 5000));
    assert_eq!((item.unit.as_str(), item.description.as_str(), item.category.as_str(),
        item.point, item.quantity), ("001", "quoted \"description\"\n新", "Tea", Some(0), Some(0)));
    assert_eq!(t.history(107, &item.id)?.1, vec![("Opening".into(), 7)]);
    let second = t.save_supplier(107, "", "MILL", "")?;
    for inactive in [false, true] {
        if inactive {
            t.deactivate_supplier(107, &supplier)?;
            t.deactivate_supplier(107, &second)?;
        }
        let report = t.import_items(107, &data)?;
        assert!(report[0].contains("Warning"), "{report:?}");
        assert!(t.catalog_item(107, &item.id)?.supplier.is_empty());
    }
    s.archive_item(106, &key)?;
    assert!(t.import_items(107, &s.export_catalog(106, "00123", "Active", &[])?)?.is_empty());
    let archived = s.export_catalog(106, "00123", "Archived", &[])?;
    let report = t.import_items(107, &archived.replace("'Mill", "'Missing"))?;
    assert!(report[0].contains("Warning"), "{report:?}");
    let saved = t.catalog(107, "", "Archived", false, 0)?;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, item.id);
    assert!(saved[0].supplier.is_empty());
    assert_eq!(t.history(107, &item.id)?.1.len(), 1);
    let mut legacy = csv::Writer::from_writer(Vec::new());
    legacy.write_record(HEADER.split(','))?;
    legacy.write_record(["107", "[]", &item.id, "Legacy", "", "", "", "", "00123",
        "", "", "", "11370", "5000", "0", "0902", "Tracked", "7", "false"])?;
    let report = t.import_items(107, &String::from_utf8(legacy.into_inner()?)?)?;
    assert!(report[0].contains("Saved"), "{report:?}");
    let updated = t.catalog(107, "Legacy", "Archived", false, 0)?;
    assert_eq!(updated[0].unit, item.unit);
    assert_eq!(updated[0].description, item.description);
    assert_eq!(updated[0].category, item.category);
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn quoted_rows_retry_without_copying_successes() -> Result<()> {
    use super::super::{Store, uuid};
    let root = std::env::temp_dir().join(format!("exchange-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let session = Store::new(&root, id)?.unlock(owner)?;
    let supplier = session.save_supplier(id, "", "Mill", "")?;
    let name = "चाय, \"leaf\"\n新";
    let key = session.save_item(
        id,
        &Item {
            name: name.into(),
            barcode: "00123".into(),
            supplier: supplier.clone(),
            kind: "Tracked".into(),
            price: 10001,
            ..Item::default()
        },
        &[],
    )?;
    let csv = session.export_items(id)?;
    let revised = csv.replace(",10001,", ",20002,");
    let extra = format!("{id},'[],,'Milk,,,,,'0009,,,,invalid,0,0,,'Tracked,0,false,,,,,,,,false,0,\n");
    let data = format!("{revised}{extra}");
    assert_eq!(session.import_items(id, &data)?.len(), 2);
    assert_eq!(session.catalog(id, "", "Active", false, 0)?.len(), 1);
    for _ in 0..2 {
        let report = session.import_items(id, &data.replace("invalid", "300"))?;
        assert!(
            report.iter().all(|line| line.contains("Saved")),
            "{report:?}"
        );
    }
    assert_eq!(session.catalog(id, "", "Active", false, 0)?.len(), 2);
    let item = session.catalog(id, "00123", "Active", false, 0)?.remove(0);
    assert_eq!(
        (item.name.as_str(), item.price, item.supplier),
        (name, 20002, supplier)
    );
    let mut label = String::new();
    session.labels(id, &[key], |html| {
        label.push_str(html);
        Ok(())
    })?;
    assert!(label.contains("00123") && label.contains("<rect"));
    assert!(session.export_items(id ^ 1).is_err());
    Ok(())
}

const HEADER: &str = "company,attributes,id,name,source,brand,model,sku,barcode,supplier,preset,specs,price_paise,cost_paise,gst_hundredths,code,kind,opening,needs";
const PORTABLE_HEADER: &str = "company_v2,attributes,id,name,source,brand,model,sku,barcode,supplier,preset,specs,price_paise,cost_paise,gst_hundredths,code,kind,opening,needs,unit,description,category,reorder_point,order_quantity,lead_days,safety_multiplier,archived,stock";

// V2 prefixes every nonempty text cell, not only formulas. This is reversible
// for literal apostrophes and keeps numeric-looking identifiers as text.
fn portable_header() -> String {
    format!(
        "{},default_lead_days",
        PORTABLE_HEADER.replacen("company_v2", "company_v3", 1)
    )
}

fn text_column(n: usize) -> bool {
    matches!(n, 1..=11 | 15 | 16 | 19..=21)
}

impl Session {
    pub fn export_items(&self, id: u64) -> Result<String> {
        self.export_catalog(id, "", "Active", &[])
    }

    pub fn export_catalog(&self, id: u64, term: &str, filter: &str, selected: &[String]) -> Result<String> {
        self.export_filtered_catalog(id,term,filter,selected,["";3])
    }
    pub fn export_filtered_catalog(&self,id:u64,term:&str,filter:&str,selected:&[String],facets:[&str;3])->Result<String>{
        let a = self.authorize(id, Operation::Export)?;
        let mut out = csv::WriterBuilder::new()
            .has_headers(false)
            .from_writer(vec![]);
        let header = portable_header();
        out.write_record(header.split(','))?;
        let mut offset = 0;
        loop {
            let rows = self.catalog_filtered(id,term,filter,false,offset,None,facets)?;
            let more = rows.len() > 10;
            for mut item in rows.into_iter().take(10) {
                if !selected.is_empty() && !selected.contains(&item.id) {
                    continue;
                }
                let mut attributes = Vec::<(String, String)>::new();
                if item.preset.starts_with("custom:") {
                    attributes=a.books.prepare("SELECT field,value FROM item_specs WHERE company=? AND item=? AND key=? ORDER BY field")?
                        .query_map((&a.slots.company,&item.id,&item.preset),|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
                }
                if !item.supplier.is_empty() {
                    item.supplier = self.inventory_supplier_name(id, &item.supplier)?;
                }
                let mut row = csv::WriterBuilder::new()
                    .has_headers(false)
                    .from_writer(vec![]);
                let stock = if item.kind == "Tracked" {
                    self.history(id, &item.id)?.0
                } else {
                    0
                };
                let default_lead = item.default_lead;
                row.serialize((
                    id,
                    serde_json::to_string(&attributes)?,
                    item,
                    stock,
                    default_lead,
                ))?;
                let bytes = row.into_inner()?;
                let record = csv::ReaderBuilder::new().has_headers(false)
                    .from_reader(bytes.as_slice()).records().next().ok_or("Missing catalog row")??;
                out.write_record(record.iter().enumerate().map(|(n, value)| {
                    if text_column(n) && !value.is_empty() { format!("'{value}") }
                    else { value.to_owned() }
                }))?;
            }
            if !more {
                break;
            }
            offset += 10;
        }
        Ok(String::from_utf8(out.into_inner()?)?)
    }

    pub fn import_items(&self, id: u64, data: &str) -> Result<Vec<String>> {
        let a = self.authorize(id, Operation::Inventory)?;
        let mut input = csv::Reader::from_reader(data.as_bytes());
        let v3 = input.headers()?.iter().eq(portable_header().split(','));
        let portable = v3 || input.headers()?.iter().eq(PORTABLE_HEADER.split(','));
        if !portable && !input.headers()?.iter().eq(HEADER.split(',')) {
            return Err("Use exported catalog headers".into());
        }
        let mut report = vec![];
        for (n, row) in input.records().enumerate() {
            let save = || -> Result<String> {
                let encoded = row?;
                let row: StringRecord = encoded.iter().enumerate().map(|(n, value)| {
                    if portable && text_column(n) { value.strip_prefix('\'').unwrap_or(value) }
                    else { value }
                }).collect();
                let foreign = row[0] != a.slots.company;
                if foreign && !portable {
                    return Err("Different company".into());
                }
                let attributes: Vec<(String, String)> = serde_json::from_str(&row[1])?;
                let mut fields: StringRecord = row.iter().skip(2).take(25).collect();
                if !portable {
                    for value in ["", "", "", "", "", "", "", "false"] {
                        fields.push_field(value);
                    }
                }
                let mut item: Item = fields.deserialize(None)?;
                if v3 {
                    if !row[28].is_empty() {
                        item.default_lead = Some(row[28].parse()?);
                    }
                } else {
                    item.default_lead = item.lead.take();
                }
                let mut warning = String::new();
                if portable && !item.supplier.is_empty() {
                    super::ensure_suppliers(&a.books)?;
                    let matches = a.books.prepare(
                        "SELECT id FROM suppliers WHERE company=? AND active AND lower(trim(name))=lower(trim(?))"
                    )?.query_map((&a.slots.company, &item.supplier), |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    item.supplier = if matches.len() == 1 { matches[0].clone() } else {
                        warning = " · Warning: supplier unknown, ambiguous or inactive; saved without supplier".into();
                        String::new()
                    };
                }
                let source_key = item.id.clone();
                if foreign {
                    item.id.clear();
                    item.opening = row[27].parse()?;
                    if a.books.table_exists(None, "catalog_imports")? {
                        use rusqlite::OptionalExtension;
                        item.id = a.books.query_row(
                            "SELECT item FROM catalog_imports WHERE company=? AND source=? AND source_item=?",
                            (&a.slots.company,&row[0],&source_key), |r| r.get(0)).optional()?.unwrap_or_default();
                    }
                }
                if item.id.is_empty() {
                    if item.barcode.trim().is_empty() && (!foreign || source_key.is_empty()) {
                        return Err("New rows need a unique barcode".into());
                    }
                    if !item.barcode.trim().is_empty() && a.books.table_exists(None, "stock_items")? {
                        use rusqlite::OptionalExtension;
                        let prior: Option<(String, String)> = a
                            .books
                            .query_row(
                                "SELECT id,name FROM stock_items WHERE company_id=? AND barcode=?",
                                (&a.slots.company, item.barcode.trim()),
                                |r| Ok((r.get(0)?, r.get(1)?)),
                            )
                            .optional()?;
                        if let Some((key, name)) = prior {
                            if name != item.name.trim() {
                                return Err("Barcode in use".into());
                            }
                            item.id = key;
                        }
                    }
                }
                // V1 had no metadata or archive flag. Omission must not reset either.
                if !portable && !item.id.is_empty() {
                    for filter in ["Active", "Archived"] {
                        if let Some(previous) = self
                            .catalog_page(id, "", filter, false, 0, Some(&item.id))?
                            .pop()
                        {
                            item.lead = previous.lead;
                            item.unit = previous.unit;
                            item.description = previous.description;
                            item.category = previous.category;
                            item.archived = previous.archived;
                            break;
                        }
                    }
                }
                let values: Vec<_> = attributes
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                self.save_catalog_item(id, &item, &values,
                    (foreign && !source_key.is_empty()).then_some((&row[0], source_key.as_str())))?;
                Ok(format!("{}{warning}", item.name))
            };
            report.push(match save() {
                Ok(name) => format!("Row {} · Saved {name}", n + 2),
                Err(e) => format!("Row {} · {e}", n + 2),
            });
        }
        Ok(report)
    }

    pub fn labels(
        &self,
        id: u64,
        keys: &[String],
        save: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<()> {
        let a = self.authorize(id, Operation::Inventory)?;
        if keys.is_empty() {
            return Err("Select items".into());
        }
        let tx = a.books.unchecked_transaction()?;
        let mut html = String::from(
            "<!doctype html><meta charset=utf-8><title>Shoppi labels</title><style>article{text-align:center;break-inside:avoid;margin:5mm;font:14pt sans-serif}svg{display:block;margin:auto}</style><body onload='window.print()'>",
        );
        for key in keys {
            let args = (&a.slots.company, key);
            tx.execute("UPDATE stock_items SET barcode=upper(substr(id,1,14)) WHERE company_id=? AND id=? AND barcode='' AND NOT archived",args)?;
            let (name, code): (String, String) = tx.query_row(
                "SELECT name,barcode FROM stock_items WHERE company_id=? AND id=? AND NOT archived",
                args,
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if !code.bytes().all(|c| (32..=126).contains(&c)) {
                return Err("Use printable ASCII codes".into());
            }
            let bars = barcoders::sym::code128::Code128::new(format!("Ɓ{code}"))
                .map_err(|_| "Invalid barcode")?
                .encode();
            let escape = |s: &str| {
                s.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            };
            let width = bars.len() + 24;
            html.push_str(&format!("<article>{}<svg xmlns='http://www.w3.org/2000/svg' width='{}mm' height='15mm' viewBox='0 0 {width} 60' preserveAspectRatio='none'>",escape(&name),width as f64*0.3));
            for (x, bar) in bars.iter().enumerate() {
                if *bar == 1 {
                    html.push_str(&format!("<rect x='{}' width='1' height='60'/>", x + 12))
                }
            }
            html.push_str(&format!("</svg>{}</article>", escape(&code)));
        }
        save(&html)?;
        tx.commit()?;
        Ok(())
    }
}
