use rusqlite::{Connection, OpenFlags};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Key = [u8; 32];

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn only_company_admin_can_replace_operational_settings_across_restarts() -> Result<()> {
    let root = std::env::temp_dir().join(format!("settings-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    let mut pending = Store::prepare(&root, "North", owner)?;
    let id = pending.id();
    pending.confirm()?;
    let store = Store::new(&root, id)?;
    let mut admin = store.unlock(owner)?;
    admin.advance(id, Action::Start)?;
    admin.advance(id, Action::Details("Market", "18ABCDE1234F1Z5", "Assam"))?;
    admin.advance(id, Action::Skip)?;
    admin.advance(id, Action::Finish)?;
    admin.manage(
        id,
        credentials::StaffChange::Create(clerk, credentials::Role::Inventor),
    )?;
    let mut shop = admin.settings(id)?;
    assert_eq!(shop.name, "Market");
    assert_eq!(shop.state, "18");
    assert_eq!(shop.gstin, "18ABCDE1234F1Z5");
    assert_eq!(
        (shop.point, shop.quantity, shop.days, shop.safety),
        (10, 25, 7, 1.5)
    );
    shop.account = "001234".into();
    shop.prefix = "NW".into();
    shop.point = 0;
    shop.quantity = 0;
    admin.save_settings(id, &shop)?;
    admin.set_timeout(id, 30)?;
    shop.gstin.clear();
    admin.save_settings(id, &shop)?;
    admin.bill(id, "test-sale", 1200)?;
    assert_eq!(admin.invoice_count(id)?, 1);
    assert!(admin.invoice_count(id + 1).is_err());
    assert!(admin.clear_cache(id + 1).is_err());
    admin.clear_cache(id)?;
    drop(admin);
    let mut session = store.unlock(owner)?;
    assert_eq!(session.export(id)?, [("test-sale".to_owned(), 1200)]);
    assert_eq!(session.settings(id)?, shop);
    assert_eq!(session.timeout(id)?, 30);
    assert!(session.settings(id + 1).is_err());
    assert!(session.save_settings(id + 1, &shop).is_err());
    shop.days = 0;
    assert!(session.save_settings(id, &shop).is_err());
    shop.days = 9;
    session.logout();
    assert!(session.clear_cache(id).is_err());
    assert!(session.save_settings(id, &shop).is_err());
    let staff = store.unlock(clerk)?;
    assert!(staff.clear_cache(id).is_err());
    assert_eq!(staff.invoice_count(id)?, 1);
    assert!(staff.settings(id).is_err());
    assert!(staff.save_settings(id, &shop).is_err());
    assert!(staff.set_classification(id, "group:grocery", true).is_err());
    assert!(staff.classifications(id).is_err());
    assert!(
        staff
            .save_custom(id, None, "Blend", "chai", "Origin", "")
            .is_err()
    );
    assert!(staff.available_presets(id)?.is_empty());
    drop(staff);
    assert_eq!(store.unlock(owner)?.settings(id)?.days, 7);
    let reset = ("owner", "reset synthetic owner");
    store.recover(pending.key(), reset)?;
    assert_eq!(store.unlock(reset)?.invoice_count(id)?, 1);
    drop(store);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn company_idle_policy_survives_restart_and_expires_before_late_input() -> Result<()> {
    use credentials::{Role, StaffChange};
    use std::time::Duration;
    let root = std::env::temp_dir().join(format!("idle-{:x?}", uuid()?));
    let store = Store::new(&root, 12)?;
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    store.setup(owner)?;
    let mut admin = store.unlock(owner)?;
    admin.manage(12, StaffChange::Create(clerk, Role::Inventor))?;
    assert_eq!(admin.timeout(12)?, 15);
    assert!(admin.set_timeout(13, 0).is_err());
    assert!(admin.set_timeout(12, 1).is_err());
    admin.bill(12, "unchanged", 42)?;
    drop(admin);
    for minutes in [5, 15, 30, 60, 0] {
        store.unlock(owner)?.set_timeout(12, minutes)?;
        let reopened = Store::new(&root, 12)?;
        assert_eq!(reopened.unlock(owner)?.timeout(12)?, minutes);
        let mut session = reopened.unlock(clerk)?;
        assert!(session.set_timeout(12, 0).is_err());
        assert!(session.timeout(12).is_err());
        let input = Duration::from_secs(30);
        assert!(!session.lock_if_idle(input, true));
        if minutes == 0 {
            assert!(!session.lock_if_idle(input + Duration::from_secs(86400), false));
            session.logout();
        } else {
            let deadline = input + Duration::from_secs(minutes * 60);
            assert!(!session.lock_if_idle(deadline - Duration::from_nanos(1), false));
            assert!(session.lock_if_idle(deadline, true));
        }
        assert!(session.export(12).is_err());
        assert_eq!(
            reopened.unlock(owner)?.export(12)?,
            [("unchanged".into(), 42)]
        );
    }
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn confirmed_companies_have_empty_books_and_independent_admin_recovery() -> Result<()> {
    let root = std::env::temp_dir().join(format!("creation-{:x?}", uuid()?));
    let owner = ("owner", "synthetic password");
    let mut a = Store::prepare(&root, "North", owner)?;
    let other = ("owner", "south password");
    let mut b = Store::prepare(&root, "South", other)?;
    assert!(a.key() != b.key());
    assert!(
        !root
            .join("Shoppi/companies")
            .join(a.id().to_string())
            .exists()
    );
    a.confirm()?;
    b.confirm()?;
    let north = Store::new(&root, a.id())?;
    let south = Store::new(&root, b.id())?;
    assert!(north.unlock(other).is_err());
    assert!(south.unlock(owner).is_err());
    assert!(south.recover(a.key(), other).is_err());
    let mut session = north.unlock(owner)?;
    assert!(session.export(a.id())?.is_empty());
    session.shortcut(a.id(), Operation::Users)?;
    assert!(session.shortcut(b.id(), Operation::Users).is_err());
    session.logout();
    assert!(session.export(a.id()).is_err());
    let active = south.unlock(other)?;
    active.shortcut(b.id(), Operation::Users)?;
    assert!(active.export(a.id()).is_err());
    drop(active);
    let reset = ("owner", "changed password");
    assert!(north.recover(b.key(), reset).is_err());
    north.recover(a.key(), reset)?;
    north.unlock(reset)?;
    fs::remove_dir_all(root)?;
    Ok(())
}

mod credentials;
#[cfg(any(feature = "rune", test))]
pub use credentials::onboarding::{Action, Setup, Step};
pub use credentials::portable::Snapshot;
#[cfg(feature = "verifier")]
pub use credentials::portable::verify_input;
#[cfg(feature = "rune")]
pub use credentials::settings::CompanySettings;
#[cfg(feature = "rune")]
pub use credentials::{custom, inventory};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn onboarding_resumes_only_for_the_company_admin() -> Result<()> {
    use Action::*;
    use credentials::{Role, StaffChange};
    let root = std::env::temp_dir().join(format!("welcome-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    let mut pending = Store::prepare(&root, "North", owner)?;
    let id = pending.id();
    pending.confirm()?;
    let store = Store::new(&root, id)?;
    let admin = store.unlock(owner)?;
    assert!(admin.advance(id + 1, Skip).is_err());
    assert!(admin.advance(id, Finish).is_err());
    admin.advance(id, Start)?;
    assert!(admin.advance(id, Details(" ", "", "Delhi")).is_err());
    admin.advance(id, Details("Market", "", "Delhi"))?;
    admin.advance(id, Pick("grocery"))?;
    admin.advance(id, Back)?;
    admin.manage(id, StaffChange::Create(clerk, Role::Inventor))?;
    drop(admin);
    let staff = store.unlock(clerk)?;
    assert!(matches!(staff.setup_state(id)?, Some(Setup::Wait)));
    assert!(staff.advance(id, Skip).is_err());
    assert!(staff.advance(id, Finish).is_err());
    drop(staff);
    let admin = store.unlock(owner)?;
    let Some(Setup::Admin(profile)) = admin.setup_state(id)? else {
        panic!()
    };
    assert_eq!(profile.step, Step::Products);
    assert_eq!(profile.gstin, None);
    assert_eq!(profile.state, "07");
    let Some(Setup::Admin(review)) = admin.advance(id, Skip)? else {
        panic!()
    };
    assert_eq!(review.kind, "grocery");
    assert!(admin.advance(id + 1, Finish).is_err());
    assert!(admin.advance(id, Finish)?.is_none());
    drop(admin);
    let admin = store.unlock(owner)?;
    assert!(admin.advance(id, Finish)?.is_none());
    drop(admin);
    assert!(store.unlock(clerk)?.setup_state(id)?.is_none());
    drop(store);
    fs::remove_dir_all(root)?;
    Ok(())
}
#[cfg(any(feature = "rune", test))]
mod creation;
#[cfg(feature = "rune")]
pub use creation::PendingCompany;
pub use credentials::{Line, Operation, Sale, uuid};
#[cfg(feature = "rune")]
pub use credentials::{Role, Session, StaffChange};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn owner_can_read_one_company_after_losing_the_installation() -> Result<()> {
    let root = std::env::temp_dir().join(format!("backup-{:x?}", uuid()?));
    let home = root.join("pc");
    let owner = ("owner", "synthetic owner password");
    let staff = ("staff", "synthetic staff password");
    let a = Store::new(&home, 1)?;
    let b = Store::new(&home, 2)?;
    a.setup(owner)?;
    b.setup(owner)?;
    a.enroll(owner, staff)?;
    b.unlock(owner)?.bill(2, "other", 99)?;
    let file = root.join("saved.shoppi");
    let session = a.unlock(owner)?;
    session.bill(1, "private-invoice", 42)?;
    assert!(a.unlock(staff)?.backup(1, owner, &file).is_err());
    assert!(session.backup(2, owner, &file).is_err());
    assert!(session.backup(1, staff, &file).is_err());
    session.backup(1, owner, &file)?;
    drop(session);
    fs::remove_dir_all(home)?;
    let bytes = fs::read(&file)?;
    for secret in ["private-invoice", owner.1, staff.1, "SQLite format"] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
    assert!(Store::read_backup(&file, 2, owner).is_err());
    assert!(Store::read_backup(&file, 1, staff).is_err());
    assert_eq!(
        Store::read_backup(&file, 1, owner)?,
        [("private-invoice".into(), 42)]
    );
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn company_permissions_apply_to_shortcuts_and_related_rows() -> Result<()> {
    use Operation::*;
    let root = std::env::temp_dir().join(format!("access-{}", std::process::id()));
    let a = Store::new(&root, 1)?;
    let b = Store::new(&root, 2)?;
    let admin = ("owner", "synthetic owner password");
    let staff = ("staff", "synthetic staff password");
    for (store, company) in [(&a, 1), (&b, 2)] {
        store.setup(admin)?;
        store.enroll(admin, staff)?;
        let owner = store.unlock(admin)?;
        let mut inventor = store.unlock(staff)?;
        for op in [
            Users,
            Settings,
            Tally,
            EditOpeningDebt,
            ReverseReceipt,
            DeleteInvoice,
        ] {
            owner.shortcut(company, op)?;
            assert!(inventor.shortcut(company, op).is_err());
            assert!(owner.shortcut(3 - company, op).is_err());
        }
        for session in [&owner, &inventor] {
            session.shortcut(company, Billing)?;
            session.shortcut(company, Inventory)?;
            assert!(session.shortcut(company, Platform).is_err());
            assert!(session.shortcut(3 - company, Export).is_err());
        }
        owner.bill(company, "shared", company as i64)?;
        if company == 1 {
            inventor.bill(company, "first-only", 10)?;
        } else {
            assert!(
                inventor
                    .add_item(company, "line", "first-only", "1")
                    .is_err()
            );
            assert_eq!(inventor.export(company)?, [("shared".to_owned(), 2)]);
        }
        assert!(
            inventor
                .add_item(3 - company, "line", "shared", "1")
                .is_err()
        );
        inventor.add_item(company, "line", "shared", "1")?;
        inventor.logout();
        assert!(inventor.export(company).is_err());
        assert!(inventor.bill(company, "late", 1).is_err());
        assert!(inventor.shortcut(company, Inventory).is_err());
        drop(owner);
        store.rotate(admin, &[], Some(staff.0))?;
        assert!(store.unlock(staff).is_err());
    }
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn admins_manage_only_local_staff_and_revoke_live_access() -> Result<()> {
    use credentials::{Operation::*, Role::*, StaffChange::*};
    let root = std::env::temp_dir().join(format!("team-{}", std::process::id()));
    let store = Store::new(&root, 12)?;
    let owner = ("owner", "synthetic owner");
    let lead = ("lead", "synthetic lead");
    let clerk = ("clerk", "synthetic clerk");
    store.setup(owner)?;
    let manager = store.unlock(owner)?;
    assert!(manager.manage(13, Create(lead, Admin)).is_err());
    manager.manage(12, Create(lead, Admin))?;
    let admin = store.unlock(lead)?;
    for operation in [Billing, Inventory, Users, Settings, Tally] {
        admin.shortcut(12, operation)?;
    }
    for change in [
        Disable(owner.0),
        Remove(owner.0),
        Edit(owner.0, clerk, Inventor),
    ] {
        assert!(admin.manage(12, change).is_err());
    }
    admin.manage(12, Create(clerk, Inventor))?;
    let employee = store.unlock(clerk)?;
    for operation in [Billing, Inventory] {
        employee.shortcut(12, operation)?;
    }
    for operation in [Users, Settings, Tally] {
        assert!(employee.shortcut(12, operation).is_err());
    }
    assert!(employee.manage(12, Remove(lead.0)).is_err());
    assert!(employee.staff(12).is_err());
    let renamed = ("counter", "changed synthetic");
    assert!(admin.manage(12, Edit(clerk.0, owner, Admin)).is_err());
    employee.shortcut(12, Billing)?;
    admin.manage(12, Edit(clerk.0, renamed, Admin))?;
    assert!(employee.export(12).is_err());
    assert!(store.unlock(clerk).is_err());
    let promoted = store.unlock(renamed)?;
    promoted.shortcut(12, Users)?;
    admin.manage(12, Disable(renamed.0))?;
    assert!(promoted.manage(12, Remove(lead.0)).is_err());
    assert!(store.unlock(renamed).is_err());
    admin.manage(12, Edit(renamed.0, clerk, Inventor))?;
    let restored = store.unlock(clerk)?;
    assert!(restored.shortcut(12, Users).is_err());
    admin.manage(12, Remove(clerk.0))?;
    assert!(restored.export(12).is_err());
    drop(restored);
    assert_eq!(admin.staff(12)?.len(), 1);
    drop((employee, promoted, manager, admin));
    store.unlock(owner)?;
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn staff_unlock_only_their_company() -> Result<()> {
    let root = std::env::temp_dir().join(format!("slots-{}", std::process::id()));
    let a = Store::new(&root, 12)?;
    let b = Store::new(&root, 13)?;
    let admin = ("owner", "synthetic owner password");
    let staff = ("staff", "synthetic staff password");
    let seed = a.setup(admin)?;
    b.setup(admin)?;
    a.enroll(admin, staff)?;
    a.unlock(staff)?;
    assert!(a.unlock((staff.0, admin.1)).is_err());
    assert!(b.unlock(staff).is_err());
    assert!(a.enroll(staff, ("other", admin.1)).is_err());
    let changed = ("staff", "replacement synthetic password");
    assert!(
        a.change_password((staff.0, "incorrect"), changed.1)
            .is_err()
    );
    a.change_password(staff, changed.1)?;
    assert!(a.unlock(staff).is_err());
    a.unlock(changed)?;
    a.unlock(admin)?;
    let removed = ("leaver", "synthetic departing password");
    a.enroll(admin, removed)?;
    let session = a.unlock(changed)?;
    session.bill(12, "sale", 42)?;
    assert!(session.bill(13, "sale", 99).is_err());
    assert!(session.export(13).is_err());
    assert!(a.rotate(admin, &[changed], Some(removed.0)).is_err());
    drop(session);
    assert!(a.rotate(admin, &[], Some(removed.0)).is_err());
    a.unlock(removed)?;
    let old = Store::new(&root.join("copy"), 12)?;
    fs::copy(a.0.with_extension("slots"), old.0.with_extension("slots"))?;
    a.rotate(admin, &[changed], Some(removed.0))?;
    fs::copy(&a.0, &old.0)?;
    assert!(old.unlock(admin).is_err());
    assert!(a.unlock(removed).is_err());
    a.unlock(admin)?;
    assert!(a.recover(&seed, changed).is_err());
    a.recover(&seed, (admin.0, "new admin password"))?;
    a.unlock((admin.0, "new admin password"))?;
    assert_eq!(a.unlock(changed)?.export(12)?, [("sale".to_owned(), 42)]);
    fs::remove_file(&a.0)?;
    assert!(a.recover(&seed, admin).is_err());
    assert!(!a.0.exists());
    fs::remove_dir_all(root)?;
    Ok(())
}

const BASE: &str = "
    CREATE TABLE invoices(
        company_id TEXT, id TEXT, grand_total INTEGER NOT NULL,
        PRIMARY KEY(company_id,id)
    ) STRICT;
    CREATE TABLE invoice_items(
        company_id TEXT, id TEXT, invoice_id TEXT NOT NULL, quantity TEXT NOT NULL,
        PRIMARY KEY(company_id,id),
        FOREIGN KEY(company_id,invoice_id) REFERENCES invoices(company_id,id)
    ) STRICT;";
const UPGRADE: &str = "
    CREATE INDEX items_by_invoice ON invoice_items(company_id,invoice_id);
    PRAGMA user_version=2;";

pub struct Store(PathBuf, std::sync::Mutex<std::sync::Weak<fs::File>>);

impl Store {
    pub fn local(company: u64) -> Result<Self> {
        Self::new(&Self::local_root()?, company)
    }

    pub fn local_root() -> Result<PathBuf> {
        #[cfg(windows)]
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("missing LOCALAPPDATA")?);
        #[cfg(not(windows))]
        let root = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .ok_or("missing local data directory")?;
        if !root.is_absolute() {
            return Err("absolute data directory required".into());
        }
        Ok(root)
    }

    /// The caller supplies the installation's per-user local data directory.
    pub fn new(root: &Path, company: u64) -> Result<Self> {
        if !root.is_absolute() {
            return Err("absolute data directory required".into());
        }
        let dir = root
            .join("Shoppi")
            .join("companies")
            .join(company.to_string());
        fs::create_dir_all(&dir)?;
        let dir = dir.canonicalize()?;
        let exe = std::env::current_exe()?.canonicalize()?;
        if dir.starts_with(exe.parent().ok_or("missing package directory")?) {
            return Err("company data inside package".into());
        }
        Ok(Self(dir.join("books.db"), Default::default()))
    }

    /// Return the new key to the caller for custody outside the database.
    fn create(&self) -> Result<(Connection, Key)> {
        let mut key = [0; 32];
        getrandom::getrandom(&mut key).map_err(|_| "company key generation failed")?;
        Ok((self.initialize(&key, UPGRADE)?, key))
    }

    fn initialize(&self, key: &Key, version_sql: &str) -> Result<Connection> {
        require_cipher()?;
        fs::File::create_new(&self.0)?;
        let mut db = connect(&self.0, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction()?;
        tx.execute_batch(BASE)?;
        tx.execute_batch(version_sql)?;
        tx.commit()?;
        Ok(db)
    }

    fn open(&self, key: &Key) -> Result<Connection> {
        self.open_with(key, || {})
    }

    fn open_with(&self, key: &Key, before_commit: impl FnOnce()) -> Result<Connection> {
        require_cipher()?;
        let mut db = connect(&self.0, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        match version(&db)? {
            2 => return Ok(db),
            1 => (),
            _ => return Err("unsupported company version".into()),
        }
        // Closing another descriptor can release POSIX locks. Keep it through commit.
        let mut source = fs::File::open(&self.0)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
        let mode: String = tx.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        if tx.table_exists(None, "tally_batches")?
            && tx
                .prepare("SELECT 1 FROM tally_batches WHERE NOT committed")?
                .exists([])?
        {
            return Err("Finish or abort Tally staging before upgrading".into());
        }
        if mode != "delete" || version(&tx)? != 1 {
            return Err("expected stable rollback-journal store".into());
        }
        // No writes yet: the locked main file contains every committed page.
        // A pre-existing copy signals an unfinished attempt. Never truncate it.
        let path = self.0.with_extension("v1");
        let mut output = fs::File::create_new(&path)?;
        std::io::copy(&mut source, &mut output)?;
        output.sync_all()?;
        drop(output);
        #[cfg(unix)]
        fs::File::open(path.parent().ok_or("missing directory")?)?.sync_all()?;
        let copy = connect(&path, key, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if version(&copy)? != 1 {
            return Err("invalid safety copy".into());
        }
        validate(&copy)?;
        tx.execute_batch(UPGRADE)?;
        validate(&tx)?;
        before_commit();
        tx.commit()?;
        Ok(db)
    }
}

fn validate(db: &Connection) -> Result<()> {
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if integrity != "ok" || db.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err("invalid company data".into());
    }
    Ok(())
}

fn require_cipher() -> Result<()> {
    let db = Connection::open_in_memory()?;
    let cipher: String = db.query_row("PRAGMA cipher_version", [], |r| r.get(0))?;
    if cipher.is_empty() {
        return Err("SQLCipher required".into());
    }
    Ok(())
}

fn connect(path: &Path, key: &Key, flags: OpenFlags) -> Result<Connection> {
    let db = Connection::open_with_flags(path, flags)?;
    db.pragma_update(None, "key", format!("x'{}'", key_hex(key)))?;
    // SQLCipher initializes its default warning level when the key is set.
    db.execute_batch("PRAGMA cipher_log_level=NONE;")?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    if db.query_row("PRAGMA temp_store", [], |r| r.get::<_, i32>(0))? != 2 {
        return Err("memory temporary storage required".into());
    }
    Ok(db)
}

fn key_hex(key: &Key) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn version(db: &Connection) -> Result<i32> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

pub fn probe(action: &str) -> Result<()> {
    let root = std::env::current_dir()?.canonicalize()?;
    let local = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "XDG_DATA_HOME"
    };
    if PathBuf::from(std::env::var_os(local).ok_or("missing fixture root")?).canonicalize()? != root
    {
        return Err("isolated fixture directory required".into());
    }
    match action {
        #[cfg(feature = "rune")]
        "store-package-init" | "store-package-verify" => {
            return credentials::sales::package_probe(&root, action);
        }
        "store-hold-neighbor" => {
            use std::io::Write;
            let _session = Store::local(11)?.unlock(("neighbor", "synthetic neighbor"))?;
            println!("ready");
            std::io::stdout().flush()?;
            std::io::stdin().read_line(&mut String::new())?;
            return Ok(());
        }
        "store-open-neighbor" => {
            return Store::local(11)?
                .unlock(("neighbor", "synthetic neighbor"))
                .map(drop);
        }
        "store-sale-restore" => {
            return Store::restore(
                &root,
                10,
                credentials::sales::OWNER,
                &root.join("saved.shoppi"),
            );
        }
        "store-sale-neighbor" => {
            return Store::local(11)?
                .setup(("neighbor", "synthetic neighbor"))
                .map(drop);
        }
        _ => {}
    }
    let store = Store::local(10)?;
    let key = &[10; 32];
    match action {
        action if action.starts_with("store-sale-") => credentials::sale_probe(&store, action)?,
        "store-old" | "store-future" => {
            let db = store.initialize(key, "PRAGMA user_version=1;")?;
            db.execute_batch(
                "INSERT INTO invoices VALUES ('shop','synthetic-invoice-10',999999999999999);
                 INSERT INTO invoice_items VALUES ('shop','line','synthetic-invoice-10',
                     '12345678901234567890.00100');",
            )?;
            if action == "store-future" {
                db.execute_batch("PRAGMA user_version=3;")?;
            }
        }
        "store-interrupt" => {
            store.open_with(key, || std::process::exit(42))?;
        }
        "store-open" => {
            reconcile(&store.open(key)?, 2)?;
            let copy = connect(
                &store.0.with_extension("v1"),
                key,
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            reconcile(&copy, 1)?;
        }
        "store-create" => drop(store.create()?),
        "store-private" => check_privacy(&root)?,
        _ => return Err("unknown store action".into()),
    }
    Ok(())
}

fn check_privacy(root: &Path) -> Result<()> {
    let stores = [Store::local(11)?, Store::local(12)?];
    let markers = ["private-invoice-11-58921", "private-invoice-12-13579"];
    let mut keys = [[0; 32]; 2];
    for (i, store) in stores.iter().enumerate() {
        let (db, key) = store.create()?;
        keys[i] = key;
        db.execute("INSERT INTO invoices VALUES ('shop',?,100)", [markers[i]])?;
    }
    if keys[0] == keys[1] || stores[0].0 == stores[1].0 {
        return Err("company isolation failed".into());
    }
    let hex = keys.each_ref().map(key_hex);
    let forbidden = [
        markers[0].as_bytes(),
        markers[1].as_bytes(),
        &keys[0],
        &keys[1],
        hex[0].as_bytes(),
        hex[1].as_bytes(),
        b"SQLite format 3",
    ];
    for (i, store) in stores.iter().enumerate() {
        let before = fs::read(&store.0)?;
        if store.open(&keys[1 - i]).is_ok() || fs::read(&store.0)? != before {
            return Err("cross-company access".into());
        }
        let mut db = store.open(&keys[i])?;
        db.execute_batch("CREATE TEMP TABLE scratch AS SELECT id FROM invoices;")?;
        let ids = db
            .prepare("SELECT id FROM scratch")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if ids != [markers[i]] {
            return Err("unexpected private records".into());
        }
        let tx = db.transaction()?;
        tx.execute("UPDATE invoices SET grand_total=200", [])?;
        if store.0.with_extension("db-journal").metadata()?.len() <= 512 {
            return Err("missing live journal".into());
        }
        scan_files(root, &forbidden)?;
        tx.rollback()?;
    }
    scan_files(root, &forbidden)
}

fn scan_files(dir: &Path, forbidden: &[&[u8]]) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            scan_files(&entry.path(), forbidden)?;
        } else {
            let bytes = fs::read(entry.path())?;
            if forbidden
                .iter()
                .any(|s| bytes.windows(s.len()).any(|w| w == *s))
            {
                return Err("private content on disk".into());
            }
        }
    }
    Ok(())
}

fn reconcile(db: &Connection, expected: i32) -> Result<()> {
    let matches: bool = db.query_row(
        "SELECT (SELECT count(*) FROM invoices)=1 AND (SELECT count(*) FROM invoice_items)=1
         AND EXISTS(SELECT 1 FROM invoices i JOIN invoice_items l
         ON i.company_id=l.company_id AND i.id=l.invoice_id
         WHERE i.company_id='shop' AND i.id='synthetic-invoice-10' AND l.id='line'
         AND i.grand_total=999999999999999 AND l.quantity='12345678901234567890.00100')",
        [],
        |r| r.get(0),
    )?;
    if !matches || version(db)? != expected {
        return Err("fixture mismatch".into());
    }
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
mod tests {
    use super::*;

    #[test]
    fn reopen_requires_the_company_key() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shoppi-{}", std::process::id()));
        let store = Store::new(&root, 1)?;
        let (db, key) = store.create()?;
        drop(db);
        assert!(store.create().is_err());
        assert!(store.open(&[2; 32]).is_err());
        let db = store.open(&key)?;
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
            2
        );
        drop(db);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
