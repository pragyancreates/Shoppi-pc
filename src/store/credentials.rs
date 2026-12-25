use super::{Key, Result, Store, UPGRADE, fs};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use rusqlite::{Connection, OpenFlags, params};
use zeroize::Zeroizing;

type Login<'a> = (&'a str, &'a str);
pub(super) mod sales;
mod backup;
mod recovery;
pub use sales::{Line, Sale, uuid};
pub(super) use sales::sale_probe;
const DENIED: &str = "company access denied";

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes).map_err(|_| DENIED)?;
    Ok(bytes)
}

fn cipher(password: &str, salt: &[u8; 16]) -> Result<XChaCha20Poly1305> {
    let mut key = Zeroizing::new([0; 32]);
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| DENIED)?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|_| DENIED)?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

struct Slots {
    db: Connection,
    company: String,
    _guard: fs::File,
}

impl Slots {
    fn finish(&self, staged: bool) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM slots WHERE staged<>?", [staged])?;
        if self.db.table_exists(None, "recovery")? {
            tx.execute("DELETE FROM recovery WHERE staged<>?", [staged])?;
            tx.execute("UPDATE recovery SET staged=0", [])?;
        }
        if staged {
            tx.execute("UPDATE slots SET staged=0", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    // A power loss can leave both generations. Only the books decide which won.
    fn authenticate(
        &self,
        store: &Store,
        login: Login,
        writing: bool,
    ) -> Result<(Connection, Zeroizing<Key>, bool)> {
        let pending = self
            .db
            .prepare("SELECT 1 FROM slots WHERE staged=1")?
            .exists([])?;
        for staged in [false, true] {
            if staged && !pending {
                break;
            }
            if let Ok((key, admin)) = self.key(login, staged)
                && let Ok(db) = store.open(&key)
            {
                if pending && writing {
                    self.finish(staged)?;
                }
                return Ok((db, key, admin));
            }
        }
        Err(DENIED.into())
    }

    fn aad(&self, name: &str, owner: bool) -> String {
        format!("shoppi:v1:{}:{owner}:{name}", self.company)
    }

    fn insert(&self, (name, password): Login, owner: bool, key: &Key, staged: bool) -> Result<()> {
        if name.trim().is_empty() || password.trim().is_empty() {
            return Err(DENIED.into());
        }
        let salt = random::<16>()?;
        let nonce = random::<24>()?;
        let aad = self.aad(name, owner);
        let sealed = cipher(password, &salt)?
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: key,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| DENIED)?;
        self.db
            .execute(
                "INSERT INTO slots VALUES (?,?,?,?,?,?)",
                params![name, staged, owner, salt, nonce, sealed],
            )
            .map_err(|_| DENIED)?;
        Ok(())
    }

    fn key(&self, (name, password): Login, staged: bool) -> Result<(Zeroizing<Key>, bool)> {
        let (owner, salt, nonce, sealed) = self
            .db
            .query_row(
                "SELECT owner,salt,nonce,sealed FROM slots WHERE name=? AND staged=?",
                params![name, staged],
                |r| {
                    Ok((
                        r.get::<_, bool>(0)?,
                        r.get::<_, [u8; 16]>(1)?,
                        r.get::<_, [u8; 24]>(2)?,
                        r.get::<_, [u8; 48]>(3)?,
                    ))
                },
            )
            .map_err(|_| DENIED)?;
        let aad = self.aad(name, owner);
        let plain = Zeroizing::new(
            cipher(password, &salt)?
                .decrypt(
                    (&nonce).into(),
                    Payload {
                        msg: &sealed,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| DENIED)?,
        );
        let mut key = Zeroizing::new([0; 32]);
        key.copy_from_slice(&plain);
        Ok((key, owner))
    }
}

#[derive(Clone, Copy)]
pub enum Operation {
    Billing,
    Inventory,
    Export,
    Users,
    Settings,
    Tally,
    EditOpeningDebt,
    ReverseReceipt,
    Platform,
}

pub struct Session(Option<Active>);

struct Active {
    books: Connection,
    slots: Slots,
    generation: i64,
    admin: bool,
}

impl Session {
    pub fn logout(&mut self) {
        self.0 = None;
    }

    pub fn shortcut(&self, company: u64, operation: Operation) -> Result<()> {
        self.authorize(company, operation).map(|_| ())
    }

    fn authorize(&self, company: u64, operation: Operation) -> Result<&Active> {
        use Operation::*;
        let active = self.0.as_ref().ok_or(DENIED)?;
        if active.slots.company != company.to_string()
            || active.slots.generation()? != active.generation
        {
            return Err(DENIED.into());
        }
        match operation {
            Billing | Inventory | Export => Ok(active),
            Users | Settings | Tally | EditOpeningDebt | ReverseReceipt => {
                active.admin.then_some(active).ok_or_else(|| DENIED.into())
            }
            Platform => Err(DENIED.into()),
        }
    }

    // Legacy partial rows exist only in the authorization fixtures.
    #[cfg(test)]
    pub fn bill(&self, company: u64, id: &str, total: i64) -> Result<()> {
        let active = self.authorize(company, Operation::Billing)?;
        active.books.execute(
            "INSERT INTO invoices(company_id,id,grand_total) VALUES (?,?,?)",
            params![active.slots.company, id, total],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub fn add_item(&self, company: u64, id: &str, invoice: &str, quantity: &str) -> Result<()> {
        let active = self.authorize(company, Operation::Billing)?;
        active.books.execute(
            "INSERT INTO invoice_items(company_id,id,invoice_id,quantity) VALUES (?,?,?,?)",
            params![active.slots.company, id, invoice, quantity],
        )?;
        Ok(())
    }

    pub fn export(&self, company: u64) -> Result<Vec<(String, i64)>> {
        let active = self.authorize(company, Operation::Export)?;
        let mut query = active.books.prepare(
            "SELECT id,grand_total FROM invoices WHERE company_id=? ORDER BY id",
        )?;
        let rows = query.query_map([&active.slots.company], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

impl Slots {
    // The shared lock excludes credential mutations. Fail closed if another
    // SQLite writer bypasses the lock during authentication or later.
    fn generation(&self) -> Result<i64> {
        Ok(self.db.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }
}

impl Store {
    fn slots(&self, create: bool, exclusive: bool) -> Result<Slots> {
        let path = self.0.with_extension("slots");
        let guard = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension("lock"))?;
        if exclusive {
            guard.try_lock()?;
        } else {
            guard.try_lock_shared()?;
        }
        if create {
            fs::File::create_new(&path)?;
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.execute_batch(
            "PRAGMA temp_store=MEMORY; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;",
        )?;
        let company = self
            .0
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .ok_or(DENIED)?
            .to_owned();
        Ok(Slots { db, company, _guard: guard })
    }

    pub fn setup(&self, owner: Login) -> Result<Zeroizing<Key>> {
        let secret = Zeroizing::new(random()?);
        let public = recovery::identity(&secret).public_key();
        self.initialize_owner(owner, Some(*public.as_bytes()))?;
        Ok(secret)
    }

    fn initialize_owner(&self, owner: Login, public: Option<Key>) -> Result<()> {
        super::require_cipher()?;
        if self.0.try_exists()? || owner.0.trim().is_empty() || owner.1.trim().is_empty() {
            return Err(DENIED.into());
        }
        let slots = self.slots(true, true)?;
        slots.db.execute_batch(
            "CREATE TABLE slots(
            name TEXT, staged INTEGER, owner INTEGER NOT NULL, salt BLOB NOT NULL,
            nonce BLOB NOT NULL, sealed BLOB NOT NULL, PRIMARY KEY(name,staged)
        ) STRICT;",
        )?;
        let key = Zeroizing::new(random()?);
        slots.insert(owner, true, &key, false)?;
        let books = self.initialize(&key, UPGRADE)?;
        if let Some(public) = public {
            slots.install_recovery(&books, owner.0, public, &key)?;
        }
        Ok(())
    }

    pub fn unlock(&self, login: Login) -> Result<Session> {
        let slots = self.slots(false, false)?;
        let generation = slots.generation()?;
        let (books, _, admin) = slots.authenticate(self, login, false)?;
        Ok(Session(Some(Active {
            books,
            slots,
            generation,
            admin,
        })))
    }

    pub fn enroll(&self, owner: Login, staff: Login) -> Result<()> {
        let slots = self.slots(false, true)?;
        let (_, key, admin) = slots.authenticate(self, owner, true)?;
        if !admin {
            return Err(DENIED.into());
        }
        slots.insert(staff, false, &key, false)
    }

    pub fn change_password(&self, login: Login, password: &str) -> Result<()> {
        let slots = self.slots(false, true)?;
        let (_, key, admin) = slots.authenticate(self, login, true)?;
        let tx = slots.db.unchecked_transaction()?;
        tx.execute("DELETE FROM slots WHERE name=? AND staged=0", [login.0])?;
        slots.insert((login.0, password), admin, &key, false)?;
        tx.commit()?;
        Ok(())
    }

    /// Every retained staff member must participate with their current password.
    pub fn rotate(&self, owner: Login, retained: &[Login], remove: Option<&str>) -> Result<()> {
        let slots = self.slots(false, true)?;
        let (books, old, admin) = slots.authenticate(self, owner, true)?;
        if !admin || remove == Some(owner.0) {
            return Err(DENIED.into());
        }
        let mode: String = books.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        if mode != "delete" {
            return Err(DENIED.into());
        }
        let next = Zeroizing::new(random::<32>()?);
        let tx = slots.db.unchecked_transaction()?;
        slots.insert(owner, true, &next, true)?;
        if let Some(public) = recovery::recipient(&books, &slots.company, owner.0)? {
            slots.seal(public, &next, true)?;
        }
        for &login in retained {
            let (key, is_owner) = slots.key(login, false)?;
            if is_owner || Some(login.0) == remove || *key != *old {
                return Err(DENIED.into());
            }
            slots.insert(login, false, &next, true)?;
        }
        let count: usize = tx.query_row("SELECT count(*) FROM slots WHERE staged=0", [], |r| {
            r.get(0)
        })?;
        if count != retained.len() + 1 + usize::from(remove.is_some())
            || (remove.is_some()
                && !tx
                    .prepare("SELECT 1 FROM slots WHERE name=? AND staged=0")?
                    .exists([remove])?)
        {
            return Err(DENIED.into());
        }
        tx.commit()?;
        // Keep both sets durable until SQLCipher's rollback-journal transaction
        // has committed and an independent connection has verified the new key.
        books
            .pragma_update(None, "rekey", format!("x'{}'", super::key_hex(&next)))
            .map_err(|_| DENIED)?;
        drop(books);
        super::validate(&self.open(&next).map_err(|_| DENIED)?)?;
        slots.finish(true)
    }
}
