use super::{Operation, Result, Session, onboarding::state_code, params};

#[derive(Debug, PartialEq)]
pub struct CompanySettings {
    pub name: String,
    pub gstin: String,
    pub state: String,
    pub prefix: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub address_line2: String,
    pub city: String,
    pub pincode: String,
    pub holder: String,
    pub bank: String,
    pub account: String,
    pub branch_ifsc: String,
    pub point: u32,
    pub quantity: u32,
    pub days: u32,
    pub safety: f64,
}

impl CompanySettings {
    pub fn validate(&self) -> std::result::Result<(), (&'static str, &'static str)> {
        if !(1..=120).contains(&self.name.trim().chars().count()) {
            return Err(("Store name", "Enter a store name (1–120 characters)."));
        }
        let gst = self.gstin.trim().to_ascii_uppercase();
        if !gst.is_empty()
            && (gst.len() != 15
                || !gst.bytes().enumerate().all(|(i, c)| match i {
                    0..=1 | 7..=10 => c.is_ascii_digit(),
                    2..=6 | 11 => c.is_ascii_uppercase(),
                    12 => c.is_ascii_alphanumeric() && c != b'0',
                    13 => c == b'Z',
                    _ => c.is_ascii_alphanumeric(),
                }))
        {
            return Err(("GSTIN", "Enter a 15-character GSTIN or leave it blank."));
        }
        if state_code(&self.state).is_err() {
            return Err(("State or GST code", "Enter a state name or GST state code."));
        }
        if self
            .prefix
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .count()
            > 6
        {
            return Err((
                "Invoice prefix",
                "Use up to six letters or digits for the invoice prefix.",
            ));
        }
        let phone = self.phone.trim();
        if !phone.is_empty()
            && (!(6..=20).contains(&phone.len())
                || !phone
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b"+()- ".contains(&b)))
        {
            return Err(("Phone", "Enter a valid phone number or leave it blank."));
        }
        let email = self.email.trim();
        if !email.is_empty()
            && (email.contains(char::is_whitespace)
                || !email.split_once('@').is_some_and(|(user, host)| {
                    !user.is_empty()
                        && !host.contains('@')
                        && host
                            .rsplit_once('.')
                            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
                }))
        {
            return Err(("Email", "Enter a valid email address or leave it blank."));
        }
        let pin = self.pincode.trim();
        if !pin.is_empty() && (pin.len() != 6 || !pin.bytes().all(|b| b.is_ascii_digit())) {
            return Err(("Pincode", "Enter a six-digit pincode or leave it blank."));
        }
        if self.days == 0 {
            return Err(("Lead time (days)", "Enter at least one day."));
        }
        if !self.safety.is_finite() || self.safety < 1.0 {
            return Err(("Safety multiplier", "Enter a multiplier of at least 1."));
        }
        Ok(())
    }
}

impl Session {
    pub fn settings(&self, company: u64) -> Result<CompanySettings> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        if db.table_exists(None, "company_settings")? {
            return Ok(db.query_row(
                "SELECT name,gstin,state_code,invoice_prefix,phone,email,address,address_line2,
                        city,pincode,holder,bank,account,branch_ifsc,point,quantity,days,safety
                 FROM company_settings WHERE id=1",
                [],
                |row| {
                    Ok(CompanySettings {
                        name: row.get(0)?,
                        gstin: row.get(1)?,
                        state: row.get(2)?,
                        prefix: row.get(3)?,
                        phone: row.get(4)?,
                        email: row.get(5)?,
                        address: row.get(6)?,
                        address_line2: row.get(7)?,
                        city: row.get(8)?,
                        pincode: row.get(9)?,
                        holder: row.get(10)?,
                        bank: row.get(11)?,
                        account: row.get(12)?,
                        branch_ifsc: row.get(13)?,
                        point: row.get(14)?,
                        quantity: row.get(15)?,
                        days: row.get(16)?,
                        safety: row.get(17)?,
                    })
                },
            )?);
        }
        // Picker labels are public aliases, never a fallback for seller identity.
        let (name, gstin, state) = if db.table_exists(None, "onboarding")? {
            db.query_row(
                "SELECT name,coalesce(gstin,''),state FROM onboarding WHERE id=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?
        } else {
            Default::default()
        };
        Ok(CompanySettings {
            name,
            gstin,
            state,
            prefix: "INV".into(),
            phone: String::new(),
            email: String::new(),
            address: String::new(),
            address_line2: String::new(),
            city: String::new(),
            pincode: String::new(),
            holder: String::new(),
            bank: String::new(),
            account: String::new(),
            branch_ifsc: String::new(),
            point: 10,
            quantity: 25,
            days: 7,
            safety: 1.5,
        })
    }

    pub fn save_settings(&self, company: u64, shop: &CompanySettings) -> Result<()> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        shop.validate().map_err(|(_, message)| message)?;
        let state = state_code(&shop.state)?;
        let gstin = shop.gstin.trim().to_ascii_uppercase();
        let prefix: String = shop
            .prefix
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let name = shop.name.trim();
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS company_settings(
                id INTEGER PRIMARY KEY CHECK(id=1), name TEXT NOT NULL, gstin TEXT NOT NULL,
                state_code TEXT NOT NULL, invoice_prefix TEXT NOT NULL, phone TEXT NOT NULL,
                email TEXT NOT NULL, address TEXT NOT NULL, address_line2 TEXT NOT NULL,
                city TEXT NOT NULL, pincode TEXT NOT NULL, holder TEXT NOT NULL, bank TEXT NOT NULL,
                account TEXT NOT NULL, branch_ifsc TEXT NOT NULL, point INTEGER NOT NULL,
                quantity INTEGER NOT NULL, days INTEGER NOT NULL, safety REAL NOT NULL
             ) STRICT;",
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO company_settings
             (id,name,gstin,state_code,invoice_prefix,phone,email,address,address_line2,
              city,pincode,holder,bank,account,branch_ifsc,point,quantity,days,safety)
             VALUES (1,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                name,
                gstin,
                state,
                if prefix.is_empty() { "INV" } else { &prefix },
                shop.phone.trim(),
                shop.email.trim(),
                shop.address.trim(),
                shop.address_line2.trim(),
                shop.city.trim(),
                shop.pincode.trim(),
                shop.holder.trim(),
                shop.bank.trim(),
                shop.account.trim(),
                shop.branch_ifsc.trim(),
                shop.point,
                shop.quantity,
                shop.days,
                shop.safety
            ],
        )?;
        tx.commit()?;
        Ok(())
    }
}

impl CompanySettings {
    pub fn states() -> &'static [&'static str] {
        super::onboarding::STATES
    }
}

impl Session {
    pub fn book_counts(&self, company: u64) -> Result<[usize; 5]> {
        let a = self.authorize(company, Operation::Settings)?;
        let count = |table: &str, column: &str, extra: &str| -> Result<usize> {
            if !a.books.table_exists(None, table)? {
                return Ok(0);
            }
            Ok(a.books.query_row(
                &format!("SELECT count(*) FROM {table} WHERE {column}=? {extra}"),
                [&a.slots.company],
                |r| r.get(0),
            )?)
        };
        Ok([
            count("stock_items", "company_id", "AND NOT archived")?,
            count("buyer_profiles", "company", "")?,
            count("suppliers", "company", "AND active")?,
            count("posted_invoices", "company", "")?,
            self.daybook(company, ("", ""), "", "")?.rows.len(),
        ])
    }
}
