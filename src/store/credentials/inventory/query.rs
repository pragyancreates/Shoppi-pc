use super::{Operation, Result, Session};

/// Only the command palette interprets conversational filters. Barcode, billing
/// and directory searches must keep their literal matching rules.
#[derive(Default)]
pub struct PaletteQuery {
    status: &'static str,
    supplier: String,
    category: String,
    terms: Vec<String>,
}

fn extract(words: &mut Vec<String>, phrase: &str) -> bool {
    let n = phrase.split_whitespace().count();
    if let Some(i) = words
        .windows(n)
        .position(|w| w.iter().map(String::as_str).eq(phrase.split_whitespace()))
    {
        words.drain(i..i + n);
        true
    } else {
        false
    }
}

fn facet(words: &mut Vec<String>, start: &str, stop: &[&str]) -> String {
    let Some(i) = words.iter().position(|s| s == start) else {
        return String::new();
    };
    let n = words[i + 1..]
        .iter()
        .take_while(|s| {
            !stop.contains(&s.as_str()) && s.chars().all(|c| c.is_ascii_alphabetic() || c == '&')
        })
        .count();
    if n == 0 {
        return String::new();
    }
    words.drain(i + 1..i + 1 + n).collect::<Vec<_>>().join(" ")
}

impl PaletteQuery {
    pub fn parse(text: &str) -> Option<Self> {
        const VERBS: &[&str] = &[
            "show", "find", "what", "which", "list", "give", "get", "where",
        ];
        let mut words: Vec<_> = text.split_whitespace().map(|w| w.to_lowercase()).collect();
        if text.trim_start().starts_with('/')
            || (words.len() <= 3 && !words.iter().any(|s| VERBS.contains(&s.as_str())))
        {
            return None;
        }
        let mut q = Self::default();
        for (status, phrases) in [
            (
                "low_stock",
                &["running low", "low stock", "below reorder"][..],
            ),
            (
                "out_of_stock",
                &["out of stock", "zero stock", "no stock", "stockout"][..],
            ),
            ("active", &["active", "in stock", "available"][..]),
            ("discontinued", &["discontinued", "archived"][..]),
        ] {
            if phrases.iter().any(|v| extract(&mut words, v)) {
                q.status = status;
                break;
            }
        }
        // As on the website, time and movement phrases are consumed but
        // the palette lists products, not individual transactions.
        for phrases in [
            &["received", "shipped", "adjusted"][..],
            &[
                "last 7 days",
                "last week",
                "last 30 days",
                "last month",
                "last 90 days",
                "last quarter",
                "last 3 months",
                "today",
                "yesterday",
            ][..],
        ] {
            for phrase in phrases {
                if extract(&mut words, phrase) {
                    break;
                }
            }
        }
        q.supplier = facet(
            &mut words,
            "from",
            &["received", "shipped", "last", "in", "that"],
        );
        q.category = facet(
            &mut words,
            "in",
            &["from", "received", "shipped", "last", "that"],
        );
        q.terms = words
            .into_iter()
            .map(|mut s| {
                s.retain(|c| c.is_ascii_alphanumeric() || c == '-');
                s
            })
            .filter(|s| {
                s.len() > 1
                    && !VERBS.contains(&s.as_str())
                    && !matches!(
                        s.as_str(),
                        "me" | "is"
                            | "are"
                            | "the"
                            | "an"
                            | "of"
                            | "in"
                            | "from"
                            | "that"
                            | "items"
                            | "products"
                            | "things"
                            | "stuff"
                            | "all"
                            | "my"
                            | "have"
                            | "has"
                            | "been"
                            | "with"
                            | "for"
                            | "to"
                            | "and"
                            | "or"
                    )
            })
            .collect();
        Some(q)
    }

    pub fn badges(&self, empty: bool) -> Vec<String> {
        [
            ("status", self.status),
            ("category", self.category.as_str()),
            ("supplier", self.supplier.as_str()),
            ("terms", &self.terms.join(", ")),
        ]
        .into_iter()
        .take(if empty { 2 } else { 4 })
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}: {v}"))
        .collect()
    }
}

impl Session {
    #[cfg(any(feature = "rune", test))]
    pub fn palette_items(&self, company: u64, input: &str) -> Result<Vec<(String, String)>> {
        let Some(query) = PaletteQuery::parse(input) else {
            return self.search_items(company, input);
        };
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        if !db.table_exists(None, "opening_movements")? {
            return self.search_items(company, input);
        }
        let choices = |facet, term: &str| -> Result<Vec<String>> {
            if term.is_empty() {
                return Ok(vec![]);
            }
            Ok(self
                .catalog_choices(company, facet)?
                .into_iter()
                .filter(|(_, name)| name.to_lowercase().contains(term))
                .map(|(id, _)| id)
                .collect())
        };
        let categories = choices(0, &query.category)?;
        let suppliers = choices(2, &query.supplier)?;
        let point = if db.table_exists(None, "company_settings")? {
            db.query_row("SELECT point FROM company_settings WHERE id=1", [], |r| {
                r.get::<_, i64>(0)
            })?
        } else {
            10
        };
        let mut statement = db.prepare(
            "SELECT i.id,i.name||' · '||i.sku||' · '||i.kind FROM stock_items i
            LEFT JOIN balances b ON b.company=i.company_id AND b.item=i.id
            LEFT JOIN plans p ON p.company=i.company_id AND p.item=i.id
            WHERE i.company_id=?1 AND NOT i.archived
            AND CASE ?2
                WHEN 'low_stock' THEN coalesce(b.units,i.opening) BETWEEN 1 AND coalesce(p.point,?3)
                WHEN 'out_of_stock' THEN coalesce(b.units,i.opening)<=0
                WHEN 'active' THEN coalesce(b.units,i.opening)>0
                ELSE 1 END
            AND (?4='[]' OR i.category IN (SELECT value FROM json_each(?4)))
            AND (?5='[]' OR i.supplier IN (SELECT value FROM json_each(?5)))
            AND NOT EXISTS(SELECT 1 FROM json_each(?6) t WHERE
                instr(lower(i.name),t.value)=0 AND instr(lower(i.sku),t.value)=0)
            ORDER BY i.name COLLATE NOCASE,i.id LIMIT 10",
        )?;
        let params = (
            &active.slots.company,
            query.status,
            point,
            serde_json::to_string(&categories)?,
            serde_json::to_string(&suppliers)?,
            serde_json::to_string(&query.terms)?,
        );
        Ok(statement
            .query_map(params, |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
}

#[test]
fn command_filters_keep_literal_short_queries_and_scope_terms() {
    assert!(PaletteQuery::parse("AV-00001").is_none());
    assert!(PaletteQuery::parse("low stock").is_none());
    let q =
        PaletteQuery::parse("Show me low stock tea in Grocery from North Mill received last week")
            .unwrap();
    assert_eq!(
        q.badges(false),
        [
            "status: low_stock",
            "category: grocery",
            "supplier: north mill",
            "terms: tea"
        ]
    );
    assert_eq!(q.badges(true), ["status: low_stock", "category: grocery"]);
}
