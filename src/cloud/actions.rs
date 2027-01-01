use super::{Account, DENIED, FAILED, Result, request, safe};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Setup,
    Supplier,
    Catalog,
    Stock,
    Sale,
    Payment,
    Reverse,
    Purchase,
    Receive,
    Email,
    Tally,
    Assign,
    Remove,
}
use Action::*;

pub const ACTIONS: [Action; 13] = [
    Setup, Supplier, Catalog, Stock, Sale, Payment, Reverse, Purchase, Receive, Email, Tally,
    Assign, Remove,
];

impl Action {
    pub fn allowed(self, role: &str) -> bool {
        role == "admin"
            || (role == "inventor"
                && !matches!(self, Setup | Reverse | Email | Tally | Assign | Remove))
    }

    pub fn form(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Assign => (
                "assign",
                "Assign verified staff account",
                &["Registered email", "Username", "Role (admin or inventor)"],
            ),
            Remove => ("remove", "Remove staff access", &["Staff ID"]),
            Setup => (
                "settings",
                "Set up company",
                &["Company name", "State", "State code"],
            ),
            Supplier => ("supplier", "Add supplier", &["Supplier name", "Phone"]),
            Catalog => (
                "item",
                "Add catalog item",
                &[
                    "Item name",
                    "SKU",
                    "Category ID",
                    "Selling price",
                    "GST percent",
                ],
            ),
            Stock => (
                "movement",
                "Adjust stock",
                &["Item ID", "Signed quantity", "Reason"],
            ),
            Sale => (
                "sale",
                "New sale",
                &[
                    "Invoice number",
                    "Date (YYYY-MM-DD)",
                    "Item ID",
                    "Quantity",
                    "Customer ID (blank for cash)",
                    "Amount paid (blank for full payment)",
                ],
            ),
            Payment => (
                "receipt",
                "Collect cash receipt",
                &["Customer ID", "Date (YYYY-MM-DD)", "Amount"],
            ),
            Reverse => ("reverse", "Reverse receipt", &["Receipt voucher ID"]),
            Purchase => (
                "purchase",
                "Submit purchase order",
                &["Supplier ID", "Item ID", "Quantity", "Unit cost"],
            ),
            Receive => (
                "receive",
                "Receive order",
                &["Order ID", "Order line ID", "Quantity"],
            ),
            Tally => (
                "tally",
                "Import Tally history",
                &[
                    "Master XML path",
                    "Daybook XML path",
                    "Source state code",
                    "Source GSTIN or -",
                ],
            ),
            Email => ("email", "Update staff email", &["Staff ID", "New email"]),
        }
    }
}

const INVALID: &str = "Check the values and try again.";
fn money(n: i64) -> String {
    format!(
        "{}{}.{:02}",
        if n < 0 { "-" } else { "" },
        n.unsigned_abs() / 100,
        n.unsigned_abs() % 100
    )
}
fn paise(s: &str) -> Result<i64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || frac.len() > 2
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(INVALID);
    }
    format!("{whole}{frac:0<2}").parse().map_err(|_| INVALID)
}

pub struct Submission {
    pub message: String,
    pub body: Value,
}

impl Account {
    fn row(&self, table: &str, id: &str, fields: &str) -> Result<Value> {
        if !safe(id) {
            return Err(INVALID);
        }
        let value = request(
            &format!(
                "/rest/v1/{table}?company_id=eq.{}&id=eq.{id}&select=company_id,{fields}",
                self.id
            ),
            None,
            Some(&self.token),
        )?;
        let [row] = value.as_array().ok_or(FAILED)?.as_slice() else {
            return Err(INVALID);
        };
        if row["company_id"] != self.id {
            return Err(DENIED);
        }
        Ok(row.clone())
    }

    pub fn prepare(mut self, action: Action, fields: Vec<String>) -> Result<Self> {
        match self.prepare_submission(action, &fields) {
            Ok(()) => Ok(self),
            Err(FAILED) if action == Payment => {
                self.clear_listing();
                self.submission = None;
                self.retry = Some(super::Retry::Debt(fields));
                self.page.push("Customer debt unavailable. No payment submitted.".into());
                Ok(self)
            }
            Err(error) => Err(error),
        }
    }

    fn prepare_submission(&mut self, action: Action, fields: &[String]) -> Result<()> {
        use crate::store::inventory::{
            Item,
            checkout::{DraftLine, quote},
        };
        // Tally review stays offline. submit refreshes access before writing.
        if action != Tally {
            self.refresh()?;
        }
        if !action.allowed(&self.role) {
            return Err(DENIED);
        }
        let (operation, title, labels) = action.form();
        let required = if action == Sale { 4 } else { labels.len() };
        if fields.len() != labels.len() || fields.iter().take(required).any(|f| f.is_empty()) {
            return Err(INVALID);
        }
        let f = fields;
        let mut message = format!("{title} · {}", fields.join(" · "));
        let payload = match action {
            Tally => {
                use sha2::{Digest, Sha256};
                let bundle = crate::store::inventory::tally::cloud_bundle(
                    &f[0],
                    &f[1],
                    &f[2],
                    if f[3] == "-" { "" } else { &f[3] },
                )
                .map_err(|_| INVALID)?;
                let digest = format!(
                    "{:x}",
                    Sha256::digest(serde_json::to_vec(&bundle).map_err(|_| INVALID)?)
                );
                message = format!(
                    "Historical import · State {} · {}. Confirm sends normalized company state and GSTIN, categories, items, stock and costs, parties and phones, invoices, tax lines, vouchers, notes, identifiers and a digest to cloud books. XML, paths, filenames and sizes stay local. Cancel sends nothing.",
                    f[2],
                    ["items", "parties", "invoices", "vouchers"]
                        .map(|k| format!("{} {k}", bundle[k].as_array().map_or(0, Vec::len)))
                        .join(" · ")
                );
                json!({"hash":digest,"groups":bundle})
            }
            Assign => json!({"email":f[0],"username":f[1],"role":f[2]}),
            Remove => json!({"staff":f[0]}),
            Setup => json!({"name":f[0],"state":f[1],"code":f[2]}),
            Supplier => json!({"name":f[0],"phone":f[1]}),
            Catalog => {
                json!({"name":f[0],"sku":f[1],"category":f[2],"price":money(paise(&f[3])?),"gst":money(paise(&f[4])?)})
            }
            Stock => {
                json!({"item":f[0],"delta":f[1].parse::<i64>().map_err(|_|INVALID)?,"reason":f[2]})
            }
            Payment => {
                let customer = self.row("parties", &f[0], "party_type,current_balance")?;
                if customer["party_type"] != "customer" { return Err(INVALID); }
                let debt = paise(&customer["current_balance"].to_string()).map_err(|_| FAILED)?;
                let amount = paise(&f[2])?;
                if amount <= 0 || amount > debt { return Err(INVALID); }
                message.push_str(&format!(" · Outstanding {}", money(debt)));
                json!({"party_id":f[0],"receipt_date":f[1],"amount":money(amount),"payment_mode":"Cash"})
            }
            Reverse => json!({"voucher":f[0]}),
            Purchase => {
                json!({"order":{"supplier_id":f[0]},"lines":[{"item_id":f[1],"quantity_ordered":f[2],"unit_cost":money(paise(&f[3])?)}]})
            }
            Receive => {
                json!({"order":f[0],"lines":[{"purchase_order_item_id":f[1],"quantity":f[2]}]})
            }
            Email => json!({"staff":f[0],"email":f[1].to_lowercase()}),
            Sale => {
                let item = self.row(
                    "stock_items",
                    &f[2],
                    "name,selling_price,gst_rate,status,unit,is_stock_tracked,hsn_sac",
                )?;
                if item["status"] != "active" {
                    return Err(INVALID);
                }
                let units = f[3].parse::<i64>().map_err(|_| INVALID)?;
                let price = paise(&item["selling_price"].to_string())?;
                let gst = paise(&item["gst_rate"].to_string())?;
                let line = DraftLine {
                    product: Item {
                        price,
                        gst,
                        ..Default::default()
                    },
                    units,
                    discount: None,
                    note: String::new(),
                    serials: vec![],
                };
                let t = quote(&[line], &self.state, "", "", true).map_err(|_| INVALID)?;
                let total = t.taxable + t.cgst + t.sgst;
                let paid = if f[5].is_empty() {
                    t.grand
                } else {
                    paise(&f[5])?
                };
                if paid > t.grand || (paid < t.grand && f[4].is_empty()) {
                    return Err("Choose a customer for credit and check the amount paid.");
                }
                let buyer = if f[4].is_empty() {
                    json!({"name":"Cash Customer"})
                } else {
                    let buyer = self.row("parties", &f[4], "id,name,party_type")?;
                    if buyer["party_type"] != "customer" {
                        return Err(INVALID);
                    }
                    buyer
                };
                message = format!(
                    "{} · {} · {} × {} · {} · ₹{} total · ₹{} paid · ₹{} due",
                    f[0],
                    f[1],
                    f[3],
                    item["name"],
                    buyer["name"],
                    money(t.grand),
                    money(paid),
                    money(t.grand - paid)
                );
                json!({"invoice":{"invoice_no":f[0],"invoice_date":f[1],"buyer_name":buyer["name"],"party_id":buyer["id"],
                    "taxable_subtotal":money(t.taxable),"cgst_total":money(t.cgst),"sgst_total":money(t.sgst),
                    "igst_total":"0","round_off":money(t.grand-total),"grand_total":money(t.grand),"amount_paid":money(paid)},
                    "lines":[{"item_id":f[2],"description":item["name"],"hsn_sac":item["hsn_sac"],"unit":item["unit"],
                    "quantity":units,"rate_inclusive":money(price),"gst_rate":money(gst),"is_stock_tracked":item["is_stock_tracked"],
                    "taxable_amount":money(t.taxable),"cgst_amount":money(t.cgst),"sgst_amount":money(t.sgst),"igst_amount":"0","line_total":money(total)}]})
            }
        };
        let id = crate::store::uuid().map_err(|_| FAILED)?;
        let key = format!("{:032x}", u128::from_be_bytes(id));
        self.submission = Some(Submission {
            message,
            body: json!({"destination":self.id,"submission_id":key,"operation":operation,"body":payload}),
        });
        Ok(())
    }

    fn marker(&self) -> Result<std::path::PathBuf> {
        use sha2::{Digest, Sha256};
        let root = crate::store::Store::local_root()
            .map_err(|_| FAILED)?
            .join("Shoppi")
            .join("pending");
        std::fs::create_dir_all(&root).map_err(|_| FAILED)?;
        let scope = format!("{}:{}:{}", super::origin()?, self.id, self.user);
        Ok(root.join(format!("{:x}", Sha256::digest(scope))))
    }

    pub fn recover(mut self) -> Result<Self> {
        let marker = self.marker()?;
        let guard = scope_lock(&marker)?;
        let id = match std::fs::read_to_string(&marker) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(self),
            other => other.map_err(|_| FAILED)?,
        };
        drop(guard);
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(FAILED);
        }
        let result = request(
            "/rest/v1/rpc/pc_submit",
            Some(json!({"destination":self.id,
            "submission_id":id,"operation":"resolve","body":{}})),
            Some(&self.token),
        ).map_err(|_| "Outcome pending. Sign in again to check before entering another payment.")?;
        let saved = result["saved"].as_bool().ok_or(FAILED)?;
        self.outcome = Some(id.clone());
        self.submission = None;
        self.page = vec![format!(
            "Previous submission {id} · {}",
            if saved {
                "Saved. Do not repeat."
            } else {
                "Not saved. Acknowledge before entering it again."
            }
        )];
        Ok(self)
    }

    pub fn acknowledge(mut self) -> Result<Self> {
        let key = self.outcome.take().ok_or(INVALID)?;
        self.refresh()?;
        let marker = self.marker()?;
        let _guard = scope_lock(&marker)?;
        clear_matching(&marker, &key)?;
        Ok(self)
    }

    pub fn submit(mut self, handoff: &Handoff) -> Result<Self> {
        use std::{fs, io::Write};
        let Some(pending) = self.submission.take() else {
            return Err(INVALID);
        };
        let key = pending.body["submission_id"].as_str().ok_or(INVALID)?;
        self.refresh()?;
        let marker = self.marker()?;
        let guard = scope_lock(&marker)?;
        let temp = marker.with_extension(key);
        let publish = || -> std::io::Result<()> {
            let mut file = fs::File::create_new(&temp)?;
            file.write_all(key.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::hard_link(&temp, &marker)?;
            #[cfg(unix)]
            fs::File::open(
                marker
                    .parent()
                    .ok_or_else(|| std::io::Error::other("Pending directory"))?,
            )?
            .sync_all()?;
            Ok(())
        };
        let result = publish();
        let _ = fs::remove_file(temp);
        result.map_err(|_| "Sign in again to resolve the previous submission.")?;
        if !handoff.dispatch() {
            clear_matching(&marker, key)?;
            return Err("Cancelled before sending.");
        }
        drop(guard);
        let result = request(
            "/rest/v1/rpc/pc_submit",
            Some(pending.body.clone()),
            Some(&self.token),
        );
        if result.is_err() {
            return Err(
                "Outcome pending. Sign in to check the previous submission before entering it again.",
            );
        }
        self.outcome = Some(key.to_owned());
        self.page = vec![format!("Saved · {}", pending.message)];
        Ok(self)
    }
}

#[test]
fn money_and_staff_permissions_follow_company_rules() {
    assert_eq!(paise("236.5"), Ok(23650));
    assert_eq!(money(-50), "-0.50");
    assert!(paise("1.001").is_err());
    assert!(!Reverse.allowed("inventor"));
    assert!(!Email.allowed("inventor"));
    assert!(Sale.allowed("inventor"));
}

#[cfg(test)]
pub(super) fn rehearse(mut staff: Account, mut south: Account, north: Account) {
    fn rows(account: &Account, table: &str) -> Value {
        request(
            &format!("/rest/v1/{table}?select=*"),
            None,
            Some(&account.token),
        )
        .unwrap()
    }
    fn prepare(account: Account, action: Action, args: &[&str]) -> Account {
        account
            .prepare(action, args.iter().map(|s| s.to_string()).collect())
            .unwrap()
    }
    fn save(account: Account) -> Account {
        let account = account
            .submit(&Handoff::default())
            .unwrap()
            .acknowledge()
            .unwrap();
        assert!(account.submission.is_none());
        account
    }
    let mut north = prepare(
        north,
        Assign,
        &["missing@example.org", "newstaff", "inventor"],
    );
    let result = request(
        "/rest/v1/rpc/pc_submit",
        Some(north.submission.take().unwrap().body),
        Some(&north.token),
    )
    .unwrap();
    let assigned = result["id"].as_str().unwrap();
    north = save(prepare(north, Email, &[assigned, "reassigned@example.org"]));
    assert!(
        rows(&north, "user_profiles")
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == assigned && p["email"] == "reassigned@example.org")
    );
    let protected = north.user.clone();
    north = prepare(north, Remove, &[&protected]);
    assert!(
        request(
            "/rest/v1/rpc/pc_submit",
            Some(north.submission.take().unwrap().body),
            Some(&north.token)
        )
        .is_err()
    );
    north = save(prepare(north, Remove, &[assigned]));
    south = save(prepare(south, Setup, &["South", "Assam", "18"]));
    let category = rows(&staff, "categories")[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    staff = save(prepare(
        staff,
        Catalog,
        &["Desk", "D1", &category, "118", "18"],
    ));
    let stock = rows(&staff, "stock_items");
    let item = stock[0]["id"].as_str().unwrap();
    staff = save(prepare(staff, Stock, &[item, "5", "Opening"]));
    let buyers = rows(&staff, "parties");
    let buyer = buyers[0]["id"].as_str().unwrap();
    let cancelled = Handoff::default();
    cancelled.cancel();
    let abandoned =
        super::password("staff@example.org", "synthetic-only-987", super::request).unwrap();
    let abandoned = prepare(abandoned, Stock, &[item, "1", "Never sent"]);
    assert!(matches!(
        abandoned.submit(&cancelled),
        Err("Cancelled before sending.")
    ));
    assert!(!staff.marker().unwrap().exists());
    assert_eq!(
        rows(&staff, "stock_items")[0]["current_stock"].as_f64(),
        Some(5.)
    );
    staff = prepare(staff, Sale, &["S/1", "2025-01-01", item, "2", buyer, "36"]);
    let pending = &staff.submission.as_ref().unwrap().body;
    // Discard the first response after commit, then recover through the same submission.
    request(
        "/rest/v1/rpc/pc_submit",
        Some(pending.clone()),
        Some(&staff.token),
    )
    .unwrap();
    let id = pending["submission_id"].as_str().unwrap().to_owned();
    std::fs::write(staff.marker().unwrap(), id).unwrap();
    staff = staff.recover().unwrap();
    assert!(staff.page[0].contains("Saved"));
    assert!(staff.marker().unwrap().exists());
    staff = staff.recover().unwrap().acknowledge().unwrap();
    assert!(!staff.marker().unwrap().exists());
    let invoices = rows(&staff, "invoices");
    assert_eq!(invoices.as_array().unwrap().len(), 1);
    assert_eq!(invoices[0]["grand_total"].as_f64(), Some(236.));
    assert_eq!(invoices[0]["balance_due"].as_f64(), Some(200.));
    assert_eq!(
        rows(&staff, "parties")[0]["current_balance"].as_f64(),
        Some(300.)
    );
    assert_eq!(invoices[0]["taxable_subtotal"].as_f64(), Some(200.));
    staff = staff.browse("invoices", 0).unwrap();
    assert!(
        staff
            .page
            .iter()
            .any(|line| line.contains("S/1") && line.contains("236"))
    );
    assert_eq!(staff.report.as_ref().unwrap().rows.len(), 1);
    assert_eq!(staff.row_ids[0], invoices[0]["id"].as_str().unwrap());
    assert_eq!(
        rows(&staff, "stock_items")[0]["current_stock"].as_f64(),
        Some(3.)
    );
    assert_eq!(rows(&north, "invoices"), json!([]));
    assert_eq!(rows(&north, "stock_items"), json!([]));
    let mut late = prepare(staff, Stock, &[item, "1", "Before commit"]);
    let attempt = late.submission.take().unwrap().body;
    std::fs::write(
        late.marker().unwrap(),
        attempt["submission_id"].as_str().unwrap(),
    )
    .unwrap();
    staff = late.recover().unwrap();
    assert!(staff.page[0].contains("Not saved"));
    assert!(request("/rest/v1/rpc/pc_submit", Some(attempt), Some(&staff.token)).is_err());
    staff = staff.acknowledge().unwrap();
    let payment = [buyer, "2025-01-02", "36"];
    super::FAIL_READ.with(|slot| slot.set("parties"));
    staff = prepare(staff, Payment, &payment);
    assert!(staff.submission.is_none() && staff.retry.is_some());
    staff = save(staff.retry_read().unwrap());
    assert_eq!(
        rows(&staff, "parties")[0]["current_balance"].as_f64(),
        Some(264.)
    );
    let receipts = rows(&staff, "vouchers");
    let voucher = receipts[0]["id"].as_str().unwrap();
    for (table, search, party, expected) in [
        ("invoices", "S/1", "", "236"),
        ("parties", "Mira", "", "264"),
        ("vouchers", "R1", "", "36"),
        ("vouchers", "R1", buyer, "36"),
        ("purchase_orders", "", "", ""),
    ] {
        let query = super::Lookup {
            table, party: party.into(), search: search.into(),
            from: if table == "vouchers" { "2025-01-01" } else { "" }.into(),
            to: if table == "vouchers" { "2025-01-03" } else { "" }.into(),
            kind: if table == "vouchers" { "Receipt" } else { "" }.into(),
            offset: 0,
        };
        staff.refresh().unwrap();
        for stale in [false, true] {
            super::FAIL_READ.with(|slot| slot.set(table));
            staff = staff.lookup(query.clone()).unwrap();
            assert!(staff.report.is_none() && staff.listing.is_none() && staff.retry.is_some());
            assert_eq!(staff.page[0].contains("stale"), stale);
            staff = staff.retry_read().unwrap();
            assert!(staff.query == query);
            let report = staff.report.as_ref().unwrap();
            if expected.is_empty() {
                assert!(report.rows.is_empty());
            } else {
                assert_eq!(report.rows.len(), 1);
                assert!(report.rows[0].iter().any(|v| v.starts_with(expected)));
            }
        }
    }
    south = prepare(south, Reverse, &[voucher]);
    assert!(
        request(
            "/rest/v1/rpc/pc_submit",
            Some(south.submission.as_ref().unwrap().body.clone()),
            Some(&staff.token)
        )
        .is_err()
    );
    south = save(south);
    assert_eq!(
        rows(&south, "parties")[0]["current_balance"].as_f64(),
        Some(300.)
    );
    staff = save(prepare(staff, Supplier, &["Mill", "456"]));
    let parties = rows(&staff, "parties");
    let supplier = parties
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Mill")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    staff = save(prepare(staff, Purchase, &[supplier, item, "5", "80"]));
    super::FAIL_READ.with(|slot| slot.set("purchase_orders"));
    staff = staff.browse("purchase_orders", 0).unwrap();
    assert!(staff.report.is_none());
    staff = staff.retry_read().unwrap();
    assert!(staff.page.iter().any(|line| line.contains("PO1") && line.contains("400")));
    let lines = rows(&staff, "purchase_order_items");
    let line = &lines[0];
    staff = save(prepare(
        staff,
        Receive,
        &[
            line["purchase_order_id"].as_str().unwrap(),
            line["id"].as_str().unwrap(),
            "2",
        ],
    ));
    assert_eq!(
        rows(&staff, "stock_items")[0]["current_stock"].as_f64(),
        Some(5.)
    );
    assert_eq!(rows(&north, "parties"), json!([]));
    super::FAIL_READ.with(|slot| slot.set("invoices"));
    staff = staff.browse("invoices", 50).unwrap().retry_read().unwrap();
    assert_eq!(staff.listing, Some(("invoices", 50, false)));
    assert!(staff.report.as_ref().unwrap().rows.is_empty());
    // An old lookup must not resume under the new session, even with valid access.
    super::FAIL_READ.with(|slot| slot.set("parties"));
    staff = staff.browse("parties", 0).unwrap();
    staff.token = north.token.clone();
    assert!(matches!(staff.retry_read(), Err(DENIED)));
    #[cfg(feature = "encrypted")]
    {
        let root =
            std::env::temp_dir().join(format!("history-{:x?}", crate::store::uuid().unwrap()));
        std::fs::create_dir(&root).unwrap();
        let (master, day, sale) = crate::store::inventory::tally::historical_files(&root).unwrap();
        std::fs::write(&day, sale).unwrap();
        let files = [master.to_str().unwrap(), day.to_str().unwrap(), "18", "-"];
        super::REQUESTS.set(0);
        south = prepare(south, Tally, &files);
        assert_eq!(super::REQUESTS.get(), 0);
        let review = south.submission.take().unwrap();
        assert!(review.message.contains("filenames and sizes stay local"));
        let wire = review.body.to_string();
        for path in [&master, &day] {
            assert!(!wire.contains(path.file_name().unwrap().to_str().unwrap()));
        }
        assert!(!wire.contains("<ENVELOPE"));
        assert_eq!(rows(&south, "tally_import_batches"), json!([]));
        let before = rows(&south, "stock_movements");
        for _ in 0..2 {
            south = save(prepare(south, Tally, &files));
        }
        let batches = rows(&south, "tally_import_batches");
        assert_eq!(batches.as_array().unwrap().len(), 1);
        let historical = &batches[0]["groups"]["invoices"][0];
        assert_eq!(historical["grand_total"], "117.50");
        assert_eq!(historical["round_off"], "-0.50");
        assert_eq!(historical["line_items"][0]["item_ref"], "T");
        assert_eq!(rows(&south, "stock_movements"), before);
        assert_eq!(rows(&north, "tally_import_batches"), json!([]));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[derive(Default)]
pub struct Handoff(std::sync::atomic::AtomicU8);

impl Handoff {
    fn claim(&self, state: u8) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.0.compare_exchange(0, state, SeqCst, SeqCst).is_ok()
    }
    pub(crate) fn dispatch(&self) -> bool {
        self.claim(2)
    }
    pub fn cancel(&self) {
        self.claim(1);
    }
    pub fn sent(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst) == 2
    }
}

#[test]
fn leaving_and_handing_off_exclude_each_other() {
    let early = Handoff::default();
    early.cancel();
    assert!(!early.dispatch());
    let late = Handoff::default();
    assert!(late.dispatch());
    late.cancel();
    assert!(late.sent());
}

fn scope_lock(marker: &std::path::Path) -> Result<std::fs::File> {
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(marker.with_extension("lock"))
        .map_err(|_| FAILED)?;
    file.lock().map_err(|_| FAILED)?;
    Ok(file)
}
fn clear_matching(marker: &std::path::Path, key: &str) -> Result<()> {
    // Caller holds the scope lock through the comparison and removal.
    if std::fs::read_to_string(marker).map_err(|_| FAILED)? != key {
        return Err("Submission changed. Sign in to check it.");
    }
    std::fs::remove_file(marker).map_err(|_| FAILED)
}

#[test]
fn stale_acknowledgement_keeps_the_next_windows_submission() {
    let marker =
        std::env::temp_dir().join(format!("submission-{:x?}", crate::store::uuid().unwrap()));
    let guard = scope_lock(&marker).unwrap();
    std::fs::write(&marker, "new").unwrap();
    assert!(clear_matching(&marker, "old").is_err());
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "new");
    clear_matching(&marker, "new").unwrap();
    drop(guard);
    std::fs::remove_file(marker.with_extension("lock")).unwrap();
}
