use super::super::sales::text_id;
use super::{Operation, Result, Session, checkout::DraftLine};
use rusqlite::{OptionalExtension, params};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Buyer {
    Existing {
        id: String,
        label: String,
    },
    New {
        name: String,
        phone: String,
        village: String,
    },
}

impl Buyer {
    pub fn label(&self) -> &str {
        match self {
            Self::Existing { label, .. } => label,
            Self::New { name, .. } => name,
        }
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub submission: [u8; 16],
    pub fields: [String; 11],
    pub buyer: Option<Buyer>,
    pub created: Option<String>,
    pub lines: Vec<DraftLine>,
    pub counter: bool,
    pub payment: String,
    pub profile: Option<String>,
    pub contact: [String; 3],
    // Omit empty additions to preserve the serialized identity of older submissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<InvoiceEntry>,
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InvoiceEntry {
    pub phone: String,
    pub gstin: String,
    pub address: String,
    pub terms: String,
    pub scan: String,
    pub model: String,
    pub hsn: String,
    pub rate: String,
    pub gst: String,
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn interrupted_save_and_idle_lock_keep_only_the_cashiers_last_commit() -> Result<()> {
    use super::super::{Role, StaffChange, Store, uuid};
    use std::{process::Command, time::Duration};
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    if let Some(root) = std::env::var_os("SHOPPI_DRAFT_CRASH_ROOT") {
        let session = Store::new(std::path::Path::new(&root), 10)?.unlock(owner)?;
        let mut draft = session.recover(10)?.ok_or("missing")?;
        draft.fields[3] = "uncommitted".into();
        session.write_draft(10, &draft, || std::process::exit(71))?;
        return Err("expected exit".into());
    }
    let root = std::env::temp_dir().join(text_id(uuid()?));
    let store = Store::new(&root, 10)?;
    store.setup(owner)?;
    let mut session = store.unlock(owner)?;
    session.manage(10, StaffChange::Create(clerk, Role::Inventor))?;
    session.set_timeout(10, 5)?;
    session.lock_if_idle(Duration::ZERO, true);
    let mut draft = Draft {
        submission: uuid()?,
        ..Draft::default()
    };
    draft.fields[3] = "Desk 茶".into();
    for name in ["First", "Second"] {
        draft.lines.push(DraftLine {
            product: super::Item {
                name: name.into(),
                ..Default::default()
            },
            units: 1,
            discount: None,
            note: String::new(),
            serials: vec![],
        });
    }
    assert!(session.autosave(11, &draft).is_err());
    session.autosave(10, &draft)?;
    assert!(session.lock_if_idle(Duration::from_secs(300), false));
    assert!(session.recover(10).is_err());
    let status = Command::new(std::env::current_exe()?)
        .arg("interrupted_save_and_idle_lock_keep_only_the_cashiers_last_commit")
        .env("SHOPPI_DRAFT_CRASH_ROOT", &root)
        .status()?;
    assert_eq!(status.code(), Some(71));
    let other = store.unlock(clerk)?;
    assert!(other.recover(10)?.is_none());
    assert!(other.discard(10, draft.submission).is_err());
    other.autosave(
        10,
        &Draft {
            submission: uuid()?,
            ..Draft::default()
        },
    )?;
    drop(other);
    store.change_password(owner, "replacement synthetic")?;
    let owner = ("owner", "replacement synthetic");
    let session = store.unlock(owner)?;
    assert!(session.recover(11).is_err());
    assert_eq!(
        serde_json::to_vec(&session.recover(10)?.unwrap())?,
        serde_json::to_vec(&draft)?
    );
    session.manage(10, StaffChange::Remove("clerk"))?;
    session.manage(10, StaffChange::Create(clerk, Role::Inventor))?;
    assert!(store.unlock(clerk)?.recover(10)?.is_none());
    session.discard(10, draft.submission)?;
    drop(session);
    let session = store.unlock(owner)?;
    assert!(session.recover(10)?.is_none());
    assert_eq!(session.invoice_count(10)?, 0);
    assert_eq!(session.draft_defaults(10)?.1, 1);
    Ok(())
}

// A reused login name must not inherit the former account's draft.
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS invoice_drafts(
    company TEXT, account BLOB, submission TEXT NOT NULL, body BLOB NOT NULL,
    PRIMARY KEY(company,account), UNIQUE(company,submission)) STRICT;";

impl Session {
    pub fn autosave(&self, id: u64, draft: &Draft) -> Result<()> {
        self.write_draft(id, draft, || {})
    }

    fn write_draft(&self, id: u64, draft: &Draft, before_commit: impl FnOnce()) -> Result<()> {
        let a = self.authorize(id, Operation::Billing)?;
        let tx = rusqlite::Transaction::new_unchecked(
            &a.books,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        tx.execute_batch(SCHEMA)?;
        let key = text_id(draft.submission);
        if draft.submission == [0; 16]
            || (tx.table_exists(None, "deleted_invoices")?
                && tx
                    .prepare("SELECT 1 FROM deleted_invoices WHERE company=? AND invoice=?")?
                    .exists((&a.slots.company, &key))?)
            || tx
                .prepare("SELECT 1 FROM invoices WHERE company_id=? AND id=?")?
                .exists((&a.slots.company, &key))?
        {
            return Err("Invalid or posted submission".into());
        }
        if tx.execute(
            "INSERT INTO invoice_drafts VALUES(?,?,?,?)
            ON CONFLICT(company,account) DO UPDATE SET body=excluded.body
            WHERE invoice_drafts.submission=excluded.submission",
            params![
                a.slots.company,
                a.account.as_slice(),
                key,
                serde_json::to_vec(draft)?
            ],
        )? != 1
        {
            return Err("Recover your existing draft first".into());
        }
        before_commit();
        tx.commit()?;
        Ok(())
    }

    pub fn recover(&self, id: u64) -> Result<Option<Draft>> {
        let a = self.authorize(id, Operation::Billing)?;
        if !a.books.table_exists(None, "invoice_drafts")? {
            return Ok(None);
        }
        let body: Option<Vec<u8>> = a
            .books
            .query_row(
                "SELECT body FROM invoice_drafts WHERE company=? AND account=?",
                params![a.slots.company, a.account.as_slice()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(body
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()?)
    }

    pub fn discard(&self, id: u64, submission: [u8; 16]) -> Result<()> {
        let a = self.authorize(id, Operation::Billing)?;
        if a.books.execute(
            "DELETE FROM invoice_drafts WHERE company=? AND account=? AND submission=?",
            params![a.slots.company, a.account.as_slice(), text_id(submission)],
        )? != 1
        {
            return Err("Draft unavailable".into());
        }
        Ok(())
    }
}
