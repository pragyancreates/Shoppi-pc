use super::{Key, Result, Store, UPGRADE, fs};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use rusqlite::{Connection, OpenFlags, params};
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

type Login<'a> = (&'a str, &'a str);
mod backup;
#[cfg(any(feature = "rune", test))]
mod classifications;
#[cfg(any(feature = "rune", test))]
pub mod custom;
#[cfg(any(feature = "rune", test))]
pub mod inventory;
#[cfg(any(feature = "rune", test))]
pub mod onboarding;
pub mod portable;
mod recovery;
#[cfg(any(feature = "rune", test))]
mod registry;
pub(super) mod sales;
#[cfg(any(feature = "rune", test))]
pub mod settings;
mod staff;
pub(super) use sales::sale_probe;
pub use sales::{Line, Sale, uuid};
use staff::Access;
pub use staff::{Role, StaffChange};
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
    _guard: Arc<fs::File>,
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
            if tx.table_exists(None, "cashier_ids")? {
                tx.execute(
                    "DELETE FROM cashier_ids WHERE name NOT IN (SELECT name FROM slots)",
                    [],
                )?;
            }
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
    ) -> Result<(Connection, Zeroizing<Key>, Access)> {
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

    fn aad(&self, name: &str, access: Access) -> String {
        let tag = match access {
            Access::Owner => "true",
            Access::Inventor => "false",
            Access::Admin => "admin",
        };
        format!("shoppi:v1:{}:{tag}:{name}", self.company)
    }

    fn insert(
        &self,
        (name, password): Login,
        owner: Access,
        key: &Key,
        staged: bool,
    ) -> Result<()> {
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
                params![name, staged, owner as i64, salt, nonce, sealed],
            )
            .map_err(|_| DENIED)?;
        Ok(())
    }

    fn key(&self, (name, password): Login, staged: bool) -> Result<(Zeroizing<Key>, Access)> {
        let (owner, salt, nonce, sealed) = self
            .db
            .query_row(
                "SELECT owner,salt,nonce,sealed FROM slots WHERE name=? AND staged=?",
                params![name, staged],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, [u8; 16]>(1)?,
                        r.get::<_, [u8; 24]>(2)?,
                        r.get::<_, [u8; 48]>(3)?,
                    ))
                },
            )
            .map_err(|_| DENIED)?;
        let owner = match owner {
            0 => Access::Inventor,
            1 => Access::Owner,
            2 => Access::Admin,
            _ => return Err(DENIED.into()),
        };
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
    DeleteInvoice,
    Platform,
}

pub struct Session(Option<Active>);

struct Active {
    #[cfg(any(feature = "rune", test))]
    overview: std::cell::RefCell<inventory::dashboard::Cache>,
    account: [u8; 16],
    timeout: u64,
    last_input: Option<Duration>,
    books: Connection,
    slots: Slots,
    name: String,
    nonce: [u8; 24],
    key: Option<Zeroizing<Key>>,
    admin: bool,
}

fn read_timeout(db: &Connection) -> Result<u64> {
    if !db.table_exists(None, "inactivity")? {
        return Ok(15);
    }
    match db.query_row("SELECT minutes FROM inactivity WHERE id=1", [], |r| {
        r.get(0)
    })? {
        minutes @ (0 | 5 | 15 | 30 | 60) => Ok(minutes),
        _ => Err("invalid inactivity timeout".into()),
    }
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn item_lookup_is_scoped_and_literal() -> Result<()> {
    let root = std::env::temp_dir().join(format!("lookup-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    assert!(session.search_items(id, "tea")?.is_empty());
    let db = &session.authorize(id, Operation::Inventory)?.books;
    db.execute_batch("CREATE TABLE stock_items(company_id TEXT,id TEXT,name TEXT,sku TEXT,barcode TEXT,preset_key TEXT);
        INSERT INTO stock_items VALUES ('other','2','Tea','T%1','788','tea_coffee');")?;
    db.execute(
        "INSERT INTO stock_items VALUES (?,'1','Tea','T%1','788','tea_coffee')",
        [id.to_string()],
    )?;
    session.set_classification(id, "group:grocery", true)?;
    assert_eq!(session.available_presets(id)?.len(), 10);
    session.set_classification(id, "category:grocery-staples", false)?;
    drop(session);
    let session = store.unlock(owner)?;
    assert!(session.available_presets(id)?.is_empty());
    assert_eq!(
        session.item_classification(id, "1")?.as_deref(),
        Some("Grocery & Staples · Tea / Coffee")
    );
    assert_eq!(session.item_classification(id, "2")?, None);
    session.set_classification(id, "category:grocery-staples", true)?;
    session.set_classification(id, "preset:tea_coffee", false)?;
    assert_eq!(session.available_presets(id)?.len(), 9);
    session.set_classification(id, "group:grocery", false)?;
    for _ in 0..2 {
        session.set_classification(id, "group:grocery", true)?;
        assert_eq!(session.available_presets(id)?.len(), 10);
    }
    assert!(
        session
            .set_classification(id + 1, "group:grocery", false)
            .is_err()
    );
    for term in ["TEA", "t%", "788"] {
        assert_eq!(
            session.search_items(id, term)?,
            [("1".to_string(), "Tea · T%1".to_string())]
        );
    }
    assert!(session.search_items(id.wrapping_add(1), "tea").is_err());
    let key = session.save_custom(id, None, "Blend", "chai, brew", "Origin", "Grade")?;
    assert!(
        session
            .save_custom(id + 1, None, "Blend", "", "", "")
            .is_err()
    );
    assert!(
        session
            .save_custom(id, None, "Other", "CHAI", "", "")
            .is_err()
    );
    assert!(
        session
            .save_custom(id, None, "Other", "", "Origin", "origin")
            .is_err()
    );
    assert!(
        session
            .save_specs(id, "2", &key, &[("Origin", "Assam")])
            .is_err()
    );
    assert!(
        session
            .save_specs(id, "1", &key, &[("Origin", " ")])
            .is_err()
    );
    session.save_specs(id, "1", &key, &[("Origin", "Assam"), ("Grade", "A")])?;
    assert_eq!(
        session.spec_fields(id, "1", &key)?,
        [
            ("Origin".into(), true, "Assam".into()),
            ("Grade".into(), false, "A".into())
        ]
    );
    assert_eq!(session.search_items(id, "CHAI")?.len(), 1);
    session.save_custom(id, Some(&key), "Leaf", "loose", "Origin", "")?;
    assert!(session.search_items(id, "chai")?.is_empty());
    session.set_classification(id, &key, false)?;
    drop(session);
    let mut session = store.unlock(owner)?;
    assert_eq!(session.available_presets(id)?.len(), 10);
    assert!(
        session
            .save_specs(id, "1", &key, &[("Origin", "New")])
            .is_err()
    );
    assert_eq!(
        session.item_classification(id, "1")?.as_deref(),
        Some("Leaf · Origin: Assam · Grade: A")
    );
    session.set_classification(id, &key, true)?;
    assert_eq!(
        session.available_presets(id)?.last().map(String::as_str),
        Some("Leaf")
    );
    assert_eq!(session.search_items(id, "loose")?.len(), 1);
    session.logout();
    assert!(session.search_items(id, "tea").is_err());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

impl Session {
    #[cfg(any(feature = "rune", test))]
    pub fn invoice_count(&self, company: u64) -> Result<u64> {
        let active = self.authorize(company, Operation::Billing)?;
        Ok(active.books.query_row(
            "SELECT count(*) FROM invoices WHERE company_id=?",
            [&active.slots.company],
            |row| row.get(0),
        )?)
    }

    #[cfg(any(feature = "rune", test))]
    pub fn clear_cache(&self, company: u64) -> Result<()> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        db.execute_batch("PRAGMA shrink_memory")?;
        Ok(())
    }

    #[cfg(any(feature = "rune", test))]
    pub fn search_items(&self, company: u64, term: &str) -> Result<Vec<(String, String)>> {
        let active = self.authorize(company, Operation::Inventory)?;
        let db = &active.books;
        // Pre-catalog books have no stock master. Never create one on a read.
        if term.trim().is_empty() || !db.table_exists(None, "stock_items")? {
            return Ok(Vec::new());
        }
        if db.table_exists(None, "opening_movements")? {
            return Ok(self
                .catalog(company, term, "Active", false, 0)?
                .into_iter()
                .take(8)
                .map(|i| (i.id, format!("{} · {} · {}", i.name, i.sku, i.kind)))
                .collect());
        }
        let lookup = if db.table_exists(None, "custom_presets")? && custom::has_preset_column(db)? {
            "OR EXISTS (SELECT 1 FROM custom_names n WHERE n.key=stock_items.preset_key
                AND instr(lower(n.name),lower(?2)))"
        } else {
            ""
        };
        let mut query = db.prepare(&format!(
            "SELECT id,name || ' · ' || sku FROM stock_items WHERE company_id=?1 AND
             (instr(lower(name),lower(?2)) OR instr(lower(sku),lower(?2)) OR instr(barcode,?2) {lookup})
             ORDER BY name, id LIMIT 8",
        ))?;
        let rows = query.query_map(params![active.slots.company, term.trim()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn timeout(&self, company: u64) -> Result<u64> {
        Ok(self.authorize(company, Operation::Settings)?.timeout)
    }

    pub fn set_timeout(&mut self, company: u64, minutes: u64) -> Result<()> {
        let active = self.authorize(company, Operation::Settings)?;
        let tx = active.books.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS inactivity(
            id INTEGER PRIMARY KEY CHECK(id=1),
            minutes INTEGER NOT NULL CHECK(minutes IN (0,5,15,30,60))
        ) STRICT;",
        )?;
        tx.execute("INSERT OR REPLACE INTO inactivity VALUES (1,?)", [minutes])?;
        tx.commit()?;
        self.0.as_mut().ok_or(DENIED)?.timeout = minutes;
        Ok(())
    }

    pub fn idle_deadline(&self) -> Option<Duration> {
        let active = self.0.as_ref()?;
        let last = active.last_input?;
        (active.timeout != 0).then(|| last + Duration::from_secs(active.timeout * 60))
    }

    pub fn lock_if_idle(&mut self, now: Duration, input: bool) -> bool {
        if self.idle_deadline().is_some_and(|deadline| now >= deadline) {
            self.logout();
            return true;
        }
        if let Some(active) = &mut self.0
            && (input || active.last_input.is_none())
        {
            active.last_input = Some(now);
        }
        false
    }

    pub fn logout(&mut self) {
        self.0 = None;
    }

    pub fn shortcut(&self, company: u64, operation: Operation) -> Result<()> {
        self.authorize(company, operation).map(|_| ())
    }

    fn validated(&self, company: u64) -> Result<&Active> {
        let active = self.0.as_ref().ok_or(DENIED)?;
        if active.slots.company != company.to_string()
            || active.slots.nonce(&active.name)? != active.nonce
        {
            return Err(DENIED.into());
        }
        Ok(active)
    }

    fn permits(active: &Active, operation: Operation) -> bool {
        use Operation::*;
        match operation {
            Billing | Inventory | Export => true,
            Users | Settings | Tally | EditOpeningDebt | ReverseReceipt | DeleteInvoice => active.admin,
            Platform => false,
        }
    }

    // Borrowed only for rendering labels. Reads and actions always revalidate.
    #[cfg(feature = "rune")]
    pub(crate) fn display_shortcuts(&self, company: u64) -> Result<impl Fn(Operation) -> bool + '_> {
        let active = self.validated(company)?;
        Ok(move |operation| Self::permits(active, operation))
    }

    fn authorize(&self, company: u64, operation: Operation) -> Result<&Active> {
        let active = self.validated(company)?;
        Self::permits(active, operation).then_some(active).ok_or_else(|| DENIED.into())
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
        let mut query = active
            .books
            .prepare("SELECT id,grand_total FROM invoices WHERE company_id=? ORDER BY id")?;
        let rows = query.query_map([&active.slots.company], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

impl Slots {
    fn nonce(&self, name: &str) -> Result<[u8; 24]> {
        Ok(self.db.query_row(
            "SELECT nonce FROM slots WHERE name=? AND staged=0",
            [name],
            |r| r.get(0),
        )?)
    }
}

impl Store {
    fn company_lock(&self, exclusive: bool) -> Result<Arc<fs::File>> {
        // Only sessions from this Store may share ownership. Key rotation and
        // credential changes still need every session to have closed.
        let mut sessions = self.1.lock().map_err(|_| DENIED)?;
        if !exclusive && let Some(guard) = sessions.upgrade() {
            return Ok(guard);
        }
        let guard = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension("lock"))?;
        guard.try_lock()?;
        let guard = Arc::new(guard);
        if !exclusive {
            *sessions = Arc::downgrade(&guard);
        }
        Ok(guard)
    }

    fn slots(&self, create: bool, exclusive: bool) -> Result<Slots> {
        let slots = self.open_slots(create, exclusive)?;
        if slots.db.table_exists(None, "cutover")?
            && slots.db.prepare("SELECT 1 FROM cutover")?.exists([])?
        {
            return Err("Cloud cutover pending or complete. Check the transfer online.".into());
        }
        Ok(slots)
    }

    fn open_slots(&self, create: bool, exclusive: bool) -> Result<Slots> {
        let guard = self.company_lock(exclusive)?;
        let path = self.0.with_extension("slots");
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
        Ok(Slots {
            db,
            company,
            _guard: guard,
        })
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
        slots.insert(owner, Access::Owner, &key, false)?;
        let books = self.initialize(&key, UPGRADE)?;
        if let Some(public) = public {
            slots.install_recovery(&books, owner.0, public, &key)?;
        }
        Ok(())
    }

    pub fn unlock(&self, login: Login) -> Result<Session> {
        let slots = self.slots(false, false)?;
        // Rotation cannot stage a new generation while a session is open.
        if slots
            .db
            .prepare("SELECT 1 FROM slots WHERE staged=1")?
            .exists([])?
        {
            slots.authenticate(self, login, true)?;
        }
        let tx = slots.db.unchecked_transaction()?;
        let (books, key, access) = slots.authenticate(self, login, false)?;
        let nonce = slots.nonce(login.0)?;
        // Keep the cashier identity stable across password and book-key changes.
        tx.execute_batch("CREATE TABLE IF NOT EXISTS cashier_ids(name TEXT PRIMARY KEY, id BLOB NOT NULL UNIQUE) STRICT;")?;
        tx.execute(
            "INSERT OR IGNORE INTO cashier_ids VALUES(?,?)",
            (login.0, uuid()?.as_slice()),
        )?;
        let account = tx.query_row("SELECT id FROM cashier_ids WHERE name=?", [login.0], |r| {
            r.get(0)
        })?;
        tx.commit()?;
        Ok(Session(Some(Active {
            #[cfg(any(feature = "rune", test))]
            overview: Default::default(),
            account,
            timeout: read_timeout(&books)?,
            last_input: None,
            books,
            slots,
            name: login.0.to_owned(),
            nonce,
            key: (access != Access::Inventor).then_some(key),
            admin: access != Access::Inventor,
        })))
    }

    pub fn enroll(&self, owner: Login, staff: Login) -> Result<()> {
        let slots = self.slots(false, true)?;
        let (_, key, admin) = slots.authenticate(self, owner, true)?;
        if admin != Access::Owner {
            return Err(DENIED.into());
        }
        slots.insert(staff, Access::Inventor, &key, false)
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
        if admin != Access::Owner || remove == Some(owner.0) {
            return Err(DENIED.into());
        }
        let mode: String = books.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        if mode != "delete" {
            return Err(DENIED.into());
        }
        let next = Zeroizing::new(random::<32>()?);
        let tx = slots.db.unchecked_transaction()?;
        slots.insert(owner, Access::Owner, &next, true)?;
        if let Some(public) = recovery::recipient(&books, &slots.company, owner.0)? {
            slots.seal(public, &next, true)?;
        }
        for &login in retained {
            let (key, access) = slots.key(login, false)?;
            if access == Access::Owner || Some(login.0) == remove || *key != *old {
                return Err(DENIED.into());
            }
            slots.insert(login, access, &next, true)?;
        }
        tx.execute(
            "INSERT INTO slots SELECT name,1,owner,salt,nonce,sealed FROM slots
                    WHERE staged=0 AND owner<0 AND name IS NOT ?",
            [remove],
        )?;
        let count: usize = tx.query_row(
            "SELECT count(*) FROM slots WHERE staged=0 AND owner>=0",
            [],
            |r| r.get(0),
        )?;
        if count != retained.len() + 1 + usize::from(remove.is_some())
            || (remove.is_some()
                && !tx
                    .prepare("SELECT 1 FROM slots WHERE name=? AND staged=0 AND owner>=0")?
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
