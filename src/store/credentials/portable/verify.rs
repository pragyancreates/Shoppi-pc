use super::*;
use rusqlite::types::Value as Cell;

fn cell(value: &Value) -> Result<Cell> {
    Ok(match value {
        Value::Null => Cell::Null,
        Value::String(s) => Cell::Text(s.clone()),
        _ if value["i"].is_string() => Cell::Integer(value["i"].as_str().ok_or(DENIED)?.parse()?),
        _ if value["f"].is_string() => Cell::Real(f64::from_bits(u64::from_str_radix(
            value["f"].as_str().ok_or(DENIED)?, 16,
        )?)),
        _ => Cell::Blob(STANDARD.decode(value["b"].as_str().ok_or(DENIED)?)?),
    })
}

impl Snapshot {
    // Rebuild on the trusted host using only our own schema, never uploaded SQL.
    pub fn verify_staging(&self) -> Result<Value> {
        let m = &self.manifest;
        let source = m["source"].as_str().ok_or(DENIED)?;
        if m["version"] != 1 || m["bytes"] != self.payload.len()
            || m["parts"].as_array().ok_or(DENIED)?.len() != self.count()
            || source.parse::<u64>()?.to_string() != source {
            return Err(DENIED.into());
        }
        for (n, bytes) in self.payload.chunks(CHUNK).enumerate() {
            if m["parts"][n] != format!("{:x}", Sha256::digest(bytes)) {
                return Err("Changed batch".into());
            }
        }
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=OFF; BEGIN;")?;
        db.execute_batch(crate::store::BASE)?;
        let mut insert = None;
        for line in std::str::from_utf8(&self.payload)?.lines() {
            let row: Value = serde_json::from_str(line)?;
            if let Some(fields) = row.as_array() {
                let values = fields.iter().map(cell).collect::<Result<Vec<_>>>()?;
                let stmt: &mut rusqlite::Statement<'_> = insert.as_mut().ok_or(DENIED)?;
                stmt.execute(rusqlite::params_from_iter(values))?;
                continue;
            }
            let name = row["table"].as_str().ok_or(DENIED)?;
            match name {
                "adjustments" if row["fields"] == json!(backup::LEGACY_MOVEMENTS) => {
                    db.execute_batch(backup::LEGACY_DDL)?
                }
                "invoices" | "invoice_items" => (),
                "sales" | "stock_issues" => db.execute_batch(sales::SCHEMA)?,
                _ => db.execute_batch(backup::known_table(name).ok_or(DENIED)?)?,
            }
            let width = db.prepare(&format!("SELECT * FROM {name} LIMIT 0"))?.column_count();
            let marks = vec!["?"; width].join(",");
            insert = Some(db.prepare(&format!("INSERT INTO {name} VALUES({marks})"))?);
        }
        drop(insert);
        let (matches, counts) = compare_records(&db, source, &self.payload)?;
        if !matches || counts != m["counts"] {
            return Err("Record fields, order or counts changed".into());
        }
        if !db.table_exists(None, "sales")? {
            db.execute_batch(sales::SCHEMA)?;
        }
        backup::reconcile(&db)?;
        // Install empty optional relations only after comparing the full stream.
        if db.table_exists(None, "posted_invoices")? {
            for name in ["receipt_allocations", "opening_debts", "receipt_reversals",
                         "buyer_profiles", "deliveries", "purchase_versions", "invoice_links",
                         "billed_serials", "deleted_invoices", "receipt_vouchers",
                         "customer_receipts", "tally_batches", "tally_sources"] {
                db.execute_batch(backup::known_table(name).ok_or(DENIED)?)?;
            }
            super::super::inventory::checkout::verify_documents(&db)?;
            let mut checks = db.prepare(include_str!("discrepancies.sql"))?;
            if let Some(row) = checks.query([])?.next()? {
                return Err(row.get::<_,String>(0)?.into());
            }
        }
        let mut query = db.prepare("SELECT id,number,grand_total,collected,buyer FROM invoices
            JOIN sales ON invoice_id=id ORDER BY number")?;
        let sales = query.query_map([], |r| Ok(json!({
            "id":r.get::<_,String>(0)?, "number":r.get::<_,i64>(1)?,
            "total":r.get::<_,i64>(2)?, "paid":r.get::<_,i64>(3)?, "buyer":r.get::<_,String>(4)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"counts":counts,"invoices":sales}))
    }
}
