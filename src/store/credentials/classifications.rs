use super::{Operation, Result, Session, onboarding, registry::{CATEGORIES, GROUPS, PRESETS}};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Catalog {
    names: HashMap<String, String>,
    presets: HashSet<String>,
    disabled: HashSet<String>,
}

impl Catalog {
    fn read(db: &Connection) -> Result<Self> {
        let mut state = Self::default();
        if db.table_exists(None, "categories")? {
            state.names = db.prepare("SELECT slug,name FROM categories")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        }
        if db.table_exists(None, "company_presets")? {
            state.presets = db.prepare("SELECT preset_key FROM company_presets")?
                .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
        if db.table_exists(None, "disabled_classifications")? {
            state.disabled = db.prepare("SELECT key FROM disabled_classifications")?
                .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(state)
    }

    fn category(&self, slug: &str) -> bool {
        self.names.contains_key(slug) && !self.disabled.contains(&format!("category:{slug}"))
    }

    fn enabled(&self, key: &str, slug: &str) -> bool {
        self.category(slug) && self.presets.contains(key)
            && !self.disabled.contains(&format!("preset:{key}"))
    }
}

impl Session {
    pub fn item_presets(&self, company:u64) -> Result<Vec<(String,String)>> {
        let db = &self.authorize(company,Operation::Inventory)?.books;
        let state = Catalog::read(db)?;
        let mut choices:Vec<_> = PRESETS.iter().filter(|p| state.enabled(p.0,p.2))
            .map(|p| (p.0.to_owned(),p.1.to_owned())).collect();
        choices.extend(self.enabled_custom(company)?);
        Ok(choices)
    }

    pub fn available_presets(&self, company: u64) -> Result<Vec<String>> {
        let db = &self.authorize(company, Operation::Inventory)?.books;
        let state = Catalog::read(db)?;
        let mut names: Vec<_> = PRESETS.iter().filter(|p| state.enabled(p.0, p.2))
            .map(|p| p.1.to_owned()).collect();
        for (_, name, enabled) in super::custom::rows(db)? {
            if enabled { names.push(name); }
        }
        Ok(names)
    }

    pub fn classifications(&self, company: u64) -> Result<Vec<(String, String, bool)>> {
        let state = Catalog::read(&self.authorize(company, Operation::Settings)?.books)?;
        let mut rows = Vec::new();
        for &(group, name) in GROUPS {
            let members = PRESETS.iter().filter(|p| p.3 == group);
            let total = members.clone().count();
            let count = members.filter(|p| state.enabled(p.0, p.2)).count();
            rows.push((format!("group:{group}"), format!("{name} ({count}/{total})"), count == total));
        }
        for &(slug, name) in CATEGORIES {
            let label = state.names.get(slug).map_or(name, String::as_str);
            rows.push((format!("category:{slug}"), label.to_owned(), state.category(slug)));
        }
        for &(key, label, slug, _) in PRESETS {
            rows.push((format!("preset:{key}"), label.to_owned(), state.enabled(key, slug)));
        }
        rows.extend(super::custom::rows(&self.authorize(company, Operation::Settings)?.books)?);
        Ok(rows)
    }

    pub fn set_classification(&self, company: u64, target: &str, enabled: bool) -> Result<()> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        let tx = db.unchecked_transaction()?;
        onboarding::ensure_catalog(&tx)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS disabled_classifications(key TEXT PRIMARY KEY) STRICT;")?;
        let toggle = |key: &str| -> Result<()> {
            tx.execute(if enabled {
                "DELETE FROM disabled_classifications WHERE key=?"
            } else {
                "INSERT OR IGNORE INTO disabled_classifications VALUES(?)"
            }, [key])?;
            Ok(())
        };
        let category = |slug: &str| -> Result<()> {
            let &(_, name) = CATEGORIES.iter().find(|c| c.0 == slug).ok_or("Unknown category")?;
            tx.execute("INSERT OR IGNORE INTO categories(slug,name) VALUES(?,?)", [slug, name])?;
            toggle(&format!("category:{slug}"))
        };
        if target.starts_with("custom:") {
            if tx.execute("UPDATE custom_presets SET enabled=? WHERE key=?", (enabled, target))? != 1 {
                return Err("Unknown custom preset".into());
            }
        } else if let Some(slug) = target.strip_prefix("category:") {
            category(slug)?;
        } else {
            let mut matched = false;
            for &(key, _, slug, group) in PRESETS {
                if target.strip_prefix("group:") != Some(group)
                    && target.strip_prefix("preset:") != Some(key) { continue; }
                matched = true;
                if enabled {
                    category(slug)?;
                    tx.execute("INSERT OR IGNORE INTO company_presets(preset_key,category_slug) VALUES(?,?)",
                        [key, slug])?;
                }
                toggle(&format!("preset:{key}"))?;
            }
            if !matched { return Err("Unknown classification".into()); }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn item_classification(&self, company: u64, item: &str) -> Result<Option<String>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !super::custom::has_preset_column(db)? {
            return Ok(None);
        }
        let key: Option<String> = db.query_row(
            "SELECT preset_key FROM stock_items WHERE company_id=? AND id=? AND preset_key IS NOT NULL",
            [active.slots.company.as_str(), item], |r| r.get(0)).optional()?;
        let Some(key) = key else { return Ok(None) };
        if key.starts_with("custom:") && db.table_exists(None, "custom_presets")? {
            return super::custom::history(db, &active.slots.company, item, &key);
        }
        let Some(&(_, label, slug, _)) = PRESETS.iter().find(|p| p.0 == key) else {
            return Ok(Some(key));
        };
        let state = Catalog::read(db)?;
        let name = state.names.get(slug).map(String::as_str)
            .or_else(|| CATEGORIES.iter().find(|c| c.0 == slug).map(|c| c.1)).unwrap_or(slug);
        Ok(Some(format!("{name} · {label}")))
    }
}
