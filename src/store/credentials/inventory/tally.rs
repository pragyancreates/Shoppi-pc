use super::*;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn staged_payload_matches_original_json_and_rejects_stale_changes() -> Result<()> {
    use sha2::{Digest, Sha256};
    let root = std::env::temp_dir().join(new_id()?);
    let store = super::super::Store::new(&root, 81)?;
    let owner = ("owner", "synthetic owner");
    store.setup(owner)?;
    let (master, day, sale) = historical_files(&root)?;
    std::fs::write(&day, sale)?;
    let s = store.unlock(owner)?;
    let mut b = s.review_xml(81, &[master, day])?;
    b.warnings.push("Tea 茶\n\"".repeat(16_384));
    let original = serde_json::to_vec(&b)?;
    s.stage_import(81, &b)?;
    let db = &s.authorize(81, Operation::Tally)?.books;
    let (payload, digest): (Vec<u8>, Vec<u8>) = db.query_row(
        "SELECT payload,digest FROM tally_batches", [], |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(payload, original);
    assert_eq!(digest, Sha256::digest(&original).to_vec());
    assert_eq!(serde_json::to_vec(&s.staged(81)?.unwrap())?, original);
    b.skipped += 1;
    assert!(s.abort_import(81, &b).is_err());
    assert!(s.commit_import(81, &b).is_err());
    b.skipped -= 1;
    // A matching stored digest alone must not permit changed bytes, a
    // truncated body, or trailing data (including legal JSON whitespace).
    let mut changed = original.clone();
    changed[8192] ^= 1;
    for bad in [changed, original[..original.len()-1].to_vec(), [original.as_slice(), b" "].concat()] {
        db.execute("UPDATE tally_batches SET payload=?", [bad])?;
        assert!(s.commit_import(81, &b).is_err());
        assert!(s.has_stage(81)?);
    }
    db.execute("UPDATE tally_batches SET payload=?", [&original])?;
    s.commit_import(81, &b)?;
    assert!(!s.has_stage(81)?);
    assert!(s.commit_import(81, &b).is_err());
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn reviewed_history_survives_exit_and_never_moves_opening_stock() -> Result<()> {
    imported_fixture().map(|_| ())
}

#[cfg(all(test, feature = "encrypted"))]
pub fn imported_fixture() -> Result<(history::Invoice, accounts::Entry, accounts::Entry)> {
    let owner = ("owner", "synthetic owner");
    if let Some(root) = std::env::var_os("SHOPPI_TALLY_PROBE") {
        let store = super::super::Store::new(Path::new(&root), 81)?;
        let s = store.unlock(owner)?;
        s.commit_import(81, &s.staged(81)?.ok_or("Missing stage")?)?;
        return Err("Expected interruption".into());
    }
    let root = std::env::temp_dir().join(new_id()?);
    let store = super::super::Store::new(&root, 81)?;
    store.setup(owner)?;
    let clerk = ("clerk", "synthetic clerk");
    store.enroll(owner, clerk)?;
    let (master, day, sale) = historical_files(&root)?;
    let more = root.join("More.xml");
    std::fs::write(&day, sale)?;
    std::fs::write(
        &more,
        format!(
            "<ENVELOPE>{}<VOUCHER VCHTYPE=\"Purchase\"><GUID>P</GUID><DATE>20240101</DATE><VOUCHERNUMBER>P/1</VOUCHERNUMBER><PARTYLEDGERNAME>Mill</PARTYLEDGERNAME><NARRATION>Tea shipment</NARRATION><AMOUNT>25</AMOUNT></VOUCHER><VOUCHER VCHTYPE=\"Receipt\"><GUID>R</GUID><VOUCHERNUMBER>R/1</VOUCHERNUMBER><DATE>20231231</DATE><PARTYLEDGERNAME>North</PARTYLEDGERNAME><AMOUNT>15</AMOUNT></VOUCHER></ENVELOPE>",
            "<VOUCHER><ISCANCELLED>Yes</ISCANCELLED></VOUCHER>".repeat(10000)
        ),
    )?;
    let utf16: Vec<u8> = std::iter::once(0xfeff)
        .chain(sale.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let paths = [master, day, more];
    let staff = store.unlock(clerk)?;
    assert!(staff.review_xml(81, &paths).is_err());
    assert!(staff.staged(81).is_err());
    drop(staff);
    let s = store.unlock(owner)?;
    assert!(s.review_xml(81, &paths[..1]).is_err());
    drop(s.begin_xml(81, paths.to_vec())?);
    assert!(!s.has_stage(81)?);
    assert!(s.review_xml(82, &paths).is_err());
    std::fs::write(&paths[1], sale.replace("117.50", "118.50"))?;
    let invalid = s.review_xml(81, &paths)?;
    assert!(!invalid.errors.is_empty());
    assert!(s.stage_import(81, &invalid).is_err());
    std::fs::write(&paths[1], utf16)?;
    let bundle = s.review_xml(81, &paths)?;
    assert_eq!(bundle.skipped, 10000);
    assert!(bundle.errors.is_empty());
    assert_eq!(bundle.items["Tea"].cost, 2500);
    assert_eq!(bundle.items["Tea"].hsn, "0902");
    assert_eq!(bundle.items["Tea"].opening, 5);
    let race = super::super::Store::new(&root, 82)?;
    race.setup(owner)?;
    let other = race.unlock(owner)?;
    assert!(other.stage_import(82, &bundle).is_err());
    let pending = other.review_xml(82, &paths)?;
    other.stage_import(82, &pending)?;
    other.save_supplier(82, "", "New vendor", "")?;
    assert!(other.commit_import(82, &pending).is_err());
    assert!(other.has_stage(82)?);
    other.abort_import(82, &pending)?;
    drop(other);
    s.stage_import(81, &bundle)?;
    s.abort_import(81, &bundle)?;
    assert!(s.staged(81)?.is_none());
    s.stage_import(81, &bundle)?;
    drop(s);
    let status = std::process::Command::new(std::env::current_exe()?)
        .arg("reviewed_history_survives_exit")
        .env("SHOPPI_TALLY_PROBE", &root)
        .status()?;
    assert_eq!(status.code(), Some(83));
    let s = store.unlock(owner)?;
    assert!(s.daybook(81, ("", ""), "", "")?.rows.is_empty());
    let staged = s.staged(81)?.ok_or("Missing bundle")?;
    s.commit_import(81, &staged)?;
    assert!(s.commit_import(81, &staged).is_err());
    assert!(s.stage_import(81, &bundle).is_err());
    drop(s);
    let s = store.unlock(owner)?;
    let book = s.daybook(81, ("", ""), "", "")?;
    assert_eq!(book.rows.len(), 3);
    assert!(s.reverse_payment(81, &book.rows[2].key).is_err());
    assert_eq!((book.debit, book.credit), (11750, 4000));
    let key = &book.rows[0].key;
    let invoice = s.invoice(81, key)?;
    assert_eq!(invoice.header.date, "2024-01-02");
    assert_eq!(invoice.header.due, 0);
    assert_eq!(s.customers(81, "North")?[0].due, 0);
    assert_eq!(invoice.received, 11750);
    assert_eq!(invoice.tax, [10000, 0, 0, 1800]);
    assert_eq!(invoice.payment, "Paid · Tally");
    assert!(s.cancel_order(81, "P/1", 1).is_err());
    let mill = s.save_supplier(81, "", "Mill", "")?;
    let history = s.supplier_history(81, &mill)?;
    assert_eq!(history.total, 2500);
    assert_eq!(history.imports[0].number, "P/1");
    s.save_supplier(81, "", "MILL", "")?;
    assert!(s.supplier_history(81, &mill)?.imports.is_empty());
    assert!(s.has_stage(82).is_err());
    assert_eq!(invoice.lines[0].product.code, "0902");
    assert!(s.delete_invoice(81, key).is_err());
    let stock = s.dashboard(81)?;
    assert_eq!(stock.stock.len(), 2);
    for item in &stock.stock {
        let expected = if item.name == "Tea" { 5 } else { 0 };
        assert_eq!(item.units, expected);
        assert_eq!(
            s.history(81, &item.key)?.1,
            vec![("Opening".to_string(), expected)]
        );
    }
    let mut entries = book.rows.into_iter().skip(1);
    Ok((
        invoice,
        entries.next().ok_or("Missing purchase")?,
        entries.next().ok_or("Missing receipt")?,
    ))
}

#[derive(Default)]
struct Node {
    tag: String,
    value: String,
    children: Vec<Node>,
}
impl Node {
    fn field(&self, names: &[&str]) -> &str {
        for name in names {
            if let Some(v) = self
                .children
                .iter()
                .find(|n| n.tag == *name && !n.value.trim().is_empty())
            {
                return v.value.trim();
            }
        }
        ""
    }
    fn yes(&self, name: &str) -> bool {
        matches!(
            self.field(&[name]).to_ascii_lowercase().as_str(),
            "yes" | "true" | "1"
        )
    }
    fn hsn(&self) -> &str {
        let code = self.field(&["GSTHSNNAME", "HSNCODE", "HSN"]);
        if !code.is_empty() {
            return code;
        }
        self.children
            .iter()
            .map(Node::hsn)
            .find(|s| !s.is_empty())
            .unwrap_or("")
    }
}

// Tally exports can carry a UTF-16 BOM. Decode incrementally, including surrogate pairs.
struct Utf16<R> {
    input: R,
    little: bool,
    bytes: [u8; 4],
    pending: std::ops::Range<usize>,
}
impl<R: std::io::Read> Utf16<R> {
    fn unit(&mut self) -> std::io::Result<Option<u16>> {
        let mut b = [0; 2];
        if self.input.read(&mut b[..1])? == 0 {
            return Ok(None);
        }
        self.input.read_exact(&mut b[1..])?;
        Ok(Some(if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }))
    }
}
impl<R: std::io::Read> std::io::Read for Utf16<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut written = 0;
        while written < out.len() {
            if self.pending.is_empty() {
                let Some(first) = self.unit()? else { break };
                let next = if (0xd800..=0xdbff).contains(&first) {
                    self.unit()?
                } else {
                    None
                };
                let ch = char::decode_utf16(std::iter::once(first).chain(next))
                    .next()
                    .and_then(|r| r.ok())
                    .ok_or(std::io::ErrorKind::InvalidData)?;
                self.pending = 0..ch.encode_utf8(&mut self.bytes).len();
            }
            if let Some(i) = self.pending.next() {
                out[written] = self.bytes[i];
                written += 1
            }
        }
        Ok(written)
    }
}
fn scan(path: &Path, master: bool, stop: &AtomicBool, mut accept: impl FnMut(Node)) -> Result<()> {
    use quick_xml::{Reader, events::Event};
    let mut file = BufReader::new(std::fs::File::open(path)?);
    let start = file.fill_buf()?;
    let little = start.starts_with(&[0xff, 0xfe]);
    let input: Box<dyn BufRead> = if little || start.starts_with(&[0xfe, 0xff]) {
        file.consume(2);
        Box::new(BufReader::new(Utf16 {
            input: file,
            little,
            bytes: [0; 4],
            pending: 0..0,
        }))
    } else {
        Box::new(file)
    };
    let mut reader = Reader::from_reader(input);
    reader.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Node> = vec![];
    let (mut depth, mut roots, mut records) = (0usize, 0, 0);
    let mut buf = Vec::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        match reader.read_event_into(&mut buf)? {
            Event::Start(tag) => {
                let name = std::str::from_utf8(tag.local_name().as_ref())?.to_ascii_uppercase();
                if depth == 0 {
                    roots += 1
                }
                depth += 1;
                if depth > 96 || roots > 1 {
                    return Err("Invalid XML structure".into());
                }
                if !stack.is_empty() || matches!(name.as_str(), "STOCKITEM" | "LEDGER" | "VOUCHER")
                {
                    if stack.is_empty() && (name == "VOUCHER") == master {
                        return Err("Wrong file type".into());
                    }
                    let mut node = Node {
                        tag: name,
                        ..Default::default()
                    };
                    for a in tag.attributes() {
                        let a = a?;
                        let attr = std::str::from_utf8(a.key.as_ref())?.to_ascii_uppercase();
                        if matches!(attr.as_str(), "NAME" | "VCHTYPE" | "GUID") {
                            node.children.push(Node {
                                tag: attr,
                                value: a.unescape_value()?.into_owned(),
                                ..Default::default()
                            });
                        }
                    }
                    stack.push(node)
                }
            }
            Event::End(_) => {
                depth = depth.checked_sub(1).ok_or("Invalid XML")?;
                if let Some(node) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node)
                    } else {
                        records += 1;
                        accept(node)
                    }
                }
            }
            Event::Text(t) => {
                if let Some(node) = stack.last_mut() {
                    node.value.push_str(&t.decode()?)
                } else if depth == 0 && !t.decode()?.trim().is_empty() {
                    return Err("Invalid XML".into());
                }
            }
            Event::CData(t) => {
                if let Some(node) = stack.last_mut() {
                    node.value.push_str(&t.decode()?)
                }
            }
            Event::GeneralRef(r) => {
                if let Some(node) = stack.last_mut() {
                    node.value
                        .push_str(&quick_xml::escape::unescape(&format!("&{};", r.decode()?))?);
                }
            }
            Event::DocType(_) => return Err("DTD is unsupported".into()),
            Event::Eof => break,
            _ => {}
        }
        buf.clear()
    }
    if records == 0 || depth != 0 {
        return Err("Empty or incomplete XML".into());
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Default)]
pub struct Bundle {
    company: u64,
    items: BTreeMap<String, Product>,
    parties: BTreeMap<String, Party>,
    vouchers: Vec<Voucher>,
    pub skipped: usize,
    errors: Vec<String>,
    pub warnings: Vec<String>,
}
#[derive(Serialize, Deserialize, Default)]
struct Product {
    guid: String,
    hsn: String,
    opening: i64,
    cost: i64,
}
#[derive(Serialize, Deserialize)]
struct Party {
    guid: String,
    supplier: bool,
    phone: String,
}
#[derive(Serialize, Deserialize)]
struct Voucher {
    guid: String,
    number: String,
    day: String,
    kind: String,
    party: String,
    supply: String,
    detail: String,
    total: i64,
    tax: [i64; 3],
    adjust: i64,
    lines: Vec<Line>,
}
#[derive(Serialize, Deserialize)]
struct Line {
    name: String,
    hsn: String,
    units: i64,
    base: i64,
    rate: i64,
}

fn amount(raw: &str) -> Result<i64> {
    let token = raw
        .split([' ', '/', '%'])
        .next()
        .unwrap_or("")
        .replace(',', "");
    let digits = token.trim_start_matches(['+', '-']);
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || whole.len() > 12
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
        || frac.trim_end_matches('0').len() > 2
    {
        return Err("Invalid amount".into());
    }
    let n = whole.parse::<i64>()? * 100 + format!("{frac}00")[..2].parse::<i64>()?;
    Ok(if token.starts_with('-') || raw.ends_with(" Dr") {
        -n
    } else {
        n
    })
}
fn quantity(raw: &str) -> Result<i64> {
    let n = amount(raw)?;
    if n % 100 != 0 {
        return Err("Whole units required".into());
    }
    Ok(n / 100)
}
impl Bundle {
    pub fn errors(&self) -> &[String] {
        &self.errors
    }
    pub fn summary(&self) -> String {
        format!(
            "Items {} · Parties {} · Vouchers {} · Skipped {} · Blockers {}",
            self.items.len(),
            self.parties.len(),
            self.vouchers.len(),
            self.skipped,
            self.errors.len()
        )
    }
    pub fn details(&self) -> impl Iterator<Item = String> + '_ {
        let products = self.items.iter().map(|(name, p)| {
            format!(
                "{name} · HSN {} · opening {} · {}",
                p.hsn, p.opening, p.guid
            )
        });
        let parties = self.parties.iter().map(|(name, p)| {
            let role = if p.supplier { "Supplier" } else { "Customer" };
            format!("{role} · {name} · {}", p.guid)
        });
        products
            .chain(parties)
            .chain(self.vouchers.iter().map(Voucher::review))
    }
    fn master(&mut self, node: &Node) -> Result<()> {
        let name = node.field(&["NAME", "LEDGERNAME"]);
        let guid = node.field(&["GUID"]);
        if name.is_empty() || guid.is_empty() {
            return Err("Missing master identity".into());
        }
        if node.tag == "LEDGER" {
            let group = node.field(&["PARENT"]).to_lowercase();
            if group.contains("creditor") || group.contains("debtor") {
                if let Some(old) = self.parties.get(name)
                    && old.guid != guid
                {
                    return Err("Conflicting party".into());
                }
                self.parties.insert(
                    name.into(),
                    Party {
                        guid: guid.into(),
                        supplier: group.contains("creditor"),
                        phone: node.field(&["LEDGERPHONE", "LEDGERMOBILE", "PHONE"]).into(),
                    },
                );
            }
        } else {
            let item = self.items.entry(name.into()).or_default();
            if !item.guid.is_empty() && item.guid != guid {
                return Err("Conflicting item".into());
            }
            item.guid = guid.into();
            if !node.hsn().is_empty() {
                item.hsn = node.hsn().into()
            }
            let opening = node.field(&["OPENINGBALANCE"]);
            if !opening.is_empty() {
                item.opening = quantity(opening)?
            }
            if item.opening < 0 {
                return Err("Negative opening unsupported".into());
            }
            let cost = node.field(&["OPENINGRATE"]);
            if !cost.is_empty() {
                item.cost = amount(cost)?.abs()
            }
        }
        Ok(())
    }
    fn voucher(&mut self, n: &Node) -> Result<()> {
        if ["ISCANCELLED", "ISDELETED", "ISOPTIONAL"]
            .iter()
            .any(|f| n.yes(f))
        {
            self.skipped += 1;
            return Ok(());
        }
        let kind = n.field(&["VOUCHERTYPENAME", "VCHTYPE"]);
        let kind = accounts::TYPES
            .iter()
            .find(|t| kind.eq_ignore_ascii_case(t))
            .ok_or("Unsupported voucher")?;
        let guid = n.field(&["GUID"]);
        let number = n.field(&["VOUCHERNUMBER"]);
        let day =
            billing::normalize_date(n.field(&["DATE", "EFFECTIVEDATE"])).ok_or("Missing date")?;
        if guid.is_empty() || number.is_empty() {
            return Err("Missing voucher identity".into());
        }
        let mut party = n.field(&["PARTYLEDGERNAME", "PARTYNAME"]).to_string();
        let mut total = None;
        let mut tax = [0i64; 3];
        let mut adjust = 0i64;
        let mut lines = vec![];
        let mut notes = vec![n.field(&["NARRATION"]).to_string()];
        let sign = if *kind == "Purchase" { -1 } else { 1 };
        for child in &n.children {
            match child.tag.as_str() {
                "ALLINVENTORYENTRIES.LIST" | "INVENTORYENTRIES.LIST" => {
                    let name = child.field(&["STOCKITEMNAME", "ITEMNAME", "NAME"]);
                    let item = self.items.get(name).ok_or("Item missing from Master")?;
                    let units =
                        quantity(child.field(&["BILLEDQTY", "ACTUALQTY", "QUANTITY"]))?.abs();
                    if units == 0 {
                        return Err("Missing quantity".into());
                    }
                    let base = amount(child.field(&["AMOUNT"]))?.abs();
                    let hsn = if child.hsn().is_empty() {
                        &item.hsn
                    } else {
                        child.hsn()
                    };
                    if !matches!(hsn.len(), 2 | 4 | 6 | 8)
                        || !hsn.bytes().all(|b| b.is_ascii_digit())
                    {
                        self.warnings
                            .push(format!("{number} · {name} · unknown HSN {hsn}"))
                    }
                    let raw = child.field(&[
                        "GSTRATE",
                        "GSTEXPRATE",
                        "RATEOFGST",
                        "GSTPERCENTAGE",
                        "TAXRATE",
                    ]);
                    let rate = if raw.is_empty() || raw.eq_ignore_ascii_case("nil") {
                        0
                    } else {
                        amount(raw)?
                    };
                    if !(0..=10000).contains(&rate) {
                        return Err("Invalid tax rate".into());
                    }
                    if rate == 0 {
                        self.warnings
                            .push(format!("{number} · {name} · nil or unknown GST"))
                    }
                    if *kind != "Sales" {
                        notes.push(format!(
                            "{name} × {units} · HSN {hsn} · ₹{:.2}",
                            base as f64 / 100.
                        ));
                    }
                    lines.push(Line {
                        name: name.into(),
                        units,
                        hsn: hsn.into(),
                        base,
                        rate,
                    });
                }
                "LEDGERENTRIES.LIST" | "ALLLEDGERENTRIES.LIST" => {
                    let name = child.field(&["LEDGERNAME", "NAME"]);
                    let label = name.to_lowercase();
                    let value = amount(child.field(&["AMOUNT"]))?;
                    if child.yes("ISPARTYLEDGER")
                        || child.yes("ISPARTY")
                        || (!party.is_empty() && party == name)
                    {
                        if total.replace(value.abs()).is_some() {
                            return Err("Ambiguous party amount".into());
                        }
                        party = name.into()
                    } else if let Some(i) = ["cgst", "sgst", "igst"]
                        .iter()
                        .position(|head| label.contains(head))
                    {
                        tax[i] = tax[i].checked_add(value * sign).ok_or("Tax overflow")?
                    } else if !label.contains("sales") && !label.contains("purchase") {
                        adjust = adjust
                            .checked_add(value * sign)
                            .ok_or("Adjustment overflow")?;
                        notes.push(format!("{name} {:+.2}", (value * sign) as f64 / 100.))
                    }
                }
                _ => {}
            }
        }
        let total = match total {
            Some(t) => t,
            None => amount(n.field(&["AMOUNT", "TOTALAMOUNT"]))?.abs(),
        };
        if total <= 0 || tax.iter().any(|v| *v < 0) {
            return Err("Invalid totals".into());
        }
        if *kind == "Sales" && lines.is_empty() {
            return Err("Missing sale items".into());
        }
        if !lines.is_empty() {
            let base = lines.iter().map(|l| i128::from(l.base)).sum::<i128>();
            if base + tax.iter().map(|v| i128::from(*v)).sum::<i128>() > i128::from(i64::MAX) / 2 {
                return Err("Voucher overflow".into());
            }
            if base + i128::from(adjust) + tax.iter().map(|v| i128::from(*v)).sum::<i128>()
                != i128::from(total)
            {
                return Err("Voucher does not reconcile".into());
            }
        }
        let voucher = Voucher {
            guid: guid.into(),
            number: number.into(),
            day,
            kind: kind.to_string(),
            party,
            supply: n.field(&["PLACEOFSUPPLY", "STATENAME"]).to_owned(),
            detail: notes
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            total,
            tax,
            adjust,
            lines,
        };
        if voucher.kind == "Sales" {
            voucher.distribute()?;
        }
        self.vouchers.push(voucher);
        Ok(())
    }
}

const BATCHES:&str="CREATE TABLE IF NOT EXISTS tally_batches(
 company TEXT PRIMARY KEY,digest BLOB NOT NULL,payload BLOB NOT NULL,committed INTEGER NOT NULL,actor TEXT NOT NULL) STRICT;
 CREATE TABLE IF NOT EXISTS tally_sources(company TEXT,guid TEXT,record_id TEXT NOT NULL,kind TEXT NOT NULL,
 PRIMARY KEY(company,guid),FOREIGN KEY(company) REFERENCES tally_batches(company)) STRICT;";

fn empty(db: &Connection) -> Result<()> {
    for table in [
        "invoices",
        "stock_items",
        "suppliers",
        "buyer_profiles",
        "purchase_versions",
        "reference_vouchers",
        "deleted_invoices",
        "customer_receipts",
        "deliveries",
    ] {
        if db.table_exists(None, table)?
            && db
                .prepare(&format!("SELECT 1 FROM {table} LIMIT 1"))?
                .exists([])?
        {
            return Err("Use an empty company".into());
        }
    }
    Ok(())
}
pub struct Parsing {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<Option<Bundle>>>,
}
impl Drop for Parsing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
impl Parsing {
    pub fn pending(&self) -> bool {
        self.worker.as_ref().is_some_and(|j| !j.is_finished())
    }
}

impl Session {
    pub fn begin_xml(&self, id: u64, files: Vec<PathBuf>) -> Result<Parsing> {
        self.authorize(id, Operation::Tally)?;
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let worker =
            std::thread::Builder::new().spawn(move || parse_files(id, &files, &signal).ok())?;
        Ok(Parsing {
            stop,
            worker: Some(worker),
        })
    }
    pub fn finish_xml(&self, id: u64, mut parsing: Parsing) -> Result<Bundle> {
        self.authorize(id, Operation::Tally)?;
        let mut bundle = parsing
            .worker
            .take()
            .and_then(|j| j.join().ok())
            .flatten()
            .ok_or("Check local XML files")?;
        if bundle.company != id {
            return Err("Wrong company".into());
        }
        let mut dates = BTreeSet::new();
        for v in &bundle.vouchers {
            if dates.insert(&v.day) && self.validate_date(id, &v.day).is_err() {
                bundle.errors.push(format!("{} · invalid date", v.number))
            }
        }
        Ok(bundle)
    }
    #[cfg(test)]
    pub(super) fn review_xml(&self, id: u64, files: &[PathBuf]) -> Result<Bundle> {
        self.finish_xml(id, self.begin_xml(id, files.to_vec())?)
    }
}
fn parse_files(id: u64, files: &[PathBuf], stop: &AtomicBool) -> Result<Bundle> {
    if files.len() < 2 {
        return Err("Choose Master and DayBook XML".into());
    }
    let mut seen = BTreeSet::new();
    let mut bundle = Bundle {
        company: id,
        ..Default::default()
    };
    for (i, path) in files.iter().enumerate() {
        if !path.is_absolute()
            || path.to_string_lossy().replace('\\', "/").starts_with("//")
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
            || !path.is_file()
            || !seen.insert(path.canonicalize()?)
        {
            return Err("Choose distinct local XML files".into());
        }
        scan(path, i == 0, stop, |node| {
            let result = if i == 0 {
                bundle.master(&node)
            } else {
                bundle.voucher(&node)
            };
            if let Err(e) = result {
                bundle.errors.push(format!(
                    "File {} · {} · {}",
                    i + 1,
                    node.field(&["VOUCHERNUMBER", "NAME"]),
                    e
                ))
            }
        })
        .map_err(|_| "Invalid XML or unexpected file type")?;
    }
    let mut guids = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    for guid in bundle
        .items
        .values()
        .map(|p| &p.guid)
        .chain(bundle.parties.values().map(|p| &p.guid))
        .chain(bundle.vouchers.iter().map(|v| &v.guid))
    {
        if !guids.insert(guid) {
            bundle.errors.push("Duplicate source GUID".into())
        }
    }
    for v in &bundle.vouchers {
        if !numbers.insert((&v.kind, v.number.to_uppercase())) {
            bundle
                .errors
                .push(format!("{} · invalid date or duplicate number", v.number))
        }
    }
    if bundle.vouchers.is_empty() {
        bundle.errors.push("No importable vouchers".into())
    }
    Ok(bundle)
}
impl Session {
    pub fn has_stage(&self, id: u64) -> Result<bool> {
        let a = self.authorize(id, Operation::Tally)?;
        Ok(a.books.table_exists(None, "tally_batches")?
            && a.books
                .prepare("SELECT 1 FROM tally_batches WHERE company=? AND NOT committed")?
                .exists([&a.slots.company])?)
    }
    pub fn staged(&self, id: u64) -> Result<Option<Bundle>> {
        use rusqlite::OptionalExtension;
        let a = self.authorize(id, Operation::Tally)?;
        if !a.books.table_exists(None, "tally_batches")? {
            return Ok(None);
        }
        // Select the row and read its bytes in one snapshot. Loading payload
        // through query_row would keep a second full bundle while decoding.
        let tx = a.books.unchecked_transaction()?;
        let row: Option<i64> = tx.query_row(
            "SELECT rowid FROM tally_batches WHERE company=? AND NOT committed",
            [&a.slots.company],
            |r| r.get(0),
        ).optional()?;
        let Some(row) = row else { return Ok(None) };
        let blob = tx.blob_open("main", "tally_batches", "payload", row, true)?;
        let bundle = serde_json::from_reader(BufReader::new(blob))?;
        tx.commit()?;
        Ok(Some(bundle))
    }

    pub fn stage_import(&self, id: u64, b: &Bundle) -> Result<()> {
        let a = self.authorize(id, Operation::Tally)?;
        let tx = a.books.unchecked_transaction()?;
        empty(&tx)?;
        tx.execute_batch(BATCHES)?;
        // SQLite needs the exact size before opening a writable BLOB. Both
        // passes use the same canonical serialization of the immutable bundle.
        let (size, digest) = b.identity(id, None)?;
        let row = tx.query_row(
            "INSERT INTO tally_batches VALUES(?,?,?,0,?) RETURNING rowid",
            params![a.slots.company, digest, rusqlite::blob::ZeroBlob(size), a.name],
            |r| r.get(0),
        )?;
        let mut blob = tx.blob_open("main", "tally_batches", "payload", row, false)?;
        b.encode(&mut blob)?;
        blob.close()?;
        tx.commit()?;
        Ok(())
    }

    pub fn abort_import(&self, id: u64, b: &Bundle) -> Result<()> {
        let a = self.authorize(id, Operation::Tally)?;
        if a.books.execute(
            "DELETE FROM tally_batches WHERE company=? AND digest=? AND NOT committed",
            (&a.slots.company, b.identity(id, None)?.1),
        )? != 1
        {
            return Err("Stale bundle".into());
        }
        Ok(())
    }

    pub fn commit_import(&self, id: u64, b: &Bundle) -> Result<()> {
        use rusqlite::OptionalExtension;
        let a = self.authorize(id, Operation::Tally)?;
        let tx = a.books.unchecked_transaction()?;
        let c = &a.slots.company;
        let row = tx.query_row(
            "SELECT rowid FROM tally_batches WHERE company=? AND NOT committed",
            [c],
            |r| r.get(0),
        ).optional()?.ok_or("Stale bundle")?;
        let blob = tx.blob_open("main", "tally_batches", "payload", row, true)?;
        // Compare every byte, not just the digest. The BLOB handle closes
        // before we update its row, in the same transaction as publication.
        let (_, digest) = b.identity(id, Some(blob))?;
        if tx.execute(
            "UPDATE tally_batches SET committed=1,actor=?
             WHERE rowid=? AND company=? AND digest=? AND NOT committed",
            params![a.name, row, c, digest],
        )? != 1 {
            return Err("Stale bundle".into());
        }
        empty(&tx)?;
        b.publish(&tx, c)?;
        #[cfg(test)]
        if std::env::var_os("SHOPPI_TALLY_PROBE").is_some() {
            std::process::exit(83)
        }
        tx.commit()?;
        Ok(())
    }
}

struct Identity<'a> {
    digest: sha2::Sha256,
    size: i32,
    staged: Option<BufReader<rusqlite::blob::Blob<'a>>>,
}

impl Write for Identity<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        use sha2::Digest;
        self.size = i32::try_from(bytes.len()).ok()
            .and_then(|n| self.size.checked_add(n))
            .ok_or_else(|| io::Error::other("Import too large"))?;
        if let Some(staged) = &mut self.staged {
            let mut rest = bytes;
            while !rest.is_empty() {
                let chunk = staged.fill_buf()?;
                let n = chunk.len().min(rest.len());
                if n == 0 || chunk[..n] != rest[..n] {
                    return Err(io::Error::other("Stale bundle"));
                }
                staged.consume(n);
                rest = &rest[n..];
            }
        }
        self.digest.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Bundle {
    fn encode(&self, output: impl Write) -> Result<()> {
        let mut writer = BufWriter::new(output);
        serde_json::to_writer(&mut writer, self)?;
        writer.flush()?;
        Ok(())
    }

    fn identity(&self, id: u64, staged: Option<rusqlite::blob::Blob<'_>>) -> Result<(i32, Vec<u8>)> {
        use sha2::{Digest, Sha256};
        if self.company != id || !self.errors.is_empty() || self.vouchers.is_empty() {
            return Err("Unresolved import".into());
        }
        let mut identity = Identity {
            digest: Sha256::new(),
            size: 0,
            staged: staged.map(BufReader::new),
        };
        self.encode(&mut identity)?;
        if let Some(staged) = identity.staged
            && staged.get_ref().size() != identity.size
        {
            return Err("Stale bundle".into());
        }
        Ok((identity.size, identity.digest.finalize().to_vec()))
    }

    fn publish(&self, db: &Connection, c: &str) -> Result<()> {
        ensure_suppliers(db)?;
        db.execute_batch(SCHEMA)?;
        checkout::prepare_invoices(db)?;
        db.execute_batch(billing::PROFILES)?;
        db.execute_batch(accounts::REFERENCES)?;
        let link = |guid: &str, kind: &str| -> Result<String> {
            let key = new_id()?;
            db.execute(
                "INSERT INTO tally_sources VALUES(?,?,?,?)",
                (c, guid, &key, kind),
            )?;
            Ok(key)
        };
        let mut items = BTreeMap::new();
        for (name, p) in &self.items {
            let key = link(&p.guid, "Stock")?;
            db.execute("INSERT INTO stock_items VALUES(?,?,?,'Tally','','','','',NULL,NULL,'',0,?,0,?,'Tracked',?,?,0,'')",
                params![c,key,name,p.cost,p.hsn,p.opening,p.hsn.is_empty()])?;
            if p.opening > 0 {
                db.execute(
                    "INSERT INTO opening_movements VALUES(?,?,?)",
                    (c, &key, p.opening),
                )?;
            }
            items.insert(name, key);
        }
        let mut buyers = BTreeMap::new();
        for (name, p) in &self.parties {
            let key = link(&p.guid, "Ledger")?;
            if p.supplier {
                db.execute(
                    "INSERT INTO suppliers VALUES(?,?,?,?,1)",
                    (&key, c, name, &p.phone),
                )?;
            } else {
                db.execute(
                    "INSERT INTO buyer_profiles VALUES(?,?,?,?,'')",
                    (c, &key, name, &p.phone),
                )?;
                buyers.insert(name, key);
            }
        }
        for (n, v) in self.vouchers.iter().enumerate() {
            let key = link(&v.guid, &v.kind)?;
            if v.kind != "Sales" {
                let (debit, credit) = match v.kind.as_str() {
                    "Payment" => (v.total, 0),
                    "Journal" | "Contra" => (v.total, v.total),
                    _ => (0, v.total),
                };
                db.execute(
                    "INSERT INTO reference_vouchers VALUES(?,?,?,?,?,?,?,'Tally',?,?)",
                    params![
                        c, key, v.day, v.kind, v.number, v.party, v.detail, debit, credit
                    ],
                )?;
                continue;
            }
            let buyer = if let Some(id) = buyers.get(&v.party) {
                id.clone()
            } else {
                let id = new_id()?;
                db.execute(
                    "INSERT INTO buyer_profiles VALUES(?,?,?,'','')",
                    (
                        c,
                        &id,
                        if v.party.is_empty() {
                            "Walk-in"
                        } else {
                            &v.party
                        },
                    ),
                )?;
                buyers.insert(&v.party, id.clone());
                id
            };
            let base = v.lines.iter().map(|l| l.base).sum::<i64>();
            db.execute("INSERT INTO invoices VALUES(?,?,?)", (c, &key, v.total))?;
            db.execute(
                "INSERT INTO sales VALUES(?,?,?,?,?,X'')",
                params![c, key, n + 1, buyer, v.total],
            )?;
            db.execute(
                "INSERT INTO posted_invoices VALUES(?,?,?,?,'Tally','',?,?,?,?,?,0)",
                params![
                    c, key, v.number, v.day, v.supply, base, v.tax[0], v.tax[1], v.tax[2]
                ],
            )?;
            db.execute(
                "INSERT INTO sales_vouchers VALUES(?,?,?)",
                (c, &key, v.total),
            )?;
            db.execute(
                "INSERT INTO invoice_links VALUES(?,?,'import',?)",
                (c, &key, &v.guid),
            )?;
            let heads = v.distribute()?;
            for (position, (line, [cg, sg, ig])) in v.lines.iter().zip(heads).enumerate() {
                let lid = new_id()?;
                let product = items.get(&line.name).ok_or("Missing product")?;
                let gross = line.base + cg + sg + ig;
                db.execute(
                    "INSERT INTO invoice_items VALUES(?,?,?,?)",
                    (c, &lid, &key, line.units.to_string()),
                )?;
                db.execute(
                    "INSERT INTO billed_lines VALUES(?,?,?,?,?,?,'',?,?,?,NULL,?,?,?,?,?,?)",
                    params![
                        c,
                        lid,
                        key,
                        position,
                        product,
                        line.name,
                        line.hsn,
                        (gross + line.units / 2) / line.units,
                        line.rate,
                        if position == 0 { &v.detail } else { "" },
                        line.base,
                        cg,
                        sg,
                        ig,
                        gross
                    ],
                )?;
            }
        }
        Ok(())
    }
}
impl Voucher {
    fn review(&self) -> String {
        let mut parts = vec![
            self.day.clone(),
            format!("{} {}", self.kind, self.number),
            self.party.clone(),
            format!("₹{:.2}", self.total as f64 / 100.),
            self.detail.clone(),
            self.guid.clone(),
        ];
        if self.tax != [0; 3] {
            let [c, s, i] = self.tax.map(|n| n as f64 / 100.);
            parts.push(format!("CGST ₹{c:.2} · SGST ₹{s:.2} · IGST ₹{i:.2}"));
        }
        if self.adjust != 0 {
            parts.push(format!("Adjustment ₹{:+.2}", self.adjust as f64 / 100.))
        }
        for line in &self.lines {
            parts.push(format!(
                "{} × {} · HSN {} · {:.2}% GST",
                line.name,
                line.units,
                line.hsn,
                line.rate as f64 / 100.
            ));
        }
        parts.retain(|s| !s.is_empty());
        parts.join(" · ")
    }
    // Allocate each source tax head cumulatively so residual paise are conserved.
    fn distribute(&self) -> Result<Vec<[i64; 3]>> {
        let rated = self.lines.iter().any(|l| l.rate > 0);
        let weight = |l: &Line| i128::from(l.base) * if rated { i128::from(l.rate) } else { 1 };
        let total = self.lines.iter().map(weight).sum::<i128>();
        if total == 0 && self.tax != [0; 3] {
            return Err("No taxable basis".into());
        }
        let mut sum = 0i128;
        let mut previous = [0; 3];
        let mut result = vec![];
        for line in &self.lines {
            sum += weight(line);
            let mut heads = [0; 3];
            for (i, tax) in self.tax.iter().enumerate() {
                let target = i64::try_from(
                    (sum.checked_mul(i128::from(*tax))
                        .and_then(|n| n.checked_add(total / 2))
                        .ok_or("Tax overflow")?)
                        / total.max(1),
                )?;
                heads[i] = target - previous[i];
                previous[i] = target;
            }
            result.push(heads)
        }
        Ok(result)
    }
}

#[test]
fn cumulative_tax_conserves_residual_paise_and_excludes_nil_lines() -> Result<()> {
    let lines = [1800, 0, 1800, 1800]
        .into_iter()
        .map(|rate| Line {
            name: "Tea".into(),
            hsn: "0902".into(),
            rate,
            units: 1,
            base: 101,
        })
        .collect();
    let voucher = Voucher {
        guid: "v".into(),
        day: "2024-02-02".into(),
        kind: "Sales".into(),
        party: String::new(),
        supply: String::new(),
        number: "1".into(),
        detail: String::new(),
        total: 459,
        adjust: 0,
        tax: [27, 28, 0],
        lines,
    };
    let shares = voucher.distribute()?;
    assert_eq!(shares[1], [0; 3]);
    assert_eq!(shares.iter().map(|r| r[0]).sum::<i64>(), 27);
    assert_eq!(shares.iter().map(|r| r[1]).sum::<i64>(), 28);
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
pub(crate) fn historical_files(root: &Path) -> Result<(PathBuf, PathBuf, &'static str)> {
    let master = root.join("Master.xml");
    let day = root.join("Day.xml");

    std::fs::write(
        &master,
        r#"<ENVELOPE><STOCKITEM NAME="Tea"><GUID>T</GUID><HSNCODE>0902</HSNCODE><OPENINGBALANCE>5 pcs</OPENINGBALANCE></STOCKITEM><STOCKITEM NAME="Tea"><GUID>T</GUID><OPENINGRATE>25</OPENINGRATE></STOCKITEM><STOCKITEM NAME="Milk"><GUID>M</GUID><OPENINGBALANCE>0</OPENINGBALANCE></STOCKITEM><LEDGER NAME="North"><GUID>N</GUID><PARENT>Sundry Debtors</PARENT></LEDGER></ENVELOPE>"#,
    )?;
    let sale = r#"<ENVELOPE><VOUCHER VCHTYPE="Sales"><GUID>S</GUID><VOUCHERNUMBER>S/1</VOUCHERNUMBER><DATE>20240102</DATE><PARTYLEDGERNAME>North</PARTYLEDGERNAME>
    <ALLINVENTORYENTRIES.LIST><STOCKITEMNAME>Tea</STOCKITEMNAME><BILLEDQTY>2 pcs</BILLEDQTY><AMOUNT>100</AMOUNT><GSTRATE>18</GSTRATE>
    <LEDGERENTRIES.LIST><LEDGERNAME>Tax</LEDGERNAME><AMOUNT>99</AMOUNT></LEDGERENTRIES.LIST></ALLINVENTORYENTRIES.LIST>
    <LEDGERENTRIES.LIST><LEDGERNAME>North</LEDGERNAME><AMOUNT>-117.50</AMOUNT></LEDGERENTRIES.LIST>
    <LEDGERENTRIES.LIST><LEDGERNAME>IGST</LEDGERNAME><AMOUNT>18</AMOUNT></LEDGERENTRIES.LIST>
    <LEDGERENTRIES.LIST><LEDGERNAME>Round off</LEDGERNAME><AMOUNT>-0.50</AMOUNT></LEDGERENTRIES.LIST></VOUCHER></ENVELOPE>"#;

    Ok((master, day, sale))
}

/// Project the same reviewed XML into the hosted import contract, never into sale RPCs.
#[cfg(feature = "rune")]
pub fn cloud_bundle(
    master: &str,
    day: &str,
    state: &str,
    gstin: &str,
) -> Result<serde_json::Value> {
    use serde_json::json;
    let bundle = parse_files(0, &[master.into(), day.into()], &AtomicBool::new(false))?;
    if !bundle.errors.is_empty() || state.len() != 2 || !state.bytes().all(|c| c.is_ascii_digit()) {
        return Err("Invalid import".into());
    }
    let amount = |n: i64| {
        format!(
            "{}{}.{:02}",
            if n < 0 { "-" } else { "" },
            n.unsigned_abs() / 100,
            n.unsigned_abs() % 100
        )
    };
    let items: Vec<_> = bundle
        .items
        .iter()
        .map(|(name, item)| {
            json!({
                "name":name,"source_name":name,"client_ref":item.guid,"tally_guid":item.guid,
                "hsn_sac":item.hsn,"cost_price":amount(item.cost),"current_stock":item.opening,
                "category_slug":"tally-import","is_stock_tracked":true,"needs_review":true
            })
        })
        .collect();
    let parties: Vec<_> = bundle
        .parties
        .iter()
        .map(|(name, p)| {
            json!({
                "name":name,"client_ref":p.guid,"tally_guid":p.guid,"phone":p.phone,
                "party_type":if p.supplier{"supplier"}else{"customer"},
                "parent_group":if p.supplier{"Sundry Creditors"}else{"Sundry Debtors"}
            })
        })
        .collect();
    let mut invoices = vec![];
    let mut vouchers = vec![];
    for v in &bundle.vouchers {
        let party = bundle.parties.get(&v.party).map(|p| &p.guid);
        if v.kind != "Sales" {
            vouchers.push(
                json!({"client_ref":v.guid,"tally_guid":v.guid,"voucher_number":v.number,
              "voucher_type":v.kind,"voucher_date":v.day,"party_name":v.party,"party_ref":party,
              "total_amount":amount(v.total),"narration":v.detail}),
            );
            continue;
        }
        let mut lines = vec![];
        for (line, [cg, sg, ig]) in v.lines.iter().zip(v.distribute()?) {
            let item = bundle.items.get(&line.name).ok_or("Missing item")?;
            let gross = line.base + cg + sg + ig;
            lines.push(json!({"item_ref":item.guid,"description":line.name,"quantity":line.units,
              "hsn_sac":line.hsn,"rate_inclusive":amount((gross+line.units/2)/line.units),"gst_rate":amount(line.rate),
              "taxable_amount":amount(line.base),"cgst_amount":amount(cg),"sgst_amount":amount(sg),
              "igst_amount":amount(ig),"line_total":amount(gross),"is_stock_tracked":true}));
        }
        invoices.push(json!({"client_ref":v.guid,"tally_guid":v.guid,"invoice_no":v.number,
            "invoice_date":v.day,"party_ref":party,"buyer_name":v.party,"place_of_supply":v.supply,
            "taxable_subtotal":amount(v.lines.iter().map(|l|l.base).sum()),"cgst_total":amount(v.tax[0]),
            "sgst_total":amount(v.tax[1]),"igst_total":amount(v.tax[2]),"round_off":amount(v.adjust),
            "grand_total":amount(v.total),"line_items":lines}));
    }
    Ok(json!({"company":[{"state_code":state,"gstin":gstin}],
        "categories":[{"slug":"tally-import","name":"Tally import"}],"items":items,"parties":parties,
        "invoices":invoices,"vouchers":vouchers}))
}

#[cfg(all(test, feature="encrypted"))]
impl Session {
    pub fn prior_staged(&self, id: u64) -> Result<Option<Bundle>> {
        use rusqlite::OptionalExtension;
        let a = self.authorize(id, Operation::Tally)?;
        if !a.books.table_exists(None, "tally_batches")? {
            return Ok(None);
        }
        let payload: Option<Vec<u8>> = a
            .books
            .query_row(
                "SELECT payload FROM tally_batches WHERE company=? AND NOT committed",
                [&a.slots.company],
                |r| r.get(0),
            )
            .optional()?;
        Ok(payload.map(|p| serde_json::from_slice(&p)).transpose()?)
    }
    pub fn prior_stage_import(&self, id: u64, b: &Bundle) -> Result<()> {
        let a = self.authorize(id, Operation::Tally)?;
        let tx = a.books.unchecked_transaction()?;
        empty(&tx)?;
        tx.execute_batch(BATCHES)?;
        let (data, digest) = b.prior_identity(id)?;
        tx.execute(
            "INSERT INTO tally_batches VALUES(?,?,?,0,?)",
            params![a.slots.company, digest, data, a.name],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn prior_abort_import(&self, id: u64, b: &Bundle) -> Result<()> {
        let a = self.authorize(id, Operation::Tally)?;
        if a.books.execute(
            "DELETE FROM tally_batches WHERE company=? AND digest=? AND NOT committed",
            (&a.slots.company, b.prior_identity(id)?.1),
        )? != 1
        {
            return Err("Stale bundle".into());
        }
        Ok(())
    }
    pub fn prior_commit_import(&self, id: u64, b: &Bundle) -> Result<()> {
        let a = self.authorize(id, Operation::Tally)?;
        let tx = a.books.unchecked_transaction()?;
        let c = &a.slots.company;
        let (payload, digest) = b.prior_identity(id)?;
        if tx.execute("UPDATE tally_batches SET committed=1,actor=? WHERE company=? AND digest=? AND payload=? AND NOT committed",params![a.name,c,digest,payload])?!=1{return Err("Stale bundle".into())}
        empty(&tx)?;
        b.publish(&tx, c)?;
        #[cfg(test)]
        if std::env::var_os("SHOPPI_TALLY_PROBE").is_some() {
            std::process::exit(83)
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(all(test, feature="encrypted"))]
impl Bundle {
    fn prior_identity(&self, id: u64) -> Result<(Vec<u8>, Vec<u8>)> {
        use sha2::{Digest, Sha256};
        if self.company != id || !self.errors.is_empty() || self.vouchers.is_empty() {
            return Err("Unresolved import".into());
        }
        let data = serde_json::to_vec(self)?;
        let digest = Sha256::digest(&data).to_vec();
        Ok((data, digest))
    }
}

#[cfg(all(test, feature="encrypted"))]
pub mod benchmark {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::AtomicUsize;

    // Only the hosted generator runs in this process. Track Rust allocations
    // separately from SQLCipher's own memory high-water mark.
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static PEAK: AtomicUsize = AtomicUsize::new(0);
    struct Count;
    fn add(size: usize) {
        let bytes = LIVE.fetch_add(size, Ordering::Relaxed) + size;
        PEAK.fetch_max(bytes, Ordering::Relaxed);
    }
    unsafe impl GlobalAlloc for Count {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let ptr = unsafe { System.alloc(layout) };
            if !ptr.is_null() { add(layout.size()); }
            ptr
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            unsafe { System.dealloc(ptr, layout) };
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            let new = unsafe { System.realloc(ptr, layout, size) };
            if !new.is_null() {
                LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
                add(size);
            }
            new
        }
    }
    #[global_allocator]
    static COUNTER: Count = Count;

    fn sample<T>(values: &mut serde_json::Value, label: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let base=LIVE.load(Ordering::Relaxed);
        PEAK.store(base, Ordering::Relaxed);
        let sql=unsafe { rusqlite::ffi::sqlite3_memory_highwater(1); rusqlite::ffi::sqlite3_memory_used() };
        let start=std::time::Instant::now();
        let value=f()?;
        let us=start.elapsed().as_micros() as u64;
        let sql_peak=unsafe { rusqlite::ffi::sqlite3_memory_highwater(0) } - sql;
        let extra=PEAK.load(Ordering::Relaxed).saturating_sub(base);
        let retained=LIVE.load(Ordering::Relaxed).saturating_sub(base);
        values[label]=serde_json::json!({"us":us,"rust_extra_peak":extra,"rust_retained":retained,"sqlite_extra_peak":sql_peak});
        Ok(value)
    }

    pub fn run() -> Result<serde_json::Value> {
        let mut results=serde_json::json!({});
        for prior in [true,false] {
            let mut values=serde_json::json!({});
            let root=std::env::temp_dir().join(new_id()?);
            let store=super::super::super::Store::new(&root,81)?;
            let owner=("owner","synthetic owner");
            store.setup(owner)?;
            let s=store.unlock(owner)?;
            let (master,day,_)=historical_files(&root)?;
            {
                let mut file=BufWriter::new(std::fs::File::create(&day)?);
                writeln!(file,"<ENVELOPE>")?;
                let detail="A synthetic invoice — नमस्ते 茶. ".repeat(25);
                for n in 0..6000 {
                    writeln!(file,r#"<VOUCHER VCHTYPE="Purchase"><GUID>P{n}</GUID><DATE>20240101</DATE><VOUCHERNUMBER>P/{n}</VOUCHERNUMBER><PARTYLEDGERNAME>Mill</PARTYLEDGERNAME><NARRATION>{detail}</NARRATION><AMOUNT>25</AMOUNT></VOUCHER>"#)?;
                }
                writeln!(file,"</ENVELOPE>")?;
                file.flush()?;
            }
            let b=sample(&mut values,"parse",||s.review_xml(81,&[master,day]))?;
            assert_eq!(b.vouchers.len(),6000);
            assert!(b.errors.is_empty());
            values["json_bytes"]=b.identity(81,None)?.0.into();
            let stage=||if prior {s.prior_stage_import(81,&b)} else {s.stage_import(81,&b)};
            sample(&mut values,"stage",stage)?;
            sample(&mut values,"abort",||if prior {s.prior_abort_import(81,&b)} else {s.abort_import(81,&b)})?;
            stage()?;
            drop(b);
            drop(s);
            let s=store.unlock(owner)?;
            let resumed=sample(&mut values,"resume",||if prior {s.prior_staged(81)} else {s.staged(81)})?.unwrap();
            assert_eq!(resumed.vouchers.len(),6000);
            sample(&mut values,"commit",||if prior {s.prior_commit_import(81,&resumed)} else {s.commit_import(81,&resumed)})?;
            let book=s.daybook_page(81,("",""),"Purchase","",0)?;
            assert_eq!((book.matches,book.credit),(6000,15_000_000));
            results[if prior {"prior"}else{"streamed"}]=values;
        }
        Ok(results)
    }
}
