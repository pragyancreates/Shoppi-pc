use super::{DENIED, Login, Operation, Result, Session};

// Preserve the original owner column and authenticated tags for existing books.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Access {
    Inventor = 0,
    Owner = 1,
    Admin = 2,
}

#[derive(Clone, Copy, Debug)]
pub enum Role {
    Inventor,
    Admin,
}

pub enum StaffChange<'a> {
    Create(Login<'a>, Role),
    Edit(&'a str, Login<'a>, Role),
    Disable(&'a str),
    Remove(&'a str),
}

impl Session {
    pub fn staff(&self, company: u64) -> Result<Vec<(String, Role, bool)>> {
        let active = self.authorize(company, Operation::Users)?;
        let mut query = active
            .slots
            .db
            .prepare("SELECT name,owner FROM slots WHERE staged=0 AND owner<>1 ORDER BY name")?;
        let rows = query.query_map([], |row| {
            let code: i64 = row.get(1)?;
            let role = if matches!(code, 2 | -2) {
                Role::Admin
            } else {
                Role::Inventor
            };
            Ok((row.get(0)?, role, code >= 0))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn manage(&self, company: u64, change: StaffChange) -> Result<()> {
        use StaffChange::*;
        let active = self.authorize(company, Operation::Users)?;
        let slots = &active.slots;
        let tx = slots.db.unchecked_transaction()?;
        // Check again inside the transaction so concurrent revocation wins.
        self.authorize(company, Operation::Users)?;
        if tx
            .prepare("SELECT 1 FROM slots WHERE staged=1")?
            .exists([])?
        {
            return Err(DENIED.into());
        }
        let count = match change {
            Create(..) => 1,
            Edit(name, ..) | Remove(name) => tx.execute(
                "DELETE FROM slots WHERE name=? AND owner<>1 AND staged=0",
                [name],
            )?,
            Disable(name) => tx.execute(
                "UPDATE slots SET owner=CASE owner WHEN 2 THEN -2 ELSE -1 END,
                 salt=x'', nonce=x'', sealed=x'' WHERE name=? AND owner IN (0,2) AND staged=0",
                [name],
            )?,
        };
        if count != 1 {
            return Err(DENIED.into());
        }
        if let Create(login, role) | Edit(_, login, role) = change {
            let access = match role {
                Role::Admin => Access::Admin,
                Role::Inventor => Access::Inventor,
            };
            slots.insert(login, access, active.key.as_deref().ok_or(DENIED)?, false)?;
        }
        match change {
            Remove(name) => {
                tx.execute("DELETE FROM cashier_ids WHERE name=?", [name])?;
            }
            Edit(name, login, _) => {
                tx.execute(
                    "UPDATE cashier_ids SET name=? WHERE name=?",
                    (login.0, name),
                )?;
            }
            _ => {}
        }
        tx.commit()?;
        Ok(())
    }
}

impl Session {
    pub fn owner_name(&self, company: u64) -> Result<String> {
        let a = self.authorize(company, Operation::Users)?;
        Ok(a.slots.db.query_row(
            "SELECT name FROM slots WHERE owner=1 AND staged=0",
            [],
            |r| r.get(0),
        )?)
    }
}
