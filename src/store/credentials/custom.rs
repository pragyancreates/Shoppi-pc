use super::{Operation, Result, Session, registry::PRESETS, uuid};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

pub(super) fn has_preset_column(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('stock_items')
        WHERE name='preset_key')", [], |r| r.get(0))?)
}

pub(super) fn rows(db: &Connection) -> Result<Vec<(String, String, bool)>> {
    if !db.table_exists(None, "custom_presets")? { return Ok(Vec::new()); }
    Ok(db.prepare("SELECT key,label,enabled FROM custom_presets ORDER BY rowid")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn list(input: &str) -> impl Iterator<Item = &str> {
    input.split(',').map(str::trim).filter(move |_| !input.trim().is_empty())
}

fn valid(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 60 && !value.contains([',', '\n', '\r'])
}

impl Session {
    pub fn enabled_custom(&self, company: u64) -> Result<Vec<(String, String)>> {
        let db = &self.authorize(company, Operation::Inventory)?.books;
        Ok(rows(db)?.into_iter().filter(|r| r.2).map(|(key, name, _)| (key, name)).collect())
    }

    pub fn spec_fields(&self, company: u64, item: &str, key: &str) -> Result<Vec<(String, bool, String)>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        let (required, optional): (String, String) = db.query_row(
            "SELECT required,optional FROM custom_presets WHERE key=? AND enabled=1",
            [key], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut query = db.prepare("SELECT value FROM item_specs WHERE company=? AND item=? AND key=? AND field=?")?;
        let mut fields = Vec::new();
        for (names, mandatory) in [(&required, true), (&optional, false)] {
            for field in list(names) {
                let value = query.query_row((&active.slots.company, item, key, field), |r| r.get(0))
                    .optional()?.unwrap_or_default();
                fields.push((field.to_owned(), mandatory, value));
            }
        }
        Ok(fields)
    }

    pub fn custom_definition(&self, company: u64, key: &str) -> Result<[String; 4]> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        Ok(db.query_row("SELECT label,aliases,required,optional FROM custom_presets WHERE key=?",
            [key], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]))?)
    }

    pub fn save_custom(&self, company: u64, existing: Option<&str>, label: &str,
        aliases: &str, required: &str, optional: &str) -> Result<String> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        let label = label.trim();
        let mut fields = HashSet::new();
        for field in list(required).chain(list(optional)) {
            if !valid(field) || !fields.insert(field.to_lowercase()) {
                return Err("Invalid or duplicate field".into());
            }
        }
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS custom_presets(
                key TEXT PRIMARY KEY, label TEXT NOT NULL, aliases TEXT NOT NULL,
                required TEXT NOT NULL, optional TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1
             ) STRICT;
             CREATE TABLE IF NOT EXISTS custom_names(
                name TEXT PRIMARY KEY, key TEXT NOT NULL REFERENCES custom_presets(key)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS item_specs(
                company TEXT NOT NULL, item TEXT NOT NULL, key TEXT NOT NULL REFERENCES custom_presets(key),
                field TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(company,item,key,field)
             ) STRICT;")?;
        let key = match existing {
            Some(key) => {
                if tx.execute("UPDATE custom_presets SET label=?,aliases=?,required=?,optional=? WHERE key=?",
                    (label, aliases, required, optional, key))? != 1 {
                    return Err("Unknown custom preset".into());
                }
                tx.execute("DELETE FROM custom_names WHERE key=?", [key])?;
                key.to_owned()
            }
            None => {
                let key = format!("custom:{:032x}", u128::from_be_bytes(uuid()?));
                tx.execute("INSERT INTO custom_presets(key,label,aliases,required,optional) VALUES(?,?,?,?,?)",
                    (&key, label, aliases, required, optional))?;
                key
            }
        };
        for name in std::iter::once(label).chain(list(aliases)) {
            if !valid(name) || PRESETS.iter().any(|p| p.1.eq_ignore_ascii_case(name)) {
                return Err("Invalid or reserved name".into());
            }
            tx.execute("INSERT INTO custom_names(name,key) VALUES(?,?)", (name.to_lowercase(), &key))?;
        }
        tx.commit()?;
        Ok(key)
    }

    pub fn save_specs(&self, company: u64, item: &str, key: &str, values: &[(&str, &str)]) -> Result<()> {
        let active = self.authorize(company, Operation::Inventory)?;
        let tx = active.books.unchecked_transaction()?;
        // The earlier lookup fixture has only the six legacy stock columns.
        if tx.table_exists(None, "opening_movements")? && tx.execute(
            "UPDATE stock_items SET category='' WHERE company_id=? AND id=? AND NOT archived",
            (&active.slots.company, item),
        )? != 1 {
            return Err("Unknown or archived item".into());
        }
        write_specs(&tx, &active.slots.company, item, key, values)?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn write_specs(tx: &Connection, owner:&str, item:&str, key:&str, values:&[(&str,&str)]) -> Result<()> {
        let (required, optional): (String, String) = tx.query_row(
            "SELECT required,optional FROM custom_presets WHERE key=? AND enabled=1",
            [key], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut seen = HashSet::new();
        for &(field, _) in values {
            if !seen.insert(field) || !list(&required).chain(list(&optional)).any(|f| f == field) {
                return Err("Unknown or duplicate specification".into());
            }
        }
        if list(&required).any(|f| !values.iter().any(|&(k,v)| k == f && !v.trim().is_empty())) {
            return Err("Complete all required specifications".into());
        }
        if tx.execute("UPDATE stock_items SET preset_key=? WHERE company_id=? AND id=?",
            (key, owner, item))? != 1 {
            return Err("Unknown item".into());
        }
        for &(field, value) in values {
            tx.execute("INSERT INTO item_specs(company,item,key,field,value) VALUES(?,?,?,?,?)
                ON CONFLICT(company,item,key,field) DO UPDATE SET value=excluded.value",
                params![owner, item, key, field, value.trim()])?;
        }
        Ok(())
}

pub(super) fn history(db: &Connection, company: &str, item: &str, key: &str) -> Result<Option<String>> {
    let label: Option<String> = db.query_row("SELECT label FROM custom_presets WHERE key=?",
        [key], |r| r.get(0)).optional()?;
    let mut parts = vec![label.unwrap_or_else(|| key.to_owned())];
    let mut query = db.prepare("SELECT field || ': ' || value FROM item_specs
        WHERE company=? AND item=? AND key=? AND value<>'' ORDER BY rowid")?;
    for part in query.query_map((company, item, key), |r| r.get::<_, String>(0))? {
        parts.push(part?);
    }
    Ok(Some(parts.join(" · ")))
}
