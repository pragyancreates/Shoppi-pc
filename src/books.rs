//! Disposable packaging proof. These fixed inputs are never company keys.
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{error::Error, fs, path::Path};

const BOOK: &str = "synthetic.db";
const MARKER: &str = "SHOPPI-06-SYNTHETIC-INVOICE-81492";

pub fn probe() -> i32 {
    match exercise() {
        Ok(code) => code,
        Err(_) => {
            eprintln!("Synthetic book check failed");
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
    if action.starts_with("store-") {
        return crate::store::probe(&action).map(|()| 0);
    }

    let flags = match action.as_str() {
        "create" | "init" => {
            fs::File::create_new(BOOK)?;
            OpenFlags::SQLITE_OPEN_READ_WRITE
        }
        "read" | "wrong" => OpenFlags::SQLITE_OPEN_READ_ONLY,
        "after-sale" | "before-commit" | "after-commit" | "export" => {
            // Recovery of a hot journal requires write access even for export.
            OpenFlags::SQLITE_OPEN_READ_WRITE
        }
        _ => return Err("unknown action".into()),
    };
    let mut db = Connection::open_with_flags(BOOK, flags)?;
    db.execute_batch("PRAGMA cipher_log_level=NONE;")?;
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
    if !matches!(action.as_str(), "create" | "read") {
        return transfer(&mut db, &action);
    }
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

// Single synthetic pair only. PostgreSQL emits canonical text for each typed
// column; TEXT affinity avoids SQLite silently converting decimals to REAL.
fn transfer(db: &mut Connection, action: &str) -> Result<i32, Box<dyn Error>> {
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    if action == "init" {
        db.execute_batch(
            "PRAGMA journal_mode=DELETE;
             CREATE TABLE sale(
                company TEXT, id TEXT, buyer TEXT NOT NULL, amount TEXT NOT NULL,
                day TEXT NOT NULL, created TEXT NOT NULL, lines TEXT NOT NULL,
                note TEXT, PRIMARY KEY(company,id)) STRICT;
             CREATE TABLE allocation(
                company TEXT, id TEXT, invoice TEXT NOT NULL, paid TEXT NOT NULL,
                PRIMARY KEY(company,id), FOREIGN KEY(company,invoice) REFERENCES sale) STRICT;",
        )?;
        return Ok(0);
    }
    if action == "export" {
        let counts: (i64, i64) = db.query_row(
            "SELECT (SELECT count(*) FROM sale), (SELECT count(*) FROM allocation)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        match counts {
            (0, 0) => return Ok(0),
            (1, 1) => (),
            _ => return Err("partial or duplicate effects".into()),
        }
        let values = db.query_row(
            "SELECT s.company,s.id,s.buyer,s.amount,s.day,s.created,s.lines,s.note,
                    a.company,a.id,a.invoice,a.paid
             FROM sale s JOIN allocation a ON s.company=a.company AND s.id=a.invoice",
            [],
            |row| {
                (0..12)
                    .map(|i| row.get::<_, Option<String>>(i).map(|v| v.unwrap_or_else(|| r"\N".into())))
                    .collect::<rusqlite::Result<Vec<_>>>()
            },
        )?;
        println!("{}", values.join("|"));
        return Ok(0);
    }

    let input = std::io::read_to_string(std::io::stdin())?;
    let fields: Vec<_> = input.trim_end().split('|').collect();
    if fields.len() != 12 || fields[7] != r"\N" {
        return Err("expected synthetic pair with null note".into());
    }
    let tx = db.transaction()?;
    tx.execute("INSERT INTO sale VALUES (?,?,?,?,?,?,?,NULL)", rusqlite::params_from_iter(&fields[..7]))?;
    if action == "after-sale" {
        std::process::exit(42);
    }
    tx.execute("INSERT INTO allocation VALUES (?,?,?,?)", rusqlite::params_from_iter(&fields[8..]))?;
    if action == "before-commit" {
        // Force dirty pages out before bypassing transaction destructors.
        tx.cache_flush()?;
        std::process::exit(42);
    }
    tx.commit()?;
    std::process::exit(42);
}
