use super::{Connection, DENIED, Key, Login, Result, Slots, Store, Zeroizing, params};
use crate::store::{connect, validate, version};
use crypto_box::{PublicKey, SecretKey};
use rusqlite::OpenFlags;
use sha2::{Digest, Sha256};

// Hash the entire owner-held seed so even changes to bits discarded by
// Curve25519 scalar clamping produce a different recipient.
pub(super) fn identity(seed: &Key) -> SecretKey {
    SecretKey::from(<Key>::from(Sha256::digest(seed)))
}

pub(super) fn recipient(db: &Connection, company: &str, owner: &str) -> Result<Option<Key>> {
    if !db.table_exists(None, "recovery_recipient")? {
        return Ok(None); // Pre-recovery books have no owner-held seed.
    }
    Ok(Some(db.query_row(
        "SELECT public FROM recovery_recipient WHERE company=? AND owner=?
         AND (SELECT count(*) FROM recovery_recipient)=1",
        params![company, owner], |row| row.get(0),
    )?))
}

impl Slots {
    pub(super) fn install_recovery(
        &self, books: &Connection, owner: &str, public: Key, key: &Key,
    ) -> Result<()> {
        books.execute_batch(
            "CREATE TABLE recovery_recipient(company TEXT, owner TEXT, public BLOB) STRICT;",
        )?;
        books.execute("INSERT INTO recovery_recipient VALUES (?,?,?)",
            params![self.company, owner, public])?;
        self.db.execute_batch(
            "CREATE TABLE recovery(staged INTEGER PRIMARY KEY, sealed BLOB NOT NULL) STRICT;",
        )?;
        self.seal(public, key, false)
    }

    pub(super) fn seal(&self, public: Key, key: &Key, staged: bool) -> Result<()> {
        let sealed = PublicKey::from(public)
            .seal(&mut rand_core::OsRng, key)
            .map_err(|_| DENIED)?;
        self.db.execute("INSERT INTO recovery VALUES (?,?)", params![staged, sealed])?;
        Ok(())
    }
}

impl Store {
    pub fn recover(&self, seed: &Key, (owner, password): Login) -> Result<()> {
        crate::store::require_cipher()?;
        if password.trim().is_empty() || !self.0.is_file() {
            return Err(DENIED.into());
        }
        let slots = self.slots(false, true)?;
        let secret = identity(seed);
        for staged in [false, true] {
            let Ok(sealed) = slots.db.query_row(
                "SELECT sealed FROM recovery WHERE staged=?", [staged],
                |row| row.get::<_, [u8; 80]>(0),
            ) else { continue };
            let Ok(plain) = secret.unseal(&sealed) else { continue };
            let plain = Zeroizing::new(plain);
            let key: &Key = plain.as_slice().try_into().map_err(|_| DENIED)?;
            // Never migrate or recreate books while deciding which generation won.
            let Ok(db) = connect(&self.0, key, OpenFlags::SQLITE_OPEN_READ_ONLY)
                else { continue };
            if version(&db).ok() != Some(2) {
                continue;
            }
            validate(&db)?;
            if recipient(&db, &slots.company, owner)? != Some(*secret.public_key().as_bytes()) {
                return Err(DENIED.into());
            }
            let tx = slots.db.unchecked_transaction()?;
            if tx.execute("DELETE FROM slots WHERE name=? AND staged=? AND owner=1",
                params![owner, staged])? != 1 {
                return Err(DENIED.into());
            }
            slots.insert((owner, password), super::Access::Owner, key, staged)?;
            tx.commit()?;
            return Ok(());
        }
        Err(DENIED.into())
    }
}
