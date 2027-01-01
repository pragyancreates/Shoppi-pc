//! CreateInvoiceDialog, InvoiceCustomerSection, InvoiceGstFields and InvoiceLineItems.
use super::super::super::{control, glass, icons};
use super::*;
use crate::store::inventory::{
    Contact,
    checkout::{state_label, state_options},
    draft::InvoiceEntry,
};
use rune::{Color, TextStyle as Font, col, icon, row};
type Palette = theme::Palette;
const XS: Font = Font::new(12., 500.).lh(16.);
const SMALL: Font = Font::new(12., 400.).lh(16.);
const HEADING: Font = Font::new(14., 600.).lh(20.);
const TERMS: [&str; 3] = ["Cash Payment", "Cash / UPI", "Bank Transfer / UPI"];

pub(super) struct Entry {
    phone: TextEdit,
    gstin: TextEdit,
    address: TextEdit,
    terms: String,
    scan: TextEdit,
    pub(super) model: TextEdit,
    hsn: TextEdit,
    rate: TextEdit,
    gst: TextEdit,
    pub(super) menu: Option<&'static str>,
    pub(super) model_scan: bool,
}

impl Default for Entry {
    fn default() -> Self {
        InvoiceEntry {
            terms: TERMS[1].into(),
            phone: "+91-".into(),
            ..Default::default()
        }
        .into()
    }
}
impl From<InvoiceEntry> for Entry {
    fn from(e: InvoiceEntry) -> Self {
        Self {
            phone: TextEdit::new(&e.phone),
            gstin: TextEdit::new(&e.gstin),
            address: TextEdit::new(&e.address),
            terms: e.terms,
            scan: TextEdit::new(&e.scan),
            model: TextEdit::new(&e.model),
            hsn: TextEdit::new(&e.hsn),
            rate: TextEdit::new(&e.rate),
            gst: TextEdit::new(&e.gst),
            menu: None,
            model_scan: false,
        }
    }
}
impl Entry {
    pub(super) fn matches_saved(&self, saved: &InvoiceEntry) -> bool {
        self.phone.text.as_str() == saved.phone
            && self.gstin.text.as_str() == saved.gstin
            && self.address.text.as_str() == saved.address
            && self.terms == saved.terms
            && self.scan.text.as_str() == saved.scan
            && self.model.text.as_str() == saved.model
            && self.hsn.text.as_str() == saved.hsn
            && self.rate.text.as_str() == saved.rate
            && self.gst.text.as_str() == saved.gst
    }

    pub(super) fn snapshot(&self) -> InvoiceEntry {
        InvoiceEntry {
            phone: self.phone.text.to_string(),
            gstin: self.gstin.text.to_string(),
            address: self.address.text.to_string(),
            terms: self.terms.clone(),
            scan: self.scan.text.to_string(),
            model: self.model.text.to_string(),
            hsn: self.hsn.text.to_string(),
            rate: self.rate.text.to_string(),
            gst: self.gst.text.to_string(),
        }
    }
    pub(super) fn reset_line(&mut self) {
        for e in [
            &mut self.model,
            &mut self.hsn,
            &mut self.rate,
            &mut self.gst,
            &mut self.scan,
        ] {
            *e = TextEdit::new("");
        }
        self.menu = None;
    }
    pub(super) fn make_line(
        &self,
        item: &Item,
        f: &[TextEdit; 11],
    ) -> Result<DraftLine, &'static str> {
        let mut product = item.clone();
        if !self.model.text.trim().is_empty() {
            product.model = self.model.text.trim().into();
        }
        if !self.hsn.text.trim().is_empty() {
            product.code = self.hsn.text.trim().into();
        }
        if !self.rate.text.trim().is_empty() {
            product.price = hundredths(&self.rate.text).ok_or("Enter a valid unit price.")?;
        }
        if !self.gst.text.is_empty() {
            product.gst = hundredths(&self.gst.text)
                .filter(|v| *v <= 10000)
                .ok_or("Enter a valid GST rate.")?;
        }
        line(&product, &f[4].text, &f[5].text, &f[6].text)
    }
}
pub(super) fn display_date(date: &str) -> String {
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if date.len() == 10
        && date.starts_with("20")
        && let Some(m) = date
            .get(5..7)
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|n| months.get(n.wrapping_sub(1)))
    {
        return format!("{}-{m}-{}", &date[8..], &date[2..4]);
    }
    date.into()
}
impl Bill {
    pub(super) fn remote_supply(&self, seller: &str) -> bool {
        !self.counter
            && [&self.fields[8], &self.fields[7]]
                .iter()
                .find(|v| !v.text.trim().is_empty())
                .is_some_and(|v| state_label(&v.text) != state_label(seller))
    }
    fn selected_product(&self, session: &Session, id: u64) -> Option<Item> {
        if let Some(key) = &self.created {
            session.catalog_item(id, key).ok()
        } else if self.fields[3].text.trim().is_empty() {
            None
        } else {
            session.exact_item(id, &self.fields[3].text).ok()
        }
    }
    pub(super) fn pending_line(
        &self,
        session: &Session,
        id: u64,
    ) -> Result<DraftLine, &'static str> {
        if self.changing_product() {
            return Err("Choose a replacement or keep the current line.");
        }
        let product = self
            .selected_product(session, id)
            .ok_or("Choose a stock item or enter its exact name, barcode or SKU.")?;
        let mut line = self.sale.make_line(&product, &self.fields)?;
        if !self.fields[10].text.trim().is_empty() {
            line.serials = self.fields[10]
                .text
                .trim()
                .trim_end_matches(',')
                .split(',')
                .map(|s| s.trim().to_owned())
                .collect();
            line.validate_serials()?;
        }
        Ok(line)
    }
    pub(super) fn submission_draft(
        &self,
        session: &Session,
        id: u64,
    ) -> Result<Draft, (&'static str, &'static str)> {
        let mut draft = self.snapshot();
        if !self.sale.scan.text.trim().is_empty() {
            return Err(("barcode", "Press Enter to finish the scan."));
        }
        if !self.fields[3].text.trim().is_empty() || self.created.is_some() {
            let line = self.pending_line(session, id).map_err(|e| ("bill-3", e))?;
            draft.lines.push(line);
            draft.fields[3].clear();
            draft.fields[10].clear();
            draft.created = None;
        } else if [
            &self.sale.hsn,
            &self.sale.model,
            &self.sale.rate,
            &self.sale.gst,
            &self.fields[5],
            &self.fields[6],
            &self.fields[10],
        ]
        .iter()
        .any(|e| !e.text.trim().is_empty())
            || self.fields[4].text.trim() != "1"
        {
            return Err(("bill-3", "Finish the current line first."));
        }
        if draft.lines.is_empty() {
            return Err(("bill-3", "Add a line first."));
        }
        let entry = draft.entry.as_mut().unwrap();
        entry.phone = entry.phone.trim().to_owned();
        if entry.phone == "+91-" {
            entry.phone.clear();
        }
        entry.gstin = entry.gstin.trim().to_ascii_uppercase();
        entry.address = entry.address.trim().to_owned();
        let contact = Contact {
            gstin: entry.gstin.clone(),
            ..Default::default()
        };
        contact.validate(&entry.phone).map_err(|e| {
            (
                if e.contains("phone") {
                    "buyer-phone"
                } else {
                    "buyer-gstin"
                },
                e,
            )
        })?;
        let name = draft.fields[0].trim().to_owned();
        if !matches!(self.buyer, Some(Buyer::Existing { .. })) && !name.is_empty() {
            let matches = session
                .customers(id, &name)
                .map_err(|_| ("bill-0", "Cannot verify customer."))?;
            if matches.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
                return Err(("bill-0", "Select the matching customer before saving."));
            }
            draft.buyer = Some(Buyer::New {
                name,
                phone: entry.phone.clone(),
                village: entry.address.clone(),
            });
        } else if self.buyer.is_none()
            && (!entry.phone.is_empty() || !entry.address.is_empty() || !entry.gstin.is_empty())
        {
            return Err(("bill-0", "Enter a customer name."));
        }
        draft.fields[0].clear();
        if draft.payment == "Unpaid" && !draft.fields[9].trim().is_empty() {
            if hundredths(&draft.fields[9]) == Some(0) {
                draft.fields[9].clear();
            } else {
                draft.payment = "Partial".into();
            }
        }
        Ok(draft)
    }
    pub(super) fn populate_contact(&mut self) {
        self.fields[0] = TextEdit::new(&self.contact[0].text);
        self.sale.phone = TextEdit::new(&self.contact[1].text);
        self.sale.address = TextEdit::new(&self.contact[2].text);
        self.sale.gstin = TextEdit::new("");
    }

    pub(in crate::desktop::startup::shell::inventory) fn choose_catalog(
        &mut self,
        session: &Session,
        id: u64,
        key: &str,
        confirmed: bool,
    ) {
        match session.catalog_item(id, key) {
            Ok(item) => {
                let matched = self.created.is_none()
                    && session.exact_item(id, &self.fields[3].text).is_ok_and(|row| row.id == item.id);
                if let Err(reason) = self.select_product(&item, None, confirmed, matched) {
                    self.message = reason.into();
                }
            }
            Err(_) => self.message = "Item unavailable. Choose an active product.".into(),
        }
    }

    pub(super) fn select_product(
        &mut self,
        item: &Item,
        batch: Option<&[String]>,
        confirmed: bool,
        matched: bool,
    ) -> Result<(), &'static str> {
        let same = matched || self.created.as_ref() == Some(&item.id);
        let edited = self.fields[4].text.trim() != "1"
            || [5, 6, 10].iter().any(|&n| !self.fields[n].text.is_empty())
            || [
                &self.sale.rate,
                &self.sale.model,
                &self.sale.gst,
                &self.sale.hsn,
            ]
            .iter()
            .any(|e| !e.text.is_empty());
        if !same && edited && !confirmed {
            self.replacement = Some(item.id.clone());
            return Ok(());
        }
        let quantity = self.fields[4].text.to_string();
        let codes = if let Some(batch) = batch {
            if batch.is_empty()
                || batch
                    .iter()
                    .any(|v| v.contains(',') || v.chars().any(char::is_control))
            {
                return Err("Invalid phone serial.");
            }
            let mut row = if same {
                self.sale.make_line(item, &self.fields)?
            } else {
                line(item, &quantity, "", "")?
            };
            if same && !self.fields[10].text.trim().is_empty() {
                row.serials = self.fields[10]
                    .text
                    .trim_end()
                    .trim_end_matches(',')
                    .split(',')
                    .map(|v| v.trim().to_owned())
                    .collect();
            }
            row.serials
                .extend(batch.iter().map(|v| v.trim().to_owned()));
            row.validate_serials()?;
            Some(row.serials.join(","))
        } else {
            None
        };
        if !same {
            self.pick_product(item);
        } else if matched {
            self.created = Some(item.id.clone());
            self.fields[3] = TextEdit::new(&item.name);
        }
        if let Some(codes) = codes {
            self.fields[4] = TextEdit::new(&quantity);
            self.fields[10] = TextEdit::new(&codes);
        }
        self.replacement = None;
        self.search = None;
        self.message.clear();
        Ok(())
    }

    fn pick_product(&mut self, item: &Item) {
        for (index, value) in [(4, "1"), (5, ""), (6, ""), (10, "")] {
            self.fields[index] = TextEdit::new(value);
        }
        self.counted_item = None;
        self.search = None;
        self.created = Some(item.id.clone());
        self.fields[3] = TextEdit::new(&item.name);
        self.sale.reset_line();
        self.sale.model = TextEdit::new(&item.model);
        self.sale.hsn = TextEdit::new(&item.code);
        self.sale.rate = TextEdit::new(&decimal(item.price));
        self.sale.gst = TextEdit::new(&decimal(item.gst));
    }
}

fn scan(s: &mut Startup, tx: &mut Tx) {
    let Page::Open(session, i, ..) = &s.page else {
        return;
    };
    let b = &mut s.shell.bill;
    match session.exact_item(s.companies[*i].id, &b.sale.scan.text) {
        Ok(product) => {
            let repeat = b.counted_item.as_ref() == Some(&product.id);
            let mut added = false;
            if !b.fields[3].text.is_empty() {
                let Ok(line) = b.pending_line(session, s.companies[*i].id) else {
                    s.effect("reject", tx);
                    return s.feedback("Finish the current line first.", tx);
                };
                b.edit_lines().push(line);
                added = !repeat;
            }
            b.pick_product(&product);
            b.counted_item = Some(product.id.clone());
            b.gap = None;
            s.animate("quantity", tx);
            s.effect(Effect::Scan { added }, tx);
            tx.focus_when_shown("barcode", true);
        }
        Err(_) => {
            s.effect("reject", tx);
            s.feedback("No unique match. Check barcode, model or SKU.", tx);
        }
    }
}

fn grid(wide: bool, gap: f32) -> El {
    (if wide { row() } else { col() }).gap(gap)
}
fn panel(p: &Palette, w: f32) -> El {
    col()
        .w(w)
        .padding(17.)
        .gap(12.)
        .fill(p.card)
        .radius(16.)
        .border(1., p.border)
}
fn title(p: &Palette, t: &str, w: f32) -> El {
    col()
        .w(w)
        .gap(4.)
        .child(caption(t.to_owned()).font(HEADING))
        .child(col().w(w).h(1.).fill(p.border.alpha(0.5)))
}
fn labelled(label: &str, field: El, w: f32) -> El {
    col()
        .w(w)
        .gap(4.)
        .child(
            row()
                .w(w)
                .min_h(24.)
                .center_y()
                .child(caption(label.to_owned()).w(w).font(XS).wrap()),
        )
        .child(field)
}
fn input(p: &Palette, e: &TextEdit, key: &str, name: &str, hint: &str, w: f32, mono: bool) -> El {
    let style = match key {
        "bill-2" => Font::new(14., 600.).mono(),
        "rate" => Font::new(14., 700.).mono(),
        "bill-4" => Font::new(14., 700.),
        "bill-5" => theme::BODY,
        _ if mono => theme::FIGURE,
        _ => theme::BODY,
    };
    rune::text_input(e, style)
        .single_line()
        .key(key.to_owned())
        .label(name.to_owned())
        .placeholder(hint.to_owned(), p.muted_foreground)
        .size(w, 32.)
        .px(12.)
        .py(7.)
        .radius(10.)
        .border(1., p.input)
        .fill(
            if matches!(
                key,
                "hsn" | "rate" | "bill-3" | "bill-4" | "bill-5" | "model" | "bill-10"
            ) {
                p.card
            } else {
                p.background
            },
        )
        .shadow(1., 2., Color::default().alpha(0.08))
        .color(p.foreground)
        .focus_ring(1., 0., p.ring)
}
fn field(b: &Bill, p: &Palette, n: usize, name: &str, hint: &str, w: f32) -> El {
    let e = input(
        p,
        if n == 3 {
            b.search.as_ref().unwrap_or(&b.fields[n])
        } else {
            &b.fields[n]
        },
        &format!("bill-{n}"),
        name,
        hint,
        w,
        matches!(n, 1 | 2 | 4 | 5 | 10),
    )
    .on_edit(move |s: &mut Startup| {
        let b = &mut s.shell.bill;
        if n == 3 {
            b.counted_item = None;
            b.replacement = None;
            if b.created.is_some() {
                let current = b.fields[3].text.to_string();
                return b.search.get_or_insert_with(|| TextEdit::new(&current));
            }
        }
        if n == 0 && b.buyer.take().is_some() {
            b.fields[8] = TextEdit::new("");
            b.counter = false;
            b.sale.phone = TextEdit::new("+91-");
            b.sale.gstin = TextEdit::new("");
            b.sale.address = TextEdit::new("");
            b.fields[7] = TextEdit::new("");
        }
        &mut b.fields[n]
    });
    match n {
        3 | 6 => e.on_submit(Startup::add_line),
        10 => e.on_submit(Startup::capture_serial),
        _ => e,
    }
}
fn outline(el: El, p: &Palette) -> El {
    el.radius(12.)
        .border(1., p.input)
        .fill(p.card)
        .hover(p.accent)
        .center()
        .shadow(1., 2., Color::default().alpha(0.09))
}
fn menu(
    b: &Bill,
    p: &Palette,
    key: &'static str,
    label: &str,
    value: &str,
    width: f32,
    options: Vec<(String, String)>,
) -> El {
    let open = b.sale.menu == Some(key);
    let toggle = control(p, key, &format!("{label} · {value}"), move |s, tx| {
        s.shell.bill.sale.menu = if open { None } else { Some(key) };
        if !open {
            tx.focus_when_shown(format!("{key}-0"), true);
        }
    });
    let mut group = col().w(width).child(
        outline(toggle, p).size(width, 32.).radius(10.).child(
            row()
                .center_y()
                .child(caption(value.to_owned()).font(SMALL).w(width - 40.).wrap())
                .child(icon(&icons::DOWN, 16.).color(p.muted_foreground)),
        ),
    );
    if open {
        let mut list = col()
            .key(format!("{key}-list"))
            .w(width)
            .padding(4.)
            .h((options.len() as f32 * 32. + 8.).min(192.))
            .scroll(rune::ScrollSpec::default())
            .fill(p.popover)
            .radius(10.)
            .border(1., p.border);
        for (i, (code, text)) in options.into_iter().enumerate() {
            list = list.child(
                control(p, &format!("{key}-{i}"), &text, move |s, tx| {
                    let b = &mut s.shell.bill;
                    match key {
                        "buyer-state" => b.fields[7] = TextEdit::new(&code),
                        "delivery-state" => {
                            b.fields[8] = TextEdit::new(&code);
                            b.counter = false;
                        }
                        "terms" => b.sale.terms = code.clone(),
                        _ => b.sale.gst = TextEdit::new(&code),
                    }
                    b.sale.menu = None;
                    tx.focus_when_shown(key, true);
                })
                .w(width - 8.)
                .min_h(32.)
                .px(6.)
                .center_y()
                .hover(p.accent)
                .child(caption(text).font(SMALL).wrap()),
            );
        }
        group = group.child(list);
    }
    labelled(label, group, width)
}
fn state_picker(
    b: &Bill,
    p: &Palette,
    key: &'static str,
    name: &str,
    value: &str,
    width: f32,
) -> El {
    menu(
        b,
        p,
        key,
        name,
        &state_label(value),
        width,
        state_options()
            .map(|(k, n)| {
                let label = format!("{n} ({k})");
                (k, label)
            })
            .collect(),
    )
    .gap(0.)
}
pub(super) fn upper(
    mut el: El,
    s: &Startup,
    p: &Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let b = &s.shell.bill;
    let paired = width >= 702.;
    let wide = width >= 590.;
    let w = if paired {
        (width - 50.) / 2.
    } else {
        width - 34.
    };
    let half = if wide { (w - 8.) / 2. } else { w };
    let seller = session.billing_state(id).unwrap_or_default();
    let state = if b.fields[7].text.is_empty() {
        seller.as_str()
    } else {
        b.fields[7].text.as_str()
    };
    let supply = if b.counter {
        seller.as_str()
    } else if b.fields[8].text.is_empty() {
        state
    } else {
        b.fields[8].text.as_str()
    };
    let remote = state_label(supply) != state_label(&seller);
    let mut buyer = col()
        .w(w)
        .gap(12.)
        .child(title(p, "Customer (Buyer) Details", w))
        .child(labelled(
            "Buyer Name * (Type to search Tally customers)",
            col()
                .w(w)
                .child(field(
                    b,
                    p,
                    0,
                    "Find customer",
                    "e.g. Rohan Sharma or Priya Patel",
                    w,
                ))
                .child(
                    icon(&theme::SEARCH, 14.)
                        .absolute(w - 24., 9.)
                        .color(p.muted_foreground)
                        .inert(),
                ),
            w,
        ));
    if let Some(Buyer::Existing { label, .. }) = &b.buyer {
        let initials: String = label.split_whitespace().filter_map(|word| word.chars().next()).take(2).collect();
        let t = s.progress("buyer").unwrap_or(1.);
        let angle = t.min(0.99999) * std::f32::consts::TAU;
        let x = 14. + 13. * angle.sin();
        let y = 14. - 13. * angle.cos();
        let svg = format!(r#"<path d="M14 1A13 13 0 {} 1 {x} {y}" fill="none" stroke="currentColor" stroke-width="2"/>"#, u8::from(t > 0.5));
        buyer = buyer.child(col().size(28., 28.).center().child(caption(initials).font(XS))
            .child(icon(rune::OwnedIcon::from_parts("buyer-ring", 28., svg), 28.)
                .absolute(0., 0.).color(p.primary).inert()));
    }
    if b.buyer.is_none() && !b.fields[0].text.trim().is_empty() {
        buyer = buyer.child(button(p, "new-customer", "New customer", Startup::new_customer).w(w));
        if let Ok(rows) = session.buyer_suggestions(id, &b.fields[0].text) {
            for c in rows.into_iter().take(6) {
                let desc = format!(
                    "{} · {} · {} · {} orders",
                    c.name, c.phone, c.village, c.count
                );
                buyer = buyer.child(
                    button(p, &format!("buyer-{}", c.id), &desc, move |s, tx| {
                        let b = &mut s.shell.bill;
                        b.buyer = Some(Buyer::Existing {
                            id: c.id.clone(),
                            label: c.name.clone(),
                        });
                        b.fields[0] = TextEdit::new(&c.name);
                        b.sale.phone =
                            TextEdit::new(if c.phone.is_empty() { "+91-" } else { &c.phone });
                        b.sale.address = TextEdit::new(if c.contact.address.is_empty() {
                            &c.village
                        } else {
                            &c.contact.address
                        });
                        b.sale.gstin = TextEdit::new(&c.contact.gstin);
                        b.fields[7] = TextEdit::new(&c.contact.state);
                        b.fields[8] = TextEdit::new("");
                        b.counter = false;
                        s.effect("buyer", tx);
                        tx.focus_when_shown("buyer-phone", true);
                    })
                    .w(w),
                );
            }
        }
    }
    let phone = input(
        p,
        &b.sale.phone,
        "buyer-phone",
        "Phone / Contact",
        "+91-",
        half,
        false,
    )
    .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.phone);
    let gstin = input(
        p,
        &b.sale.gstin,
        "buyer-gstin",
        "GSTIN / UIN (Optional)",
        "E.G. 27AAAAA0000A1Z5 OR B2C",
        half,
        true,
    )
    .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.gstin);
    let address = input(
        p,
        &b.sale.address,
        "buyer-address",
        "Address / Village / Town",
        "e.g. Chaygaon, Kamrup",
        w,
        false,
    )
    .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.address);
    let store = seller.clone();
    buyer=buyer.child(grid(wide,8.).child(labelled("Phone / Contact",phone,half)).child(labelled("GSTIN / UIN (Optional)",gstin,half)))
        .child(labelled("Address / Village / Town",address,w))
        .child(col().w(w).child(
            grid(wide,8.)
                .child(state_picker(b,p,"buyer-state","Buyer state",state,half))
                .child(col().w(half).gap(4.)
                    .child(state_picker(b,p,"delivery-state","Place of supply / delivery state",supply,half))
                    .child(caption("Where the goods are delivered. For a counter sale, choose your store's state.")
                        .w(half).wrap().font(SMALL).color(p.muted_foreground))))
            .child(col().h(if wide {4.} else {8.})))
        .child(control(p,"counter","Counter sale - same as my store",move |s,_|{
            let b=&mut s.shell.bill;b.counter=true;b.fields[8]=TextEdit::new(&store);
        }).min_h(17.).child(caption("Counter sale - same as my store").w(w).font(XS).color(p.primary)))
        .child(col().gap(2.).child(caption(if remote{"Inter-state supply - IGST"}else{"Intra-state supply - CGST + SGST"}).font(XS))
            .child(caption(state_label(supply)).font(SMALL).color(p.muted_foreground)));
    if let Some(prefix) = b.sale.gstin.text.get(..2)
        && let Some((code, name)) = state_options().find(|(code, _)| code == prefix)
    {
        let registered = state_label(&code);
        buyer = buyer.child(
            caption(format!("GSTIN is registered in {registered}."))
                .font(SMALL)
                .wrap(),
        );
        if registered != state_label(state) {
            let current = if supply.is_empty() {
                seller.clone()
            } else {
                supply.to_owned()
            };
            buyer = buyer.child(button(
                p,
                "use-gstin-state",
                &format!("Use {name}"),
                move |s, _| {
                    let b = &mut s.shell.bill;
                    b.fields[7] = TextEdit::new(&code);
                    b.fields[8] = TextEdit::new(&current);
                },
            ));
        }
        if registered != state_label(supply) {
            buyer = buyer.child(
                caption("GSTIN state differs from the place of supply.")
                    .font(SMALL)
                    .wrap(),
            );
        }
    }
    let hint = session
        .invoice_hint(id, &b.fields[1].text)
        .unwrap_or_default();
    let number =
        field(b, p, 2, "Invoice number", &hint, half).placeholder(hint.clone(), p.foreground);
    let mut config = col()
        .w(w)
        .gap(12.)
        .child(title(p, "Invoice & Payment Config", w))
        .child(
            grid(wide, 8.)
                .child(labelled("Invoice Number", number, half))
                .child(labelled(
                    "Date",
                    field(b, p, 1, "Invoice date", "", half),
                    half,
                )),
        )
        .child(menu(
            b,
            p,
            "terms",
            "Payment Terms",
            &b.sale.terms,
            w,
            TERMS.into_iter().map(|v| (v.into(), v.into())).collect(),
        ));
    let mut seller_card = col()
        .w(w)
        .padding(11.)
        .gap(4.)
        .border(1., p.border)
        .radius(12.)
        .fill(p.background)
        .child(
            caption("BILLED BY (SELLER):")
                .font(Font::new(10., 600.).lh(13.5))
                .color(p.muted_foreground),
        );
    if let Ok(shop) = session.settings(id) {
        let address = [shop.address, shop.address_line2, shop.city, shop.pincode]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        seller_card = seller_card.child(
            caption(if shop.name.is_empty() {
                "Add your store name in Settings".into()
            } else {
                shop.name.to_uppercase()
            })
            .font(Font::new(12., 700.))
            .wrap(),
        );
        for (n, v) in [
            if address.is_empty() {
                "Add your store address in Settings".into()
            } else {
                address
            },
            if shop.gstin.is_empty() {
                String::new()
            } else {
                format!("GSTIN/UIN: {}", shop.gstin)
            },
            state_options()
                .find(|(code, _)| *code == seller)
                .map_or_else(String::new, |(_, name)| format!("{name} (Code {seller})")),
            format!(
                "Bank: {} (A/C: {})",
                if shop.bank.is_empty() {
                    "—"
                } else {
                    &shop.bank
                },
                if shop.account.is_empty() {
                    "—"
                } else {
                    &shop.account
                }
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if !v.is_empty() {
                let font = Font::new(10., 400.).lh(13.5);
                seller_card = seller_card.child(
                    caption(v)
                        .font(if n == 1 { font.mono() } else { font })
                        .w(w - 22.)
                        .wrap()
                        .color(p.muted_foreground),
                );
            }
        }
    } else {
        seller_card = seller_card.child(caption(state_label(&seller)).font(SMALL));
    }
    config = config.child(seller_card);
    el = el.child(
        grid(paired, 16.)
            .w(width)
            .padding(17.)
            .radius(16.)
            .border(1., p.border)
            .fill(p.muted.alpha(0.2))
            .child(buyer)
            .child(config),
    );
    el
}

pub(super) fn items(s: &Startup, b: &Bill, p: &Palette, width: f32, progress: f32) -> El {
    let wide = width >= 590.;
    let text_width = if wide { width - 108. } else { width };
    let head=if wide {row().center_y()}else{col()}.gap(12.).child(col().w(text_width).child(caption("Electronics Items & Model Details").font(HEADING).wrap())
        .child(caption("Type to search catalog items, or add new electronics if not present in inventory").font(SMALL).color(p.muted_foreground).wrap()))
        .child(outline(control(p,"add-line","Add Item",Startup::add_line),p).size(96.,32.).child(row().center_y().gap(4.).child(icon(&icons::PLUS,14.)).child(caption("Add Item").font(XS))));
    // Scans preserve distinct price and serial lines. Count the selected SKU
    // for display only, including the pending line exactly once.
    let mut count = None;
    let mut input_width = width;
    if let Some(id) = &b.counted_item {
        let mut units = b.lines.iter().filter(|l| &l.product.id == id)
            .map(|l| i128::from(l.units)).sum::<i128>();
        if b.created.as_ref() == Some(id) {
            units += b.fields[4].text.trim().parse::<i64>().unwrap_or(0).max(0) as i128;
        }
        if units > 0 {
            let dy = 14. * (1. - progress).powi(2);
            let digits = units.to_string();
            let number_width = digits.len() as f32 * 9.;
            let badge = (number_width + 40.).max(96.).min(width * 0.6);
            input_width -= badge;
            count = Some(row().w(badge).h(32.).clip_rounded(4.).center().gap(5.)
                .child(caption("Qty").font(SMALL))
                .child(col().size(number_width, 20.).child(
                    caption(digits).label(format!("Item quantity {units}"))
                        .color(p.primary).font(HEADING).absolute(0., dy),
                )));
        }
    }
    let scanner = input(
            p,
            &b.sale.scan,
            "barcode",
            "Scan or enter barcode / model / SKU",
            "Scan or enter barcode / model / SKU",
            input_width,
            false,
        )
        .h(36.)
        .py(9.)
        .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.scan)
        .on_submit(scan);
    let mut scanner = col().size(input_width, 36.).child(scanner);
    if let Some(y) = s.progress("scan").map(|t| 2. + 30. * t)
        .or_else(|| s.progress("reject").map(|t| 17. - 15. * t)) {
        scanner = scanner.child(col().absolute(8., y).size((input_width - 16.).max(0.), 2.)
            .fill(p.stock_healthy).inert());
    }
    let scanner = match count {
        Some(qty) => row().w(width).center_y().child(scanner).child(qty),
        None => scanner,
    };
    col().w(width).gap(12.).child(head).child(scanner)
}

pub(super) fn line_card(s: &Startup, b: &Bill, p: &Palette, session: &Session, id: u64, width: f32) -> El {
    let wide = width >= 590.;
    let inner = width - 34.;
    let third = if wide { (inner - 24.) / 3. } else { inner };
    let cell = if wide {
        (inner - 32.) / 5.
    } else {
        (inner - 8.) / 2.
    };
    let product = b.selected_product(session, id);
    let mut card = panel(p, width).child(
        caption(format!("Item #{}", b.lines.len() + 1))
            .font(Font::new(12., 600.).lh(16.))
            .color(p.primary),
    );
    let mut description = col()
        .w(third)
        .gap(4.)
        .child(
            row()
                .center_y()
                .child(
                    caption("Item Description (Type to search stock)")
                        .font(XS)
                        .w(third - 86.)
                        .wrap(),
                )
                .child(
                    control(p, "inline-item", "New item", Startup::new_record)
                        .w(86.)
                        .min_h(30.)
                        .center()
                        .child(
                            row()
                                .gap(6.)
                                .center_y()
                                .child(icon(&icons::BOX, 14.).color(p.primary))
                                .child(
                                    caption("New item")
                                        .font(Font::new(11., 500.))
                                        .color(p.primary),
                                ),
                        ),
                ),
        )
        .child(field(
            b,
            p,
            3,
            "Product, model or barcode",
            "Type 'fridge', 'tv', 'mobile'...",
            third,
        ));
    let query = b.search.as_ref().unwrap_or(&b.fields[3]);
    if b.changing_product() {
        description = description.child(button(p, "keep-line", "Keep current line", |s, tx| {
            s.shell.bill.search = None;
            s.shell.bill.replacement = None;
            tx.focus_when_shown("bill-3", true);
        }));
    }
    if let Some(key) = b.replacement.clone() {
        if let Ok(item) = session.catalog_item(id, &key) {
            description = description.child(
                button(
                    p,
                    "replace-line",
                    &format!("Discard edits and use {}", item.name),
                    move |s, tx| {
                        if let Page::Open(session, i, ..) = &s.page {
                            s.shell
                                .bill
                                .choose_catalog(session, s.companies[*i].id, &key, true);
                            tx.focus_when_shown("bill-4", true);
                        }
                    },
                )
                .w(third),
            );
        }
    } else if (b.created.is_none() || b.changing_product())
        && !query.text.trim().is_empty()
        && let Ok(items) = session.catalog(id, &query.text, "Active", false, 0)
    {
        for item in items.into_iter().take(5) {
            let label = format!("{} · {} · ₹{}", item.name, item.model, decimal(item.price));
            description = description.child(
                button(p, &format!("pick-{}", item.id), &label, move |s, tx| {
                    if let Page::Open(session, i, ..) = &s.page {
                        s.shell
                            .bill
                            .choose_catalog(session, s.companies[*i].id, &item.id, false);
                    }
                    tx.focus_when_shown("bill-4", true);
                })
                .w(third),
            );
        }
    }
    let camera = |model: bool| {
        let key = if model {
            "camera-model"
        } else {
            "serial-options"
        };
        let label = if model {
            "Capture model with camera"
        } else {
            "Serial capture options"
        };
        outline(
            control(p, key, label, move |s, tx| {
                if model {
                    s.shell.bill.sale.model_scan = true;
                    s.begin_capture(true, tx);
                } else {
                    let sale = &mut s.shell.bill.sale;
                    sale.menu = if sale.menu == Some(key) {
                        None
                    } else {
                        Some(key)
                    };
                }
            }),
            p,
        )
        .size(32., 32.)
        .radius(10.)
        .child(if !model && !b.fields[10].text.is_empty() && let Some(icon) = s.outcome("serial", p.primary) {
            icon
        } else { icon(&icons::CAMERA, 16.) })
    };
    let model_hint = product
        .as_ref()
        .map(|v| v.model.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or("LEAVE BLANK IF UNKNOWN");
    let model = input(
        p,
        &b.sale.model,
        "model",
        "Model Number (optional)",
        model_hint,
        third - 36.,
        true,
    )
    .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.model);
    let model = labelled(
        "Model Number (optional)",
        row().gap(4.).child(model).child(camera(true)),
        third,
    );
    let serials = b.fields[10]
        .text
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .count();
    let serial = col()
        .w(third)
        .gap(4.)
        .child(
            row()
                .center_y()
                .child(caption("Serial No / IMEI").font(XS).w(third - 58.))
                .child(
                    caption(format!("{serials}/{}", b.fields[4].text))
                        .w(58.)
                        .align(rune::Align::End)
                        .font(Font::new(10., 400.))
                        .color(p.muted_foreground),
                ),
        )
        .child(
            row()
                .gap(4.)
                .child(field(
                    b,
                    p,
                    10,
                    "Serial numbers for next line (comma separated)",
                    "Scan / Type S/N",
                    third - 36.,
                ))
                .child(camera(false)),
        );
    let last = if product.as_ref().is_some_and(|v| v.kind == "Service") {
        labelled(
            "Service description (optional)",
            field(b, p, 6, "Service note", "e.g. Installation", third),
            third,
        )
    } else {
        serial
    };
    card = card.child(grid(wide, 12.).child(description).child(model).child(last));
    if b.sale.menu == Some("serial-options") {
        card = card.child(capture::controls(grid(wide, 12.), p, third));
    }
    let code = product
        .as_ref()
        .map_or("e.g. 8418 / 8517", |v| v.code.as_str());
    let rate = product
        .as_ref()
        .map_or_else(|| "0.00".into(), |v| decimal(v.price));
    let gst = if b.sale.gst.text.is_empty() {
        product.as_ref().map_or(1800, |v| v.gst)
    } else {
        hundredths(&b.sale.gst.text).unwrap_or_default()
    };
    let hsn = input(p, &b.sale.hsn, "hsn", "HSN Code", code, cell, true)
        .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.hsn);
    let price = input(
        p,
        &b.sale.rate,
        "rate",
        "Rate (Incl. Tax) ₹",
        &rate,
        cell,
        true,
    )
    .on_edit(|s: &mut Startup| &mut s.shell.bill.sale.rate);
    let pretty = |n: i64| {
        let v = decimal(n);
        v.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    let seller = session.billing_state(id).unwrap_or_default();
    let remote = b.remote_supply(&seller);
    let slab = |n: i64| {
        if n == 0 {
            return "0% (Exempt)".to_string();
        }
        if remote {
            return format!("{}% (IGST)", pretty(n));
        }
        format!(
            "{}% ({}% + {}%)",
            pretty(n),
            pretty(n / 2),
            pretty(n - n / 2)
        )
    };
    let values = [1800, 2800, 1200, 500, 0]
        .into_iter()
        .map(|v| (decimal(v), slab(v)))
        .collect();
    let fields = [
        labelled("HSN Code", hsn, cell),
        labelled(
            "Qty",
            field(b, p, 4, "Quantity", "1", cell).align(rune::Align::Center),
            cell,
        ),
        labelled("Rate (Incl. Tax) ₹", price, cell),
        menu(b, p, "gst-rate", "GST Slab", &slab(gst), cell, values),
        labelled(
            "Discount %",
            field(b, p, 5, "Line discount (%)", "0", cell).align(rune::Align::Center),
            cell,
        ),
    ];
    let mut row_fields = row().gap(8.);
    for (index, el) in fields.into_iter().enumerate() {
        if !wide && index > 0 && index % 2 == 0 {
            card = card.child(row_fields);
            row_fields = row().gap(8.);
        }
        row_fields = row_fields.child(el);
    }
    card.child(row_fields)
}

pub(super) fn payment(mut el: El, b: &Bill, p: &Palette, width: f32, total: i64) -> El {
    let credit = b.payment != "Paid";
    let mut check = col()
        .size(16., 16.)
        .radius(2.)
        .border(1., p.muted_foreground);
    if credit {
        check = check
            .fill(p.primary)
            .child(icon(&icons::TICK, 14.).color(p.primary_foreground));
    }
    let mut panel = panel(p, width)
        .child(title(p, "Payment", width - 34.))
        .child(
            control(
                p,
                "credit-sale",
                "Customer will pay later (credit sale)",
                move |s, _| {
                    let b = &mut s.shell.bill;
                    b.payment = if credit { "Paid" } else { "Unpaid" }.into();
                    b.fields[9] = TextEdit::new("");
                },
            )
            .child(
                row()
                    .center_y()
                    .gap(10.)
                    .child(check)
                    .child(caption("Customer will pay later (credit sale)").font(SMALL)),
            ),
        );
    if credit {
        let received = hundredths(&b.fields[9].text).unwrap_or_default();
        panel = panel
            .child(labelled(
                "Amount received now",
                field(b, p, 9, "Partial collection (₹)", "0.00", 192.),
                192.,
            ))
            .child(
                caption(format!(
                    "Balance due ₹{}",
                    decimal(total.saturating_sub(received))
                ))
                .font(XS),
            );
    } else {
        panel = panel.child(
            caption("Paid in full")
                .font(SMALL)
                .color(p.muted_foreground),
        );
    }
    el = el.child(panel);
    let wide = width >= 590.;
    let mut actions = grid(wide, 8.);
    if wide {
        actions = actions.child(col().w(width - 590.));
    }
    let item = |glyph: &'static rune::Icon, label: &str, ink: Color| {
        row()
            .gap(7.)
            .center_y()
            .child(icon(glyph, 16.).color(ink))
            .child(
                caption(label.to_owned())
                    .font(Font::new(14., 500.))
                    .color(ink),
            )
    };
    let cancel = outline(
        control(p, "discard", "Cancel", |s, tx| {
            s.shell.bill.confirm_discard = true;
            tx.focus_when_shown("keep-draft", true);
        }),
        p,
    )
    .size(if wide { 80. } else { width }, 36.)
    .child(caption("Cancel"));
    // The offline desktop has no authorized WhatsApp sender.
    let share = outline(
        control(
            p,
            "share-invoice",
            "Save & WhatsApp unavailable offline",
            |_, _| {},
        ),
        p,
    )
    .size(if wide { 170. } else { width }, 36.)
    .disabled(true)
    .focusable(false)
    .opacity(0.55)
    .border(1., p.primary.alpha(0.4))
    .child(item(&icons::CHAT, "Save & WhatsApp", p.primary));
    let print = outline(
        control(p, "save-print", "Save & Print PDF", |s, tx| {
            s.post_bill(tx, true)
        }),
        p,
    )
    .size(if wide { 170. } else { width }, 36.)
    .child(item(&icons::PRINT, "Save & Print PDF", p.foreground));
    let post = glass::primary(
        control(p, "post-sale", "Post invoice", |s, tx| {
            s.post_bill(tx, false)
        })
        .center()
        .fill(p.primary),
        p,
    )
    .size(if wide { 138. } else { width }, 36.)
    .radius(12.)
    .child(item(&icons::TICK, "Save Invoice", p.primary_foreground));
    el.child(actions.child(cancel).child(share).child(print).child(post))
}

#[test]
fn entry_checks_edits_without_building_a_second_snapshot() {
    let mut entry = Entry::default();
    let snapshot = entry.snapshot();
    assert!(entry.matches_saved(&snapshot));
    entry.model = TextEdit::new("synthetic model");
    assert!(!entry.matches_saved(&snapshot));
    assert!(entry.matches_saved(&entry.snapshot()));
}

#[test]
fn replacement_validates_before_changing_the_quote() {
    let mut bill = Bill::default();
    let old = Item {
        id: "tv".into(),
        name: "TV".into(),
        price: 3000000,
        gst: 1800,
        ..Default::default()
    };
    let new = Item {
        id: "fan".into(),
        name: "Fan".into(),
        price: 500000,
        gst: 500,
        model: "F".into(),
        code: "8414".into(),
        ..Default::default()
    };
    bill.pick_product(&old);
    bill.search = Some(TextEdit::new(&old.name));
    assert!(!bill.changing_product());
    bill.search = Some(TextEdit::new("Fan"));
    assert!(bill.changing_product());
    bill.search = None;
    bill.sale.rate = TextEdit::new("29000");
    bill.fields[10] = TextEdit::new("old");
    bill.fields[5] = TextEdit::new("5");
    assert!(
        bill.select_product(&new, Some(&["A".into(), "B".into()]), true, false)
            .is_err()
    );
    bill.select_product(&old, None, false, false).unwrap();
    assert_eq!(
        bill.sale
            .make_line(&old, &bill.fields)
            .unwrap()
            .product
            .price,
        2900000
    );
    assert_eq!(bill.fields[10].text.as_str(), "old");
    bill.select_product(&new, None, false, false).unwrap();
    assert_eq!(bill.created.as_deref(), Some("tv"));
    bill.select_product(&new, Some(&["B".into()]), true, false)
        .unwrap();
    let row = bill.sale.make_line(&new, &bill.fields).unwrap();
    assert_eq!(
        (
            row.product.price,
            row.product.gst,
            row.product.model.as_str(),
            row.product.code.as_str()
        ),
        (500000, 500, "F", "8414")
    );
    assert!(row.discount.is_none());
    assert_eq!(bill.fields[10].text.as_str(), "B");
}
