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

impl Session {
    pub fn settings(&self, company: u64) -> Result<CompanySettings> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        if db.table_exists(None, "company_settings")? {
            return Ok(db.query_row(
                "SELECT name,gstin,state_code,invoice_prefix,phone,email,address,address_line2,
                        city,pincode,holder,bank,account,branch_ifsc,point,quantity,days,safety
                 FROM company_settings WHERE id=1", [], |row| {
                    Ok(CompanySettings {
                        name: row.get(0)?, gstin: row.get(1)?, state: row.get(2)?,
                        prefix: row.get(3)?, phone: row.get(4)?, email: row.get(5)?,
                        address: row.get(6)?, address_line2: row.get(7)?, city: row.get(8)?,
                        pincode: row.get(9)?, holder: row.get(10)?, bank: row.get(11)?,
                        account: row.get(12)?, branch_ifsc: row.get(13)?, point: row.get(14)?,
                        quantity: row.get(15)?, days: row.get(16)?, safety: row.get(17)?,
                    })
                },
            )?);
        }
        // Picker labels are public aliases, never a fallback for seller identity.
        let (name, gstin, state) = if db.table_exists(None, "onboarding")? {
            db.query_row("SELECT name,coalesce(gstin,''),state FROM onboarding WHERE id=1",
                [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        } else {
            Default::default()
        };
        Ok(CompanySettings {
            name, gstin, state, prefix: "INV".into(),
            phone: String::new(), email: String::new(), address: String::new(),
            address_line2: String::new(), city: String::new(), pincode: String::new(),
            holder: String::new(), bank: String::new(), account: String::new(),
            branch_ifsc: String::new(), point: 10, quantity: 25, days: 7, safety: 1.5,
        })
    }

    pub fn save_settings(&self, company: u64, shop: &CompanySettings) -> Result<()> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        let state = state_code(&shop.state)?;
        let gstin = shop.gstin.trim().to_ascii_uppercase();
        let prefix: String = shop.prefix.chars().filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase()).collect();
        let name = shop.name.trim();
        if name.is_empty() || name.chars().count() > 120 || prefix.len() > 6
            || shop.days == 0 || !shop.safety.is_finite() || shop.safety < 1.0
        {
            return Err("invalid company settings".into());
        }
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
            params![name, gstin, state, if prefix.is_empty() { "INV" } else { &prefix },
                shop.phone.trim(), shop.email.trim(), shop.address.trim(), shop.address_line2.trim(),
                shop.city.trim(), shop.pincode.trim(), shop.holder.trim(), shop.bank.trim(),
                shop.account.trim(), shop.branch_ifsc.trim(), shop.point, shop.quantity,
                shop.days, shop.safety],
        )?;
        tx.commit()?;
        Ok(())
    }
}
