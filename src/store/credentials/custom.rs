use super::{Operation, Result, Session, registry::PRESETS, uuid};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

pub(super) fn has_preset_column(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('stock_items')
        WHERE name='preset_key')",
        [],
        |r| r.get(0),
    )?)
}

pub(super) fn rows(db: &Connection) -> Result<Vec<(String, String, bool)>> {
    if !db.table_exists(None, "custom_presets")? {
        return Ok(Vec::new());
    }
    Ok(db
        .prepare("SELECT key,label,enabled FROM custom_presets ORDER BY rowid")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn list(input: &str) -> impl Iterator<Item = &str> {
    input
        .split(',')
        .map(str::trim)
        .filter(move |_| !input.trim().is_empty())
}

fn valid(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 60 && !value.contains([',', '\n', '\r'])
}

impl Session {
    pub fn enabled_custom(&self, company: u64) -> Result<Vec<(String, String)>> {
        let db = &self.authorize(company, Operation::Inventory)?.books;
        Ok(rows(db)?
            .into_iter()
            .filter(|r| r.2)
            .map(|(key, name, _)| (key, name))
            .collect())
    }

    pub fn spec_fields(
        &self,
        company: u64,
        item: &str,
        key: &str,
    ) -> Result<Vec<(String, bool, String)>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        let (required, optional): (String, String) = db.query_row(
            "SELECT required,optional FROM custom_presets WHERE key=? AND enabled=1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut query = db.prepare(
            "SELECT value FROM item_specs WHERE company=? AND item=? AND key=? AND field=?",
        )?;
        let mut fields = Vec::new();
        for (names, mandatory) in [(&required, true), (&optional, false)] {
            for field in list(names) {
                let value = query
                    .query_row((&active.slots.company, item, key, field), |r| r.get(0))
                    .optional()?
                    .unwrap_or_default();
                fields.push((field.to_owned(), mandatory, value));
            }
        }
        Ok(fields)
    }

    pub fn custom_definition(&self, company: u64, key: &str) -> Result<[String; 4]> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        Ok(db.query_row(
            "SELECT label,aliases,required,optional FROM custom_presets WHERE key=?",
            [key],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )?)
    }

    pub fn save_custom(
        &self,
        company: u64,
        existing: Option<&str>,
        label: &str,
        aliases: &str,
        required: &str,
        optional: &str,
    ) -> Result<String> {
        self.write_custom(
            company,
            existing,
            [label, aliases, required, optional],
            None,
        )
    }

    fn write_custom(
        &self,
        company: u64,
        existing: Option<&str>,
        [label, aliases, required, optional]: [&str; 4],
        template: Option<&Template>,
    ) -> Result<String> {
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
                if tx.execute(
                    "UPDATE custom_presets SET label=?,aliases=?,required=?,optional=? WHERE key=?",
                    (label, aliases, required, optional, key),
                )? != 1
                {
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
            tx.execute(
                "INSERT INTO custom_names(name,key) VALUES(?,?)",
                (name.to_lowercase(), &key),
            )?;
        }
        if let Some(template) = template {
            tx.execute_batch(
                super::backup::known_table("custom_template_options")
                    .ok_or("Missing template schema")?,
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO custom_template_options(key,definition) VALUES (?,?)",
                (&key, serde_json::to_string(template)?),
            )?;
        } else if load_template(&tx, &key)?.is_some() {
            return Err("Use the typed template editor for this preset".into());
        }
        tx.commit()?;
        Ok(key)
    }

    pub fn save_specs(
        &self,
        company: u64,
        item: &str,
        key: &str,
        values: &[(&str, &str)],
    ) -> Result<()> {
        let active = self.authorize(company, Operation::Inventory)?;
        let tx = active.books.unchecked_transaction()?;
        // The earlier lookup fixture has only the six legacy stock columns.
        if tx.table_exists(None, "opening_movements")?
            && tx.execute(
                "UPDATE stock_items SET category='' WHERE company_id=? AND id=? AND NOT archived",
                (&active.slots.company, item),
            )? != 1
        {
            return Err("Unknown or archived item".into());
        }
        write_specs(&tx, &active.slots.company, item, key, values)?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn write_specs(
    tx: &Connection,
    owner: &str,
    item: &str,
    key: &str,
    values: &[(&str, &str)],
) -> Result<()> {
    let (required, optional): (String, String) = tx.query_row(
        "SELECT required,optional FROM custom_presets WHERE key=? AND enabled=1",
        [key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if let Some(t) = load_template(tx, key)? {
        for &(name, value) in values {
            if !value.trim().is_empty()
                && !t
                    .fields
                    .iter()
                    .any(|f| f.key == name && f.accepts(value.trim()))
            {
                return Err("Invalid attribute value".into());
            }
        }
    }
    let mut seen = HashSet::new();
    for &(field, _) in values {
        if !seen.insert(field) || !list(&required).chain(list(&optional)).any(|f| f == field) {
            return Err("Unknown or duplicate specification".into());
        }
    }
    if list(&required).any(|f| !values.iter().any(|&(k, v)| k == f && !v.trim().is_empty())) {
        return Err("Complete all required specifications".into());
    }
    if tx.execute(
        "UPDATE stock_items SET preset_key=? WHERE company_id=? AND id=?",
        (key, owner, item),
    )? != 1
    {
        return Err("Unknown item".into());
    }
    for &(field, value) in values {
        tx.execute(
            "INSERT INTO item_specs(company,item,key,field,value) VALUES(?,?,?,?,?)
                ON CONFLICT(company,item,key,field) DO UPDATE SET value=excluded.value",
            params![owner, item, key, field, value.trim()],
        )?;
    }
    Ok(())
}

pub(super) fn history(
    db: &Connection,
    company: &str,
    item: &str,
    key: &str,
) -> Result<Option<String>> {
    let label: Option<String> = db
        .query_row("SELECT label FROM custom_presets WHERE key=?", [key], |r| {
            r.get(0)
        })
        .optional()?;
    let mut parts = vec![label.unwrap_or_else(|| key.to_owned())];
    let mut query = db.prepare(
        "SELECT field || ': ' || value FROM item_specs
        WHERE company=? AND item=? AND key=? AND value<>'' ORDER BY rowid",
    )?;
    for part in query.query_map((company, item, key), |r| r.get::<_, String>(0))? {
        parts.push(part?);
    }
    Ok(Some(parts.join(" · ")))
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Attribute {
    pub label: String,
    pub key: String,
    pub kind: usize,
    pub detail: String,
}

impl Attribute {
    pub fn accepts(&self, value: &str) -> bool {
        match self.kind {
            0 => true,
            1 => value.parse::<f64>().is_ok_and(f64::is_finite),
            2 => list(&self.detail).any(|v| v == value),
            3 => matches!(value.to_ascii_lowercase().as_str(), "yes" | "no"),
            _ => false,
        }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Template {
    pub category: String,
    pub hsn: String,
    pub gst: String,
    pub unit: String,
    pub track: bool,
    pub model: bool,
    pub fields: Vec<Attribute>,
    pub terms: String,
    #[serde(default)]
    pub base: String,
}

pub fn normalize(key: &str) -> String {
    key.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_ascii_lowercase()
        .chars()
        .take(40)
        .collect()
}

impl Template {
    pub fn system(key: &str) -> Option<&'static Self> {
        // Defaults, search terms and clone fields from the seven web preset registries.
        static ALL: std::sync::LazyLock<std::collections::HashMap<String, Template>> =
            std::sync::LazyLock::new(|| {
                serde_json::from_str(include_str!("preset_templates.json"))
                    .expect("built-in template definitions")
            });
        ALL.get(key)
    }
    pub fn validate(&self, label: &str) -> std::result::Result<(), (&'static str, String)> {
        if !valid(label.trim()) {
            return Err((
                "Enter a label of 1–60 characters without commas.",
                "template-label".into(),
            ));
        }
        if self.category.is_empty() {
            return Err(("Category is required", "template-category".into()));
        }
        if !self
            .gst
            .parse::<f64>()
            .is_ok_and(|v| (0.0..=28.0).contains(&v))
        {
            return Err(("GST must be between 0 and 28", "template-gst".into()));
        }
        if self.unit.trim().is_empty() {
            return Err(("Default unit is required", "template-unit".into()));
        }
        if !(1..=12).contains(&self.fields.len()) {
            return Err(("Add between 1 and 12 fields", "add-field".into()));
        }
        let mut keys = HashSet::new();
        for (i, f) in self.fields.iter().enumerate() {
            if f.label.trim().is_empty() {
                return Err(("Field label is required", format!("field-label-{i}")));
            }
            if f.key.is_empty()
                || normalize(&f.key) != f.key
                || matches!(
                    f.key.as_str(),
                    "brand" | "model_no" | "modelno" | "name" | "sku"
                )
            {
                return Err(("Use a non-reserved field key", format!("field-key-{i}")));
            }
            if !keys.insert(&f.key) {
                return Err(("Field keys must be unique", format!("field-key-{i}")));
            }
            if f.kind > 3
                || f.kind == 2
                    && (!(2..=20).contains(&list(&f.detail).count())
                        || list(&f.detail).any(str::is_empty))
            {
                return Err(("Add 2–20 non-empty options", format!("field-detail-{i}")));
            }
        }
        Ok(())
    }
}

fn load_template(db: &Connection, key: &str) -> Result<Option<Template>> {
    if !db.table_exists(None, "custom_template_options")? {
        return Ok(None);
    }
    let row: Option<String> = db
        .query_row(
            "SELECT definition FROM custom_template_options WHERE key=?",
            [key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.map(|value| serde_json::from_str(&value)).transpose()?)
}

impl Session {
    pub fn template(&self, id: u64, key: &str) -> Result<Option<Template>> {
        load_template(&self.authorize(id, Operation::Inventory)?.books, key)
    }
    pub fn save_template(
        &self,
        id: u64,
        key: Option<&str>,
        label: &str,
        t: &Template,
    ) -> Result<String> {
        t.validate(label).map_err(|e| e.0)?;
        let db = &self.authorize(id, Operation::Settings)?.books;
        if !db
            .prepare("SELECT 1 FROM categories WHERE slug=?")?
            .exists([&t.category])?
            || db.table_exists(None, "disabled_classifications")?
                && db
                    .prepare("SELECT 1 FROM disabled_classifications WHERE key=?")?
                    .exists([format!("category:{}", t.category)])?
        {
            return Err("Unknown or disabled category".into());
        }
        let fields = t
            .fields
            .iter()
            .map(|f| f.key.as_str())
            .collect::<Vec<_>>()
            .join(",");
        self.write_custom(id, key, [label, "", "", &fields], Some(t))
    }
    pub fn preset_counts(&self, id: u64) -> Result<std::collections::HashMap<String, i64>> {
        let a = self.authorize(id, Operation::Settings)?;
        if !has_preset_column(&a.books)? {
            return Ok(Default::default());
        }
        Ok(a.books.prepare("SELECT preset_key,count(*) FROM stock_items WHERE company_id=? AND preset_key IS NOT NULL GROUP BY preset_key")?
            .query_map([&a.slots.company],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn typed_presets_keep_category_and_field_constraints_after_unlock() -> Result<()> {
    use super::Store;
    let root = std::env::temp_dir().join(format!("typed-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    session.change_category(id, None, Some("Panels"))?;
    assert!(session.change_category(id, None, Some("panels")).is_err());
    let slug = session
        .company_categories(id)?
        .into_iter()
        .find(|r| r.1 == "Panels")
        .unwrap()
        .0;
    session.change_category(id, Some(&slug), Some("Solar panels"))?;
    let mut template = Template {
        category: slug.clone(),
        gst: "12".into(),
        unit: "pcs".into(),
        fields: vec![Attribute {
            label: "Cell type".into(),
            key: normalize("Cell type"),
            kind: 2,
            detail: "Mono".into(),
        }],
        ..Default::default()
    };
    assert!(
        session
            .save_template(id, None, "Solar kit", &template)
            .is_err()
    );
    template.fields[0].detail = "Mono, Poly".into();
    assert!(
        session
            .save_template(id + 1, None, "Solar kit", &template)
            .is_err()
    );
    let key = session.save_template(id, None, "Solar kit", &template)?;
    assert!(session.change_category(id, Some(&slug), None).is_err());
    assert!(
        session
            .save_custom(id, Some(&key), "Legacy", "", "", "")
            .is_err()
    );

    drop(session);
    let session = store.unlock(owner)?;
    assert!(session.template(id + 1, &key).is_err());
    let saved = session.template(id, &key)?.unwrap();
    assert_eq!(saved.category, slug);
    assert_eq!(saved.fields[0].key, "cell_type");
    assert!(saved.fields[0].accepts("Poly"));
    assert!(!saved.fields[0].accepts("Other"));
    assert_eq!(session.custom_definition(id, &key)?[0], "Solar kit");

    drop(session);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
