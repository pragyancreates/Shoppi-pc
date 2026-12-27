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
}
use Action::*;

pub const ACTIONS: [Action; 11] = [
    Setup, Supplier, Catalog, Stock, Sale, Payment, Reverse, Purchase, Receive, Email, Tally,
];

impl Action {
    pub fn allowed(self, role: &str) -> bool {
        role == "admin" || (role == "inventor" && !matches!(self, Setup | Reverse | Email | Tally))
    }

    pub fn form(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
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
                "New paid counter sale",
                &["Invoice number", "Date (YYYY-MM-DD)", "Item ID", "Quantity"],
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
        use crate::store::inventory::{
            Item,
            checkout::{DraftLine, quote},
        };
        self.refresh()?;
        if !action.allowed(&self.role) {
            return Err(DENIED);
        }
        let (operation, title, labels) = action.form();
        if fields.len() != labels.len() || fields.iter().any(|f| f.is_empty()) {
            return Err(INVALID);
        }
        let f = &fields;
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
                    "Historical import · State {} · {}",
                    f[2],
                    ["items", "parties", "invoices", "vouchers"]
                        .map(|k| format!("{} {k}", bundle[k].as_array().map_or(0, Vec::len)))
                        .join(" · ")
                );
                json!({"hash":digest,"groups":bundle})
            }
            Setup => json!({"name":f[0],"state":f[1],"code":f[2]}),
            Supplier => json!({"name":f[0],"phone":f[1]}),
            Catalog => {
                json!({"name":f[0],"sku":f[1],"category":f[2],"price":money(paise(&f[3])?),"gst":money(paise(&f[4])?)})
            }
            Stock => {
                json!({"item":f[0],"delta":f[1].parse::<i64>().map_err(|_|INVALID)?,"reason":f[2]})
            }
            Payment => {
                json!({"party_id":f[0],"receipt_date":f[1],"amount":money(paise(&f[2])?),"payment_mode":"Cash"})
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
                message = format!("{message} · {} · ₹{} paid", item["name"], money(t.grand));
                json!({"invoice":{"invoice_no":f[0],"invoice_date":f[1],"buyer_name":"Cash Customer",
                    "taxable_subtotal":money(t.taxable),"cgst_total":money(t.cgst),"sgst_total":money(t.sgst),
                    "igst_total":"0","round_off":money(t.grand-total),"grand_total":money(t.grand),"amount_paid":money(t.grand)},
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
        Ok(self)
    }

    pub fn submit(mut self) -> Result<Self> {
        let Some(pending) = self.submission.take() else {
            return Err(INVALID);
        };
        let key = pending.body["submission_id"].as_str().ok_or(INVALID)?;
        let result = self.refresh().and_then(|_| {
            request(
                "/rest/v1/rpc/pc_submit",
                Some(pending.body.clone()),
                Some(&self.token),
            )
        });
        match result {
            Ok(_) => self.page = vec![format!("Saved · {}", pending.message)],
            Err(DENIED) => {
                return Err("Cloud request refused. Check access and the submitted values.");
            }
            Err(_) => {
                self.page.clear();
                self.page.push(format!(
                    "Unconfirmed submission {key}. Recheck using the same reference."
                ));
                self.submission = Some(pending);
            }
        }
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
        let account = account.submit().unwrap();
        assert!(account.submission.is_none());
        account
    }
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
    staff = prepare(staff, Sale, &["S/1", "2025-01-01", item, "2"]);
    let pending = &staff.submission.as_ref().unwrap().body;
    // Discard the first response after commit, then recover through the same submission.
    request(
        "/rest/v1/rpc/pc_submit",
        Some(pending.clone()),
        Some(&staff.token),
    )
    .unwrap();
    staff = save(staff);
    let invoices = rows(&staff, "invoices");
    assert_eq!(invoices.as_array().unwrap().len(), 1);
    assert_eq!(invoices[0]["grand_total"].as_f64(), Some(236.));
    assert_eq!(invoices[0]["taxable_subtotal"].as_f64(), Some(200.));
    assert_eq!(
        rows(&staff, "stock_items")[0]["current_stock"].as_f64(),
        Some(3.)
    );
    assert_eq!(rows(&north, "invoices"), json!([]));
    assert_eq!(rows(&north, "stock_items"), json!([]));
    let buyers = rows(&staff, "parties");
    let buyer = buyers[0]["id"].as_str().unwrap();
    staff = save(prepare(staff, Payment, &[buyer, "2025-01-02", "36"]));
    assert_eq!(
        rows(&staff, "parties")[0]["current_balance"].as_f64(),
        Some(264.)
    );
    let receipts = rows(&staff, "vouchers");
    let voucher = receipts[0]["id"].as_str().unwrap();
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
}
