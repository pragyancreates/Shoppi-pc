//! Disposable packaging proof. These fixed inputs are never company keys.
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{error::Error, fs, path::Path};

const BOOK: &str = "synthetic.db";
const MARKER: &str = "SHOPPI-06-SYNTHETIC-INVOICE-81492";

pub fn probe() -> i32 {
    match exercise() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Synthetic book check failed: {error}");
            1
        }
    }
}

fn exercise() -> Result<i32, Box<dyn Error>> {
    let action = std::env::args().nth(2).ok_or("missing action")?;
    // Ordinary SQLite silently ignores PRAGMA key. Check before touching disk.
    let engine = Connection::open_in_memory()?;
    let mut versions = engine.prepare("PRAGMA cipher_version")?;
    let mut rows = versions.query([])?;
    let Some(row) = rows.next()? else {
        return Ok(20);
    };
    let version: String = row.get(0)?;
    if version.is_empty() {
        return Ok(20);
    }
    println!("SQLCipher {version}");

    let flags = match action.as_str() {
        "create" => {
            fs::File::create_new(BOOK)?;
            OpenFlags::SQLITE_OPEN_READ_WRITE
        }
        "read" | "wrong" => OpenFlags::SQLITE_OPEN_READ_ONLY,
        _ => return Err("unknown action".into()),
    };
    let mut db = Connection::open_with_flags(BOOK, flags)?;
    let key = if action == "wrong" { "invalid" } else { "fixture-06" };
    db.pragma_update(None, "key", key)?;
    let schema = db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get::<_, i64>(0));
    if action == "wrong" {
        return match schema {
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::NotADatabase) => Ok(21),
            _ => Err("expected SQLCipher to reject wrong key".into()),
        };
    }
    schema?;
    if action == "create" {
        db.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE invoices(note TEXT);")?;
        db.execute("INSERT INTO invoices VALUES (?)", [MARKER])?;
        db.execute_batch("PRAGMA temp_store=MEMORY; CREATE TEMP TABLE scratch AS SELECT * FROM invoices;")?;
        let storage: i32 = db.query_row("PRAGMA temp_store", [], |r| r.get(0))?;
        let temporary: String = db.query_row("SELECT note FROM scratch", [], |r| r.get(0))?;
        if storage != 2 || temporary != MARKER {
            return Err("temporary invoice must stay in memory".into());
        }
        let transaction = db.transaction()?;
        transaction.execute("UPDATE invoices SET note='changed'", [])?;
        // The rollback journal contains the original invoice page until rollback.
        let journal = Path::new("synthetic.db-journal");
        if journal.metadata()?.len() <= 512 {
            return Err("missing journal page".into());
        }
        for entry in fs::read_dir(".")? {
            let data = fs::read(entry?.path())?;
            if data.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()) {
                return Err("plaintext invoice on disk".into());
            }
        }
        println!("Checked database, live rollback journal and memory temp table");
        transaction.rollback()?;
    }
    let note: String = db.query_row("SELECT note FROM invoices", [], |r| r.get(0))?;
    if note != MARKER {
        return Err("invoice mismatch".into());
    }
    Ok(0)
}
