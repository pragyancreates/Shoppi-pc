use super::*;
mod capture;
mod device;
mod documents;
mod history;
mod workspace;
pub(in crate::desktop::startup::shell) use workspace::{dialog, workspace};
mod paper;
mod thermal;
#[cfg(test)]
// Nextest uses separate processes, but all dialog probes share one desktop.
fn reserve_test_display() -> std::fs::File {
    let path = std::env::temp_dir().join("shoppi-test-display.lock");
    let guard = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    guard.lock().unwrap();
    guard
}
#[test]
fn balances_distinguish_debt_credit_and_zero() {
    assert_eq!(balance(10000), "₹100.00 Dr");
    assert_eq!(balance(-50), "₹0.50 Cr");
    assert_eq!(balance(0), "₹0.00 · Settled");
}

fn balance(amount: i64) -> String {
    let value = amount.unsigned_abs();
    let side = if amount > 0 {
        "Dr"
    } else if amount < 0 {
        "Cr"
    } else {
        "· Settled"
    };
    format!("₹{}.{:02} {side}", value / 100, value % 100)
}

mod payment;
mod phone;
mod preview;
pub(in crate::desktop::startup::shell) mod purchases;
pub(in crate::desktop::startup::shell) mod reports;
use crate::store::{
    inventory::{
        checkout::DraftLine,
        draft::{Buyer, Draft},
    },
    uuid,
};

#[test]
fn service_notes_and_discounts_respect_line_limits() {
    let mut item = Item {
        kind: "Service".into(),
        price: 250,
        ..Item::default()
    };
    assert!(line(&item, "2", "100.00", &"茶".repeat(500)).is_ok());
    assert!(line(&item, "2", "100.01", "").is_err());
    assert!(line(&item, "2", "", "a".repeat(501).as_str()).is_err());
    for units in ["", "0", "-1", "1.5", "9999999999999999999"] {
        assert!(line(&item, units, "", "").is_err())
    }
    item.kind = "Tracked".into();
    assert!(line(&item, "1", "", "note").is_err());
    let saved = line(&item, "1", "", "").unwrap();
    assert_eq!(saved.product.model, "");
    assert_eq!(saved.discount, None);
}

fn line(
    item: &Item,
    quantity: &str,
    discount: &str,
    note: &str,
) -> Result<DraftLine, &'static str> {
    let units = quantity
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("Enter a positive whole quantity.")?;
    item.price
        .checked_mul(units)
        .ok_or("Line value is too large.")?;
    let percent = hundredths(discount)
        .filter(|n| *n <= 10000)
        .ok_or("Discount must be between 0 and 100%.")?;
    if note.chars().count() > 500 || (item.kind != "Service" && !note.is_empty()) {
        return Err("Notes are for services only, up to 500 characters.");
    }
    Ok(DraftLine {
        product: item.clone(),
        units,
        discount: (!discount.trim().is_empty()).then_some(percent),
        note: note.into(),
        serials: vec![],
    })
}

pub(in crate::desktop::startup::shell) struct Bill {
    preview: Option<preview::Preview>,
    queue: TextEdit,
    path: TextEdit,
    directory: reports::Directory,
    account: Option<payment::Editor>,
    payment_fields: [TextEdit; 6],
    capture: Option<capture::Pending>,
    pairing: Option<phone::Pairing>,
    history: Option<history::Browser>,
    parked: history::Browser,
    receipt: bool,
    debt: bool,
    confirm_discard: bool,
    edit_line: Option<(usize, [TextEdit; 3])>,
    receipt_query: TextEdit,
    history_query: TextEdit,
    fields: [TextEdit; 11],
    submission: Option<[u8; 16]>,
    recovery: Option<Draft>,
    last: Option<Draft>,
    saved: bool,
    counter: bool,
    payment: String,
    message: String,
    failed: bool,
    buyer: Option<Buyer>,
    profile: Option<String>,
    contact: [TextEdit; 3],
    details: [TextEdit; 5],
    created: Option<String>,
    lines: Vec<DraftLine>,
}
impl Default for Bill {
    fn default() -> Self {
        Self {
            fields: ["", "", "", "", "1", "", "", "", "", "", ""].map(TextEdit::new),
            submission: None,
            preview: None,
            queue: TextEdit::new(""),
            path: TextEdit::new(""),
            directory: reports::Directory::default(),
            account: None,
            payment_fields: [""; 6].map(TextEdit::new),
            capture: None,
            pairing: None,
            history: None,
            parked: Default::default(),
            receipt: false,
            debt: false,
            confirm_discard: false,
            edit_line: None,
            receipt_query: TextEdit::new(""),
            history_query: TextEdit::new(""),
            recovery: None,
            last: None,
            saved: false,
            counter: false,
            payment: "Paid".into(),
            message: String::new(),
            failed: false,
            buyer: None,
            profile: None,
            contact: [""; 3].map(TextEdit::new),
            details: [""; 5].map(TextEdit::new),
            created: None,
            lines: vec![],
        }
    }
}
impl Bill {
    pub(in crate::desktop::startup::shell) fn leave_editor(&mut self) {
        self.confirm_discard = false;
        self.edit_line = None;
        self.debt = false;
        self.receipt = false;
        self.receipt_query = TextEdit::new("");
        self.parked = Default::default();
        self.capture = None;
        self.pairing = None;
        self.preview = None;
        self.path = TextEdit::new("");
        self.directory = reports::Directory::default();
        self.account = None;
        self.payment_fields = [""; 6].map(TextEdit::new);
        self.history = None;
        self.profile = None;
        self.contact = [""; 3].map(TextEdit::new);
        self.details = [""; 5].map(TextEdit::new);
    }

    pub(super) fn created_item(&mut self, key: String, name: &str) {
        self.fields[3] = TextEdit::new(name);
        self.created = Some(key);
    }
    pub(in crate::desktop::startup::shell) fn start(&mut self, session: &Session, id: u64) {
        if self.submission.is_none()
            && self.recovery.is_none()
            && let (Ok((date, _)), Ok(key)) = (session.draft_defaults(id), uuid())
        {
            let date = if std::env::args_os().any(|a| a == "--snap")
                && std::env::var("SHOPPI_INVOICE_AS_OF").as_deref() == Ok("2026-03-31")
            {
                "2026-03-31"
            } else {
                &date
            };
            self.fields[1] = TextEdit::new(date);
            self.submission = Some(key);
            self.last = Some(self.snapshot());
        }
    }

    pub(in crate::desktop::startup::shell) fn recovering(&self) -> bool {
        self.recovery.is_some()
    }

    pub(in crate::desktop::startup::shell) fn pending_receipt(&self) -> bool {
        self.history.as_ref().is_some_and(|h| h.pending)
    }

    fn snapshot(&self) -> Draft {
        Draft {
            submission: self.submission.unwrap_or_default(),
            fields: self.fields.each_ref().map(|e| e.text.to_string()),
            buyer: self.buyer.clone(),
            created: self.created.clone(),
            lines: self.lines.clone(),
            counter: self.counter,
            payment: self.payment.clone(),
            profile: self.profile.clone(),
            contact: self.contact.each_ref().map(|e| e.text.to_string()),
        }
    }

    pub(in crate::desktop::startup::shell) fn flush(&mut self, session: &Session, id: u64) {
        let Some(prev) = &self.last else { return };
        if prev
            .fields
            .iter()
            .zip(&self.fields)
            .all(|(a, b)| a == b.text.as_str())
            && prev
                .contact
                .iter()
                .zip(&self.contact)
                .all(|(a, b)| a == b.text.as_str())
            && prev.buyer == self.buyer
            && prev.created == self.created
            && prev.profile == self.profile
            && prev.payment == self.payment
            && prev.counter == self.counter
            && prev.lines == self.lines
        {
            self.failed = false;
            return;
        }
        let draft = self.snapshot();
        self.failed = session.autosave(id, &draft).is_err();
        if !self.failed {
            self.saved = true;
            self.last = Some(draft);
        }
    }
}

impl Startup {
    pub(in crate::desktop::startup) fn offer_recovery(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        match session.pending_invoice(id) {
            Ok(Some(key)) => {
                self.navigate("/app/invoices", tx);
                self.open_history(Some(key), tx);
                return;
            }
            Err(_) => return self.feedback("Cannot check the last submission.", tx),
            Ok(None) => {}
        }
        match session.recover(id) {
            Ok(Some(d)) => {
                self.shell.bill.recovery = Some(d);
                self.navigate("/app/invoices", tx);
                tx.focus_when_shown("resume-draft", true);
            }
            Ok(None) => {}
            Err(_) => self.feedback("Cannot read the saved invoice. Sign in again.", tx),
        }
    }

    fn resume_bill(&mut self, tx: &mut Tx) {
        let b = &mut self.shell.bill;
        let Some(d) = b.recovery.take() else { return };
        b.last = Some(d.clone());
        b.saved = true;
        b.fields = d.fields.map(|v| TextEdit::new(&v));
        b.contact = d.contact.map(|v| TextEdit::new(&v));
        b.submission = Some(d.submission);
        b.profile = d.profile;
        b.buyer = d.buyer;
        b.created = d.created;
        b.lines = d.lines;
        b.payment = d.payment;
        b.counter = d.counter;
        if b.profile.is_some() {
            tx.focus_when_shown("contact-0", true)
        } else {
            self.focus_product(tx)
        }
    }

    fn discard_bill(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let b = &mut self.shell.bill;
        if let Some(key) = b
            .recovery
            .as_ref()
            .map(|d| d.submission)
            .or(b.submission.filter(|_| b.saved))
            && session.discard(self.companies[*i].id, key).is_err()
        {
            return self.feedback("Could not discard the invoice.", tx);
        }
        self.shell.bill = Bill::default();
        self.navigate("/app/dashboard", tx);
    }

    fn post_bill(&mut self, tx: &mut Tx, print: bool) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let b = &mut self.shell.bill;
        if b.pairing.is_some() || b.capture.is_some() {
            return self.feedback("Review or cancel pending scans before posting.", tx);
        }
        b.flush(session, id);
        if b.failed {
            return self.feedback("Save failed. Retry after checking storage.", tx);
        }
        match session.checkout(id, &b.snapshot()) {
            Ok(r) => {
                let acknowledged = session.acknowledge(id, &r.invoice).is_ok();
                *b = Bill::default();
                b.start(session, id);
                b.message = format!(
                    "Posted {} · ₹{} · Due ₹{}{}",
                    r.number,
                    decimal(r.totals.grand),
                    decimal(r.due),
                    if r.negative {
                        " · Warning: negative stock"
                    } else {
                        ""
                    }
                );
                if !acknowledged {
                    b.message
                        .push_str(" · Confirmation pending. Sign in again.");
                }
                tx.scroll_to("workspace", 0., 0.);
                b.recent();
                tx.focus_when_shown("start-invoice", true);
                if print {
                    self.open_history(Some(r.invoice.clone()), tx);
                    if acknowledged && let Some(browser) = &mut self.shell.bill.history {
                        browser.pending = false;
                    }
                    self.preview_document(preview::Source::Invoice(r.invoice), tx);
                }
            }
            Err(e) => {
                b.message = e.to_string();
                tx.scroll_to("billing-body", 0., 0.);
                tx.focus_when_shown("bill-0", true);
            }
        }
    }

    pub(super) fn focus_product(&self, tx: &mut Tx) {
        tx.focus_when_shown("bill-3", true);
        tx.scroll_center("bill-3");
    }
    pub(in crate::desktop::startup::shell) fn dismiss_editor(&mut self, tx: &mut Tx) -> bool {
        if self.shell.bill.preview.is_some() {
            self.close_preview(tx);
            return true;
        }
        if std::mem::take(&mut self.shell.bill.confirm_discard) {
            tx.focus_when_shown("discard", true);
            return true;
        }
        if let Some((index, _)) = self.shell.bill.edit_line.take() {
            tx.focus_when_shown(format!("edit-line-{index}"), true);
            return true;
        }
        if let Some(editor) = self.shell.bill.account.take() {
            let b = &mut self.shell.bill;
            let focus = if b.receipt {
                "receipt-search".to_string()
            } else if b.debt {
                format!("debt-{}", editor.buyer)
            } else if b.directory.outstanding && editor.saved() {
                "bill-0".to_owned()
            } else {
                format!("payments-{}", editor.buyer)
            };
            b.debt = false;
            self.shell.bill.payment_fields = [""; 6].map(TextEdit::new);
            tx.focus_when_shown(focus, true);
            return true;
        }
        if self.shell.bill.capture.take().is_some() || self.shell.bill.pairing.take().is_some() {
            tx.focus_when_shown("bill-10", true);
            return true;
        }
        if self.shell.bill.history.is_some() && self.shell.current.slug == "invoices" {
            self.close_history(tx);
            return true;
        }
        if self.shell.inventory.picking || self.shell.inventory.product.is_some() {
            self.close_record(tx);
            return true;
        }
        if let Some(form) = &mut self.shell.inventory.form {
            if !form.picker.is_empty() {
                tx.focus_when_shown(format!("choose-{}", form.picker), true);
                tx.scroll_center(format!("choose-{}", form.picker));
                form.picker = "";
            } else {
                self.close_record(tx)
            }
            return true;
        }
        if self.shell.current.slug == "suppliers"
            && let Some((key, _)) = self.shell.inventory.history.take()
        {
            tx.focus_when_shown(format!("history-{key}"), true);
            return true;
        }
        if self.shell.current.slug == "purchase-orders" {
            return self.back_order(tx);
        }
        if !self.shell.bill.directory.drawer.is_empty() {
            let key = std::mem::take(&mut self.shell.bill.directory.drawer);
            tx.focus_when_shown(format!("history-{key}"), true);
            return true;
        }
        if let Some(key) = self.shell.bill.profile.take() {
            tx.focus_when_shown(
                if key.is_empty() {
                    "new-customer".into()
                } else {
                    format!("edit-{key}")
                },
                true,
            );
            return true;
        }
        if self.shell.current.slug == "invoices" && !self.shell.bill.recovering() {
            self.shell.bill.receipt = false;
            self.shell.bill.receipt_query = TextEdit::new("");
            self.open_history(None, tx);
            tx.focus_when_shown("start-invoice", true);
            return true;
        }
        false
    }

    fn save_profile(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let b = &mut self.shell.bill;
        let Some(key) = &b.profile else { return };
        let [name, phone, village] = &b.contact;
        let [email, address, state, postal, gstin] = &b.details;
        let contact = crate::store::inventory::Contact {
            email: email.text.trim().into(),
            address: address.text.trim().into(),
            state: state.text.trim().into(),
            postal: postal.text.trim().into(),
            gstin: gstin.text.trim().to_ascii_uppercase(),
        };
        if name.text.trim().is_empty() {
            return self.feedback("Enter a customer name.", tx);
        }
        if let Err(reason) = contact.validate(phone.text.trim()) {
            return self.feedback(reason, tx);
        }
        let Ok(key) = session.save_customer_profile(
            self.companies[*i].id,
            key,
            &name.text,
            &phone.text,
            &village.text,
            &contact,
        ) else {
            return self.feedback("Check customer details.", tx);
        };
        let invoice = self.shell.current.slug == "invoices";
        if invoice {
            b.fields[7] = TextEdit::new("");
            b.buyer = Some(Buyer::Existing {
                id: key,
                label: name.text.to_string(),
            })
        }
        if invoice {
            b.fields[0] = TextEdit::new("");
            b.profile = None;
            self.focus_product(tx);
        } else {
            let focus = b
                .profile
                .take()
                .filter(|key| !key.is_empty())
                .filter(|key| {
                    session
                        .customers(self.companies[*i].id, &b.fields[0].text)
                        .is_ok_and(|rows| {
                            rows.iter()
                                .skip(b.directory.page * 25)
                                .take(25)
                                .any(|c| &c.id == key)
                        })
                })
                .map_or_else(|| "bill-0".into(), |key| format!("edit-{key}"));
            tx.focus_when_shown(focus, true);
        }
    }

    fn new_customer(&mut self, tx: &mut Tx) {
        let b = &mut self.shell.bill;
        b.details = [""; 5].map(TextEdit::new);
        b.contact = [
            TextEdit::new(&b.fields[0].text),
            TextEdit::new(""),
            TextEdit::new(""),
        ];
        b.profile = Some(String::new());
        tx.focus_when_shown("contact-0", true);
    }

    fn apply_line(&mut self, tx: &mut Tx) {
        let b = &mut self.shell.bill;
        let Some((n, fields)) = &b.edit_line else {
            return;
        };
        let mut updated = b.lines[*n].clone();
        let Some(units) = fields[0].text.trim().parse::<i64>().ok().filter(|v| *v > 0) else {
            tx.focus("line-field-0", true);
            return self.feedback("Enter a positive whole quantity.", tx);
        };
        updated.units = units;
        if let Err(message) = updated.validate_serials() {
            tx.focus("line-field-0", true);
            return self.feedback(message, tx);
        }
        let Some(price) = hundredths(&fields[1].text)
            .filter(|v| !fields[1].text.trim().is_empty() && v.checked_mul(units).is_some())
        else {
            tx.focus("line-field-1", true);
            return self.feedback("Enter a valid unit price.", tx);
        };
        let Some(rate) = hundredths(&fields[2].text)
            .filter(|v| !fields[2].text.trim().is_empty() && *v <= 10000)
        else {
            tx.focus("line-field-2", true);
            return self.feedback("Enter GST between 0 and 100%.", tx);
        };
        updated.product.price = price;
        updated.product.gst = rate;
        b.lines[*n] = updated;
        self.dismiss_editor(tx);
    }

    fn add_line(&mut self, tx: &mut Tx) {
        self.enter_line(tx, false)
    }

    fn capture_serial(&mut self, tx: &mut Tx) {
        self.enter_line(tx, true)
    }

    fn enter_line(&mut self, tx: &mut Tx, scanning: bool) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let b = &mut self.shell.bill;
        if b.pairing.is_some() || b.capture.is_some() {
            return self.feedback("Review or cancel pending scans before adding the line.", tx);
        }
        let f = &b.fields;
        if session.validate_date(id, &f[1].text).is_err() {
            tx.focus("bill-1", true);
            return self.feedback("Enter a real date such as 09/12/2026.", tx);
        }
        if !f[0].text.trim().is_empty() {
            return self.feedback("Choose a customer or walk-in.", tx);
        }
        let product = if let Some(key) = &b.created {
            session.catalog_item(id, key)
        } else {
            session.exact_item(id, &f[3].text)
        };
        let product = match product {
            Ok(item) => item,
            Err(e) => {
                b.message = e.to_string();
                self.focus_product(tx);
                return;
            }
        };
        match line(&product, &f[4].text, &f[5].text, &f[6].text) {
            Ok(mut row) => {
                if !f[10].text.trim().is_empty() {
                    row.serials = f[10]
                        .text
                        .trim_end()
                        .strip_suffix(',')
                        .unwrap_or(&f[10].text)
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .collect();
                    if let Err(message) = row.validate_serials() {
                        tx.focus("bill-10", true);
                        return self.feedback(message, tx);
                    }
                }
                if scanning && row.serials.len() < 50 && (row.serials.len() as i64) < row.units {
                    if !row.serials.is_empty() {
                        // Keep the focused Rune editor alive across scanner Enter events.
                        b.fields[10].replace_text_recorded(format!("{},", row.serials.join(",")));
                    }
                    tx.focus_when_shown("bill-10", true);
                    tx.scroll_center("bill-10");
                    return;
                }
                b.message.clear();
                b.lines.push(row);
                b.fields[10] = TextEdit::new("");
            }
            Err(message) => return self.feedback(message, tx),
        }
        b.created = None;
        for (i, value) in ["", "1", "", ""].into_iter().enumerate() {
            b.fields[i + 3] = TextEdit::new(value)
        }
        self.focus_product(tx);
    }
}

pub(in crate::desktop::startup::shell) fn view(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let b = &s.shell.bill;
    if let Some(preview) = &b.preview {
        return preview.view(el, s, p, width);
    }
    let invoice = s.shell.current.slug == "invoices";
    if invoice && let Some(browser) = &b.history {
        return browser.view(el, p, session, id, &b.history_query, width);
    }
    if invoice && b.recovering() {
        return el
            .child(caption("Unfinished invoice").wrap())
            .child(button(p, "resume-draft", "Resume", Startup::resume_bill))
            .child(button(p, "discard", "Discard draft", Startup::discard_bill));
    }
    if invoice && !b.message.is_empty() {
        el = el.child(
            caption(b.message.clone())
                .role("status")
                .label(b.message.clone())
                .wrap(),
        )
    }
    if invoice && (b.capture.is_some() || b.pairing.is_some()) {
        if let Some(pair) = &b.pairing {
            el = pair.view(el, p);
        } else {
            el = el.child(caption("Waiting for local capture…").role("status"));
        }
        return el.child(button(p, "cancel-scan", "Cancel capture", |s, tx| {
            s.dismiss_editor(tx);
        }));
    }
    if invoice && b.failed {
        el = el.child(caption("Autosave failed. Check storage before leaving."))
    }
    if s.shell.inventory.form.is_some() {
        return super::view(el, s, p, session, id);
    }
    if b.profile.is_some() {
        for (n, label) in ["Customer name", "Phone", "Village or city"]
            .into_iter()
            .enumerate()
        {
            el = el.child(caption(label)).child(
                inventory_field(p, &b.contact[n], label.into())
                    .key(format!("contact-{n}"))
                    .w_full()
                    .on_edit(move |s: &mut Startup| &mut s.shell.bill.contact[n]),
            );
        }
        if !invoice {
            for (n, label) in ["Email", "Address", "State", "Postal code", "GSTIN"]
                .into_iter()
                .enumerate()
            {
                el = el.child(caption(label)).child(
                    inventory_field(p, &b.details[n], label.into())
                        .key(format!("details-{n}"))
                        .w_full()
                        .on_edit(move |s: &mut Startup| &mut s.shell.bill.details[n]),
                );
            }
        }
        if invoice {
            el = el.child(button(p, "stage-buyer", "Create with invoice", |s, tx| {
                let b = &mut s.shell.bill;
                let name = b.contact[0].text.trim().to_string();
                if name.is_empty() {
                    return s.feedback("Enter a customer name.", tx);
                }
                b.buyer = Some(Buyer::New {
                    name,
                    phone: b.contact[1].text.to_string(),
                    village: b.contact[2].text.to_string(),
                });
                b.fields[7] = TextEdit::new("");
                b.profile = None;
                b.fields[0] = TextEdit::new("");
                s.focus_product(tx);
            }));
        }
        return el
            .child(button(
                p,
                "save-profile",
                "Save customer",
                Startup::save_profile,
            ))
            .child(button(p, "cancel-profile", "Cancel", |s, tx| {
                s.dismiss_editor(tx);
            }));
    }
    if b.confirm_discard {
        return el
            .child(caption("Discard this invoice and its saved draft?").wrap())
            .child(button(p, "keep-draft", "Keep editing", |s, tx| {
                s.dismiss_editor(tx);
            }))
            .child(button(
                p,
                "confirm-discard",
                "Discard invoice",
                Startup::discard_bill,
            ));
    }
    if let Some((_, fields)) = &b.edit_line {
        for (n, label) in ["Quantity", "Unit price (₹)", "GST (%)"]
            .into_iter()
            .enumerate()
        {
            el = el.child(caption(label)).child(
                inventory_field(p, &fields[n], label.into())
                    .key(format!("line-field-{n}"))
                    .w_full()
                    .on_edit(move |s: &mut Startup| {
                        &mut s.shell.bill.edit_line.as_mut().unwrap().1[n]
                    }),
            );
        }
        return el.child(button(
            p,
            "apply-line",
            "Apply changes",
            Startup::apply_line,
        ));
    }
    let paired = width >= 700.;
    let section = |title: &'static str| {
        rune::col()
            .gap(8.)
            .w(if paired {
                (width - 50.) / 2.
            } else {
                width - 34.
            })
            .child(caption(title).font(rune::TextStyle::new(14., 600.)))
    };
    let mut buyer = section("Customer Details")
        .child(
            caption(format!(
                "New Invoice · Draft · {}",
                b.buyer.as_ref().map_or("Walk-in", Buyer::label)
            ))
            .wrap(),
        )
        .child(
            inventory_field(p, &b.fields[0], "Find customer".into())
                .key("bill-0")
                .placeholder("Search name, phone, village or GSTIN…", p.muted_foreground)
                .border(1., p.input)
                .radius(10.)
                .w_full()
                .on_edit(|s: &mut Startup| &mut s.shell.bill.fields[0]),
        )
        .child(button(
            p,
            "new-customer",
            "New customer",
            Startup::new_customer,
        ))
        .child(button(p, "walk-in", "Walk-in", |s, tx| {
            s.shell.bill.buyer = None;
            s.shell.bill.fields[7] = TextEdit::new("");
            s.shell.bill.fields[0] = TextEdit::new("");
            tx.focus("bill-1", true);
        }));
    if !b.fields[0].text.trim().is_empty() {
        let Ok(rows) = session.customers(id, &b.fields[0].text) else {
            return el.child(caption("Cannot load customers."));
        };
        for c in rows.into_iter().take(12) {
            let info = reports::identity(&c);
            buyer = buyer.child(button(
                p,
                &format!("buyer-{}", c.id),
                &format!("Choose {info}"),
                move |s, tx| {
                    let b = &mut s.shell.bill;
                    b.buyer = Some(Buyer::Existing {
                        id: c.id.clone(),
                        label: info.clone(),
                    });
                    b.fields[7] = TextEdit::new("");
                    b.fields[0] = TextEdit::new("");
                    tx.focus_when_shown("bill-1", true);
                },
            ));
        }
    }
    let mut config = section("Invoice & Payment Config");
    for (n, label) in [(1, "Invoice date"), (2, "Invoice number")] {
        config = config.child(caption(label)).child(
            inventory_field(p, &b.fields[n], label.into())
                .key(format!("bill-{n}"))
                .border(1., p.input)
                .radius(10.)
                .w_full()
                .on_edit(move |s: &mut Startup| &mut s.shell.bill.fields[n]),
        );
    }
    if let Ok(hint) = session.invoice_hint(id, &b.fields[1].text) {
        config = config.child(caption(format!("Next number {hint} · unconfirmed")).wrap());
    }
    config = config.child(caption(format!("Payment · {}", b.payment)).color(p.primary));
    let top = if paired { rune::row() } else { rune::col() };
    el = el
        .child(
            top.padding(16.)
                .gap(16.)
                .radius(12.)
                .border(1., p.border)
                .fill(p.muted.alpha(0.25))
                .child(buyer)
                .child(config),
        )
        .child(caption("Invoice Items").font(rune::TextStyle::new(16., 600.)));
    for (index, row) in b.lines.iter().enumerate() {
        let product = &row.product;
        let mut parts = vec![format!("{}. {}", index + 1, product.name)];
        if !product.model.is_empty() {
            parts.push(product.model.clone());
        }
        parts.push(format!("{} × ₹{}", row.units, decimal(product.price)));
        if let Some(discount) = row.discount {
            parts.push(format!("Discount {}%", decimal(discount)));
        }
        if !row.note.is_empty() {
            parts.push(row.note.clone());
        }
        if !row.serials.is_empty() {
            parts.push(format!("Serials: {}", row.serials.join(", ")));
        }
        parts.push(format!("GST {}%", decimal(product.gst)));
        let label = parts.join(" · ");
        el = el
            .child(
                caption(label.clone())
                    .label(label)
                    .wrap()
                    .padding(10.)
                    .fill(p.muted)
                    .radius(8.),
            )
            .child(button(
                p,
                &format!("edit-line-{index}"),
                &format!("Edit line {}", index + 1),
                move |s, tx| {
                    let b = &mut s.shell.bill;
                    let l = &b.lines[index];
                    b.edit_line = Some((
                        index,
                        [
                            TextEdit::new(&l.units.to_string()),
                            TextEdit::new(&decimal(l.product.price)),
                            TextEdit::new(&decimal(l.product.gst)),
                        ],
                    ));
                    tx.focus_when_shown("line-field-0", true);
                },
            ))
            .child(button(
                p,
                &format!("remove-{index}"),
                &format!("Remove line {}", index + 1),
                move |s, _| {
                    s.shell.bill.lines.remove(index);
                },
            ));
    }
    let group = || {
        if paired {
            rune::row().center_y()
        } else {
            rune::col()
        }
        .gap(8.)
    };
    let field = |n: usize, label: &'static str| {
        let edit = inventory_field(p, &b.fields[n], label.into())
            .key(format!("bill-{n}"))
            .border(1., p.input)
            .radius(10.)
            .w_full()
            .on_edit(move |s: &mut Startup| {
                if n == 3 {
                    s.shell.bill.created = None;
                }
                &mut s.shell.bill.fields[n]
            });
        let edit = match n {
            3 => edit
                .placeholder("Scan or enter barcode / model / SKU", p.muted_foreground)
                .on_submit(Startup::add_line),
            10 => edit.on_submit(Startup::capture_serial),
            _ => edit,
        };
        rune::col()
            .gap(5.)
            .child(caption(label).font(rune::TextStyle::new(12., 500.)).wrap())
            .child(edit)
    };
    let each = if paired { (width - 16.) / 3. } else { width };
    el = el
        .child(
            group()
                .child(field(3, "Product, model or barcode").w(if paired {
                    width - 150.
                } else {
                    width
                }))
                .child(button(p, "inline-item", "New item", Startup::new_record).w(142.)),
        )
        .child(
            group()
                .child(field(4, "Quantity").w(each))
                .child(field(5, "Line discount (%)").w(each))
                .child(field(6, "Service note").w(each)),
        )
        .child(button(p, "add-line", "Add line", Startup::add_line).w(138.))
        .child(field(10, "Serial numbers for next line (comma separated)").w(width))
        .child(capture::controls(group(), p, each))
        .child(
            group()
                .child(field(7, "Buyer state").w(each))
                .child(field(8, "Place of supply").w(each))
                .child(field(9, "Partial collection (₹)").w(each)),
        );
    match session.preview(
        id,
        &b.lines,
        &b.fields[7].text,
        &b.fields[8].text,
        b.counter,
    ) {
        Ok(t) => {
            let label = format!(
                "Taxable ₹{} · CGST ₹{} · SGST ₹{} · IGST ₹{} · Total ₹{} · {}",
                decimal(t.taxable),
                decimal(t.cgst),
                decimal(t.sgst),
                decimal(t.igst),
                decimal(t.grand),
                b.payment
            );
            let mut totals = rune::col()
                .gap(8.)
                .label(label)
                .padding(16.)
                .radius(12.)
                .border(1., p.primary.alpha(0.20))
                .fill(p.primary.alpha(0.05));
            let adjustment = t.grand - t.taxable - t.cgst - t.sgst - t.igst;
            for (name, amount) in [
                ("Taxable Value", t.taxable),
                ("CGST", t.cgst),
                ("SGST", t.sgst),
                ("IGST", t.igst),
                ("Round Off", adjustment),
                ("Grand Total", t.grand),
            ] {
                if (name == "Round Off" && amount == 0)
                    || (name == "IGST" && t.igst == 0)
                    || (matches!(name, "CGST" | "SGST") && t.igst > 0)
                {
                    continue;
                }
                let grand = name == "Grand Total";
                if grand {
                    totals = totals.child(rune::col().h(1.).w_full().fill(p.border));
                }
                let font = if grand {
                    rune::TextStyle::new(16., 700.)
                } else {
                    rune::TextStyle::new(12., 500.)
                };
                totals = totals.child(
                    rune::row()
                        .center_y()
                        .child(
                            caption(name)
                                .w((width - 36.) * 0.42)
                                .font(font.clone())
                                .wrap(),
                        )
                        .child(
                            caption(format!("₹{}", reports::money(amount)))
                                .w((width - 36.) * 0.58)
                                .align(rune::Align::End)
                                .font(font.mono())
                                .wrap()
                                .color(if grand { p.primary } else { p.foreground }),
                        ),
                );
            }
            el = el.child(totals);
        }
        Err(_) => el = el.child(caption("Check store state, place of supply and amounts.").wrap()),
    }
    let action_width = if paired { (width - 24.) / 4. } else { width };
    let mut payment = group().child(
        button(
            p,
            "counter",
            if b.counter {
                "Counter sale on"
            } else {
                "Counter sale off"
            },
            |s, _| s.shell.bill.counter ^= true,
        )
        .w(action_width),
    );
    for method in ["Paid", "Partial", "Unpaid"] {
        let option = button(p, method, method, move |s, _| {
            s.shell.bill.payment = method.into()
        })
        .w(action_width);
        payment = payment.child(if b.payment == method {
            option.border(1., p.primary).fill(p.accent)
        } else {
            option
        });
    }
    el.child(caption("Payment").font(rune::TextStyle::new(14., 600.)))
        .child(payment)
        .child(
            group()
                .child(
                    button(p, "save", "Post invoice", |s, tx| s.post_bill(tx, false))
                        .key("post-sale")
                        .w(action_width),
                )
                .child(
                    button(p, "discard", "Discard draft", |s, tx| {
                        s.shell.bill.confirm_discard = true;
                        tx.focus_when_shown("keep-draft", true);
                    })
                    .w(action_width),
                )
                .child(
                    button(p, "history", "Invoice history", |s, tx| {
                        s.open_history(None, tx)
                    })
                    .w(action_width),
                )
                .child(
                    button(p, "save-print", "Save & Print", |s, tx| {
                        s.post_bill(tx, true)
                    })
                    .w(action_width),
                ),
        )
}

pub(in crate::desktop::startup) fn report_pdf(
    company: &str,
    report: &crate::cloud::Report,
    path: &std::path::Path,
) -> std::io::Result<()> {
    use std::io::Write;
    if !path.is_absolute() || path.extension().and_then(|x| x.to_str()) != Some("pdf") {
        return Err(std::io::Error::other("Choose a new PDF path"));
    }
    let document = paper::Document {
        title: report.title.clone(),
        header: vec![company.to_owned()],
        columns: report.columns.clone(),
        rows: report.rows.clone(),
        footer: vec![format!("{} records on this page", report.rows.len())],
    };
    let bytes = paper::pdf(&document.html(paper::Paper::A4))?;
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(&bytes)?;
    file.sync_all()
}

#[test]
fn cloud_report_prints_only_the_selected_page_to_a_new_pdf() -> std::io::Result<()> {
    let Some(dir) = std::env::var_os("SHOPPI_PROOF") else {
        return Ok(());
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("cloud-page.pdf");
    let report = crate::cloud::Report {
        title: "Stock · Page 2".into(),
        columns: vec!["Name".into(), "Units".into()],
        rows: vec![vec!["Desk & shelf".into(), "3".into()]],
    };
    report_pdf("Synthetic South", &report, &path)?;
    assert!(report_pdf("Synthetic South", &report, &path).is_err());
    Ok(())
}
