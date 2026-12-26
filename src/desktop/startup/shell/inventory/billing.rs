use super::*;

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

struct DraftLine {
    product: Item,
    units: i64,
    discount: Option<i64>,
    note: String,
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
    })
}

pub(in crate::desktop::startup::shell) struct Bill {
    fields: [TextEdit; 7],
    hint: Option<i64>,
    buyer: Option<(String, String)>,
    profile: Option<String>,
    contact: [TextEdit; 3],
    created: Option<String>,
    lines: Vec<DraftLine>,
}
impl Default for Bill {
    fn default() -> Self {
        Self {
            fields: ["", "", "", "", "1", "", ""].map(TextEdit::new),
            hint: None,
            buyer: None,
            profile: None,
            contact: [""; 3].map(TextEdit::new),
            created: None,
            lines: vec![],
        }
    }
}
impl Bill {
    pub(in crate::desktop::startup::shell) fn leave_editor(&mut self) {
        self.profile = None;
        self.contact = [""; 3].map(TextEdit::new);
    }

    pub(super) fn created_item(&mut self, key: String, name: &str) {
        self.fields[3] = TextEdit::new(name);
        self.created = Some(key);
    }
    pub(in crate::desktop::startup::shell) fn start(&mut self, session: &Session, id: u64) {
        if self.hint.is_none()
            && let Ok((date, next)) = session.draft_defaults(id)
        {
            self.fields[1] = TextEdit::new(&date);
            self.hint = Some(next)
        }
    }
}

impl Startup {
    pub(super) fn focus_product(&self, tx: &mut Tx) {
        tx.focus_when_shown("bill-3", true);
        tx.scroll_center("bill-3");
    }
    pub(in crate::desktop::startup::shell) fn dismiss_editor(&mut self, tx: &mut Tx) -> bool {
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
        if self.shell.bill.profile.take().is_some() {
            tx.focus_when_shown("bill-0", true);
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
        let Ok(key) = session.save_customer(
            self.companies[*i].id,
            key,
            &name.text,
            &phone.text,
            &village.text,
        ) else {
            return self.feedback("Check customer details.", tx);
        };
        let invoice = self.shell.current.slug == "invoices";
        if invoice {
            b.buyer = Some((key, name.text.to_string()))
        }
        b.fields[0] = TextEdit::new("");
        b.profile = None;
        if invoice {
            self.focus_product(tx);
        } else {
            tx.focus_when_shown("bill-0", true);
        }
    }

    fn add_line(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let b = &mut self.shell.bill;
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
        let Ok(product) = product else {
            return self.feedback("Enter an exact name, model or unique barcode.", tx);
        };
        match line(&product, &f[4].text, &f[5].text, &f[6].text) {
            Ok(row) => b.lines.push(row),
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
) -> El {
    let b = &s.shell.bill;
    let invoice = s.shell.current.slug == "invoices";
    if s.shell.inventory.form.is_some() {
        return super::view(el, s, p, session, id);
    }
    if b.profile.is_some() {
        for (n, label) in ["Customer name", "Phone", "Village"]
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
    if invoice {
        let buyer = b.buyer.as_ref().map_or("Walk-in", |v| v.1.as_str());
        el = el.child(caption(format!("New Invoice · Draft · {buyer}")).wrap());
    }
    el = el
        .child(caption("Find by name, phone or village"))
        .child(
            inventory_field(p, &b.fields[0], "Find customer".into())
                .key("bill-0")
                .w_full()
                .on_edit(|s: &mut Startup| &mut s.shell.bill.fields[0]),
        )
        .child(button(p, "new-customer", "New customer", |s, tx| {
            let b = &mut s.shell.bill;
            b.contact = [
                TextEdit::new(&b.fields[0].text),
                TextEdit::new(""),
                TextEdit::new(""),
            ];
            b.profile = Some(String::new());
            tx.focus_when_shown("contact-0", true);
        }));
    if invoice {
        el = el.child(button(p, "walk-in", "Walk-in", |s, tx| {
            s.shell.bill.buyer = None;
            s.shell.bill.fields[0] = TextEdit::new("");
            tx.focus("bill-1", true);
        }));
    }
    if !invoice || !b.fields[0].text.trim().is_empty() {
        let Ok(rows) = session.customers(id, &b.fields[0].text) else {
            return el.child(caption("Cannot load customers."));
        };
        for row in rows {
            let info = format!(
                "{} · {} · {} · {}",
                row.name,
                row.phone,
                row.village,
                row.id.chars().take(8).collect::<String>()
            );
            el = el
                .child(
                    caption(format!(
                        "{} purchases · ₹{} · Due ₹{}",
                        row.count,
                        decimal(row.total),
                        decimal(row.due)
                    ))
                    .wrap(),
                )
                .child(button(
                    p,
                    &format!("buyer-{}", row.id),
                    &format!("{} {info}", if invoice { "Choose" } else { "Edit" }),
                    move |s, tx| {
                        let b = &mut s.shell.bill;
                        if invoice {
                            b.buyer = Some((row.id.clone(), info.clone()));
                            b.fields[0] = TextEdit::new("");
                            tx.focus_when_shown("bill-1", true);
                        } else {
                            b.profile = Some(row.id.clone());
                            b.contact = [
                                TextEdit::new(&row.name),
                                TextEdit::new(&row.phone),
                                TextEdit::new(&row.village),
                            ];
                            tx.focus_when_shown("contact-0", true);
                        }
                    },
                ));
        }
    }
    if !invoice {
        return el;
    }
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
        let label = parts.join(" · ");
        el = el
            .child(caption(label.clone()).label(label).wrap())
            .child(button(
                p,
                &format!("remove-{index}"),
                &format!("Remove line {}", index + 1),
                move |s, _| {
                    s.shell.bill.lines.remove(index);
                },
            ));
    }
    for (n, label) in [
        "",
        "Invoice date",
        "Invoice number",
        "Product, model or barcode",
        "Quantity",
        "Line discount (%)",
        "Service note",
    ]
    .into_iter()
    .enumerate()
    .skip(1)
    {
        if n == 2
            && let Some(hint) = b.hint
        {
            el = el.child(caption(format!("Next number {hint} · unconfirmed")).wrap())
        }
        el = el.child(caption(label)).child(
            inventory_field(p, &b.fields[n], label.into())
                .key(format!("bill-{n}"))
                .w_full()
                .on_edit(move |s: &mut Startup| {
                    if n == 3 {
                        s.shell.bill.created = None
                    }
                    &mut s.shell.bill.fields[n]
                }),
        );
        if n == 3 {
            el = el.child(button(p, "inline-item", "New item", Startup::new_record))
        }
    }
    el.child(button(p, "add-line", "Add line", Startup::add_line))
        .child(button(p, "discard", "Discard draft", |s, tx| {
            s.shell.bill = Bill::default();
            s.navigate("/app/dashboard", tx);
        }))
}
