use super::*;
use crate::store::inventory::orders::{Line, Order};

struct Row {
    key: String,
    name: String,
    qty: TextEdit,
    cost: TextEdit,
}
impl Row {
    fn new(key: &str, name: &str, qty: i64, cost: i64) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            qty: TextEdit::new(&qty.to_string()),
            cost: TextEdit::new(&decimal(cost)),
        }
    }
}

#[derive(PartialEq)]
enum Mode {
    List,
    Detail,
    Edit,
    Receive,
    Cancel,
}

pub(in crate::desktop::startup::shell) struct Purchases {
    mode: Mode,
    search: TextEdit,
    list: OrderFilters,
    number: String,
    revision: i64,
    supplier: String,
    previous_supplier: Option<String>,
    party: String,
    due: TextEdit,
    rows: Vec<Row>,
    token: String,
    receiving_company: Option<u64>,
}

impl Default for Purchases {
    fn default() -> Self {
        Self {
            mode: Mode::List,
            search: TextEdit::new(""),
            list: OrderFilters::default(),
            number: String::new(),
            revision: 0,
            supplier: String::new(),
            previous_supplier: None,
            party: String::new(),
            due: TextEdit::new(""),
            rows: vec![],
            token: String::new(),
            receiving_company: None,
        }
    }
}

#[derive(Default)]
struct OrderFilters {
    search: String,
    status: usize,
    supplier: Option<(String, String)>,
}

impl Purchases {
    pub(in crate::desktop::startup::shell) fn editing(&self) -> bool {
        matches!(self.mode, Mode::Edit | Mode::Receive)
    }

    pub(in crate::desktop::startup::shell) fn entry_focus(&self) -> &'static str {
        if self.supplier.is_empty() { "po-supplier" } else { "po-scan" }
    }

    pub(in crate::desktop::startup::shell) fn choose_supplier(&mut self, key: &str, name: &str) {
        self.previous_supplier = None;
        self.supplier = key.into();
        self.party = name.into();
        self.search = TextEdit::new("");
    }

    fn take_filters(&mut self) -> OrderFilters {
        if self.mode == Mode::List {
            self.list.search = self.search.text.to_string();
        }
        std::mem::take(&mut self.list)
    }

    pub(in crate::desktop::startup::shell) fn restock(&mut self, item: &Item, qty: i64) {
        self.rows
            .push(Row::new(&item.id, &item.name, qty, item.cost));
    }
    pub(in crate::desktop::startup::shell) fn add(&mut self, item: &Item) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.key == item.id) {
            if let Some(q) = row
                .qty
                .text
                .parse::<i64>()
                .ok()
                .and_then(|v| v.checked_add(1))
            {
                row.qty = TextEdit::new(&q.to_string());
            }
        } else {
            self.rows.push(Row::new(&item.id, &item.name, 1, item.cost));
        }
        self.search = TextEdit::new("");
    }

    fn lines(&self) -> Option<Vec<Line>> {
        let mut lines = vec![];
        for row in &self.rows {
            let qty = row.qty.text.trim().parse().ok()?;
            if self.mode == Mode::Receive && qty == 0 {
                continue;
            }
            if row.cost.text.trim().is_empty() {
                return None;
            }
            lines.push(Line::new(&row.key, qty, hundredths(&row.cost.text)?));
        }
        Some(lines)
    }
}

impl Startup {
    pub(in crate::desktop::startup::shell) fn new_order(&mut self, tx: &mut Tx) {
        self.shell.po = Purchases {
            mode: Mode::Edit,
            list: self.shell.po.take_filters(),
            ..Default::default()
        };
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown("po-supplier", true);
    }
    pub(in crate::desktop::startup::shell) fn show_order(&mut self, n: &str, tx: &mut Tx) {
        self.shell.po = Purchases {
            mode: Mode::Detail,
            list: self.shell.po.take_filters(),
            number: n.into(),
            ..Default::default()
        };
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown("orders", true);
    }
    pub(in crate::desktop::startup::shell) fn back_order(&mut self, tx: &mut Tx) -> bool {
        let po = &mut self.shell.po;
        if let Some(previous) = po.previous_supplier.take() {
            po.supplier = previous;
            po.search = TextEdit::new("");
            tx.focus_when_shown("po-scan", true);
            return true;
        }
        if po.mode == Mode::List {
            return false;
        }
        if po.mode == Mode::Detail || po.number.is_empty() {
            let list = self.shell.po.take_filters();
            self.shell.po = Purchases { search: TextEdit::new(&list.search), list, ..Default::default() };
            tx.focus_when_shown("new-order", true);
        } else {
            let number = po.number.clone();
            self.show_order(&number, tx);
        }
        tx.scroll_to("workspace", 0., 0.);
        true
    }

    fn change_order(&mut self, o: &Order, receive: bool, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else { return };
        let id = self.companies[*i].id;
        if session.shortcut(id, crate::store::Operation::Inventory).is_err() {
            return self.feedback("Reopen the company to continue.", tx);
        }
        let Ok(token) = uuid() else {
            return self.feedback("Could not start order.", tx);
        };
        self.shell.po = Purchases {
            list: self.shell.po.take_filters(),
            mode: if receive { Mode::Receive } else { Mode::Edit },
            number: o.number.clone(),
            revision: o.revision,
            supplier: o.supplier.clone(),
            party: o.party.clone(),
            due: TextEdit::new(&o.due),
            receiving_company: receive.then_some(id),
            token: format!("{:032x}", u128::from_be_bytes(token)),
            rows: o
                .lines
                .iter()
                .filter(|l| l.received < l.qty)
                .map(|l| Row::new(&l.item, &l.name, l.qty - l.received, l.cost))
                .collect(),
            ..Default::default()
        };
        tx.focus_when_shown(if receive { "qty-0" } else { "po-scan" }, true);
        tx.scroll_to("workspace", 0., 0.);
    }

    fn scan_order(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let po = &mut self.shell.po;
        let Ok(matches) = session.purchase_matches(id, &po.search.text) else {
            return;
        };
        if matches.len() == 1
            && let Ok(item) = session.catalog_item(id, &matches[0])
        {
            po.add(&item);
            tx.focus_when_shown("po-scan", true);
        } else {
            self.feedback("Select a match or create an item.", tx)
        }
    }

    fn commit_order(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let po = &self.shell.po;
        let Some(lines) = po.lines() else {
            return self.feedback("Check whole quantities and unit costs.", tx);
        };
        let result = if po.mode == Mode::Receive {
            if po.receiving_company != Some(id) {
                return self.feedback("Reopen this order in its original company.", tx);
            }
            session
                .receive(id, &po.number, po.revision, &po.token, &lines)
                .map(|_| po.number.clone())
        } else {
            let edit = (!po.number.is_empty()).then_some((po.number.as_str(), po.revision));
            session.submit_order(id, edit, &po.supplier, &po.due.text, &lines)
        };
        match result{
            Ok(number)=>self.show_order(&number,tx),
            Err(_)=>self.feedback("Check supplier, date, outstanding units and costs. Reopen to verify before retrying.",tx),
        }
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
    if session.shortcut(id, crate::store::Operation::Inventory).is_err()
        || s.shell.po.receiving_company.is_some_and(|company| company != id) {
        return el.child(caption("Purchase access unavailable. Reopen the company."));
    }
    if let Some(v) = &s.shell.bill.preview {
        return v.view(el, s, p, width);
    }
    if s.shell.inventory.form.is_some() {
        return super::super::view(el, s, p, session, id);
    }
    let po = &s.shell.po;
    if po.mode == Mode::List {
        let filters = ["All", "Submitted", "Received", "Cancelled", "Imported"];
        let filter = filters[po.list.status];
        el = el
            .child(button(
                p,
                "new-order",
                "New purchase order",
                Startup::new_order,
            ))
            .child(
                inventory_field(p, &po.search, "Search order or supplier".into())
                    .key("po-search")
                    .w_full()
                    .on_edit(|s: &mut Startup| &mut s.shell.po.search),
            )
            .child(button(
                p,
                "po-filter",
                &format!("Status · {filter}"),
                move |s, _| s.shell.po.list.status = (s.shell.po.list.status + 1) % filters.len(),
            ));
        let Ok(orders) = session.orders(id) else {
            return el.child(caption("Orders unavailable"));
        };
        let Ok(suppliers) = session.order_suppliers(id) else {
            return el.child(caption("Suppliers unavailable"));
        };
        let mut choices = suppliers.into_iter();
        if let Some((key, _)) = &po.list.supplier {
            choices.find(|(id, _)| id == key);
        }
        let next = choices.next();
        let current = po.list.supplier.as_ref().map_or("All", |(_, name)| name.as_str());
        el = el.child(button(p, "filter-party", &format!("Supplier · {current}"), move |s, _| {
            s.shell.po.list.supplier.clone_from(&next);
        })).child(button(p, "clear-orders", "Clear filters", |s, tx| {
            s.shell.po = Purchases::default();
            tx.focus("po-search", true);
        }));
        let mut found = false;
        if filter == "Imported" {
            let history = po.list.supplier.as_ref().map(|(key, _)| session.supplier_history(id, key)).transpose();
            let Ok(history) = history else {
                return el.child(caption("Supplier history unavailable"));
            };
            if let Ok(book) = session.daybook(id, ("", ""), "Purchase", &po.search.text) {
                for v in book.rows.iter().filter(|v| v.reference) {
                    if let Some(h) = &history && !h.imports.iter().any(|r| r.id == v.key) {
                        continue;
                    }
                    found = true;
                    el = el.child(
                        caption(format!(
                            "{} · {} · ₹{} · Read only",
                            v.number,
                            v.party,
                            decimal(v.credit.max(v.debit))
                        ))
                        .wrap(),
                    );
                }
            }
            return if found { el } else { el.child(caption("No matching orders.")) };
        }
        for o in orders {
            let mut label = format!("{} · {} · {}", o.number, o.party, o.status);
            if !o.due.is_empty() {
                label.push_str(&format!(" · {}", o.due));
            }
            if (po.list.status == 0 || o.status == filter)
                && po.list.supplier.as_ref().is_none_or(|(key, _)| key == &o.supplier)
                && label
                    .to_lowercase()
                    .contains(&po.search.text.trim().to_lowercase())
            {
                found = true;
                el = el.child(button(
                    p,
                    &format!("open-{}", o.number),
                    &label,
                    move |s, tx| s.show_order(&o.number, tx),
                ));
            }
        }
        return if found { el } else { el.child(caption("No matching orders.")) };
    }
    el = el.child(button(
        p,
        "orders",
        if po.mode == Mode::Detail {
            "All orders"
        } else {
            "Back"
        },
        |s, tx| {
            s.back_order(tx);
        },
    ));
    if matches!(po.mode, Mode::Detail | Mode::Cancel) {
        let Ok(o) = session.order(id, &po.number) else {
            return el.child(caption("Order unavailable"));
        };
        el = el.child(caption(format!("{} · {} · {}", o.number, o.party, o.status)).wrap());
        if !o.due.is_empty() {
            el = el.child(caption(format!("Expected {}", o.due)))
        }
        for l in &o.lines {
            el = el.child(
                caption(format!(
                    "{} · {} × ₹{} per {} · ₹{} · Received {}",
                    l.name,
                    l.qty,
                    decimal(l.cost),
                    if l.unit.is_empty() { "unit" } else { &l.unit },
                    decimal(l.qty * l.cost),
                    l.received
                ))
                .wrap(),
            );
        }
        if let Ok(total) = crate::store::inventory::orders::total(&o.lines) {
            el = el.child(caption(format!("Order total ₹{}", decimal(total))));
        }
        if po.mode == Mode::Cancel {
            return el
                .child(caption("Received stock and vouchers will be retained.").wrap())
                .child(button(
                    p,
                    "confirm-cancel",
                    "Confirm cancellation",
                    move |s, tx| {
                        let Page::Open(session, ..) = &s.page else {
                            return;
                        };
                        if session.cancel_order(id, &o.number, o.revision).is_ok() {
                            s.show_order(&o.number, tx)
                        } else {
                            s.feedback("Reopen this order.", tx)
                        }
                    },
                ));
        }
        el = el.child(preview::open(
            p,
            preview::Source::Order(o.number.clone()),
            "Preview purchase order",
        ));
        if o.status == "Submitted" {
            let copy = o.clone();
            el = el.child(button(p, "receive", "Receive delivery", move |s, tx| {
                s.change_order(&copy, true, tx)
            }));
            if o.deliveries == 0 {
                el = el.child(button(p, "edit-order", "Edit order", move |s, tx| {
                    s.change_order(&o, false, tx)
                }));
            }
            el = el.child(button(p, "cancel-order", "Cancel order", |s, tx| {
                s.shell.po.mode = Mode::Cancel;
                tx.focus_when_shown("orders", true)
            }));
        }
        if let Ok(history) = session.order_history(id, &po.number) {
            for delivery in history.deliveries {
                el = el.child(
                    caption(format!(
                        "{} · {} · ₹{}",
                        delivery.voucher,
                        delivery.day,
                        decimal(delivery.amount)
                    ))
                    .wrap(),
                );
                for l in delivery.lines {
                    el = el.child(
                        caption(format!("{} · {} × ₹{}", l.name, l.qty, decimal(l.cost))).wrap(),
                    );
                }
            }
            for l in history.removed {
                el = el.child(
                    caption(format!(
                        "Removed · {} · {} × ₹{}",
                        l.name,
                        l.qty,
                        decimal(l.cost)
                    ))
                    .wrap(),
                );
            }
        }
        return el;
    }
    if po.supplier.is_empty() {
        el = el.child(caption("Select supplier")).child(
            inventory_field(p, &po.search, "Find supplier".into())
                .key("po-supplier")
                .w_full()
                .on_edit(|s: &mut Startup| &mut s.shell.po.search),
        );
        if let Ok(rows) = session.suppliers(id, &po.search.text, false, 0) {
            for r in rows {
                el = el.child(button(
                    p,
                    &r.id.clone(),
                    &format!("{} · {}", r.name, r.contact),
                    move |s, tx| {
                        s.shell.po.choose_supplier(&r.id, &r.name);
                        tx.focus_when_shown("po-scan", true);
                    },
                ));
            }
        }
        return el.child(button(p, "po-new-supplier", "New supplier", |s, tx| {
            s.new_record(tx);
            if let Some(f) = &mut s.shell.inventory.form {
                f.inline_supplier = true;
                f.fields = super::super::SUPPLIER_FIELDS.iter().map(|_| TextEdit::new("")).collect();
                f.fields[0] = TextEdit::new(&s.shell.po.search.text);
            }
        }));
    }
    el = el.child(caption(po.party.clone()).wrap());
    let receive = po.mode == Mode::Receive;
    if receive {
        el =
            el.child(caption("Enter delivered units and actual unit costs. Use 0 to skip.").wrap());
    } else {
        el = el
            .child(button(p, "change-party", "Change supplier", |s, tx| {
                s.shell.po.previous_supplier = Some(std::mem::take(&mut s.shell.po.supplier));
                s.shell.po.search = TextEdit::new("");
                tx.focus_when_shown("po-supplier", true);
            }))
            .child(caption("Expected date · optional"))
            .child(
                inventory_field(p, &po.due, "Expected date".into())
                    .key("po-date")
                    .w_full()
                    .on_edit(|s: &mut Startup| &mut s.shell.po.due),
            )
            .child(caption("Search or scan barcode, SKU or model").wrap())
            .child(
                inventory_field(p, &po.search, "Search or scan item".into())
                    .key("po-scan")
                    .w_full()
                    .on_edit(|s: &mut Startup| &mut s.shell.po.search)
                    .on_submit(Startup::scan_order),
            );
        if !po.search.text.trim().is_empty() {
            let exact = session
                .purchase_matches(id, &po.search.text)
                .unwrap_or_default();
            let items = if exact.is_empty() {
                session
                    .catalog(id, &po.search.text, "Active", false, 0)
                    .unwrap_or_default()
            } else {
                exact
                    .iter()
                    .filter_map(|k| session.catalog_item(id, k).ok())
                    .collect()
            };
            for item in items {
                el = el.child(button(
                    p,
                    &item.id.clone(),
                    &format!("Add {} · {} · {}", item.name, item.sku, item.model),
                    move |s, tx| {
                        s.shell.po.add(&item);
                        tx.focus_when_shown("po-scan", true);
                    },
                ));
            }
        }
        el = el.child(button(p, "po-item", "New item", |s, tx| {
            s.new_record(tx);
            if let Some(f) = &mut s.shell.inventory.form {
                f.fields[2] = TextEdit::new(&s.shell.po.search.text)
            }
        }));
    }
    for (n, row) in po.rows.iter().enumerate() {
        el = el
            .child(caption(format!("{} · Quantity / unit cost (₹)", row.name)).wrap())
            .child(
                inventory_field(p, &row.qty, format!("Quantity for {}", row.name))
                    .key(format!("qty-{n}"))
                    .w_full()
                    .on_edit(move |s: &mut Startup| &mut s.shell.po.rows[n].qty),
            )
            .child(
                inventory_field(p, &row.cost, format!("Unit cost for {}", row.name))
                    .key(format!("cost-{n}"))
                    .w_full()
                    .on_edit(move |s: &mut Startup| &mut s.shell.po.rows[n].cost),
            );
        if let Some(amount) = row.qty.text.trim().parse::<i64>().ok().filter(|q| *q >= 0)
            .and_then(|q| q.checked_mul(hundredths(&row.cost.text)?)) {
            el = el.child(caption(format!("Line total ₹{}", decimal(amount))));
        }
        if !receive {
            el = el.child(button(
                p,
                &format!("remove-{n}"),
                &format!("Remove {}", row.name),
                move |s, tx| {
                    s.shell.po.rows.remove(n);
                    tx.focus_when_shown("po-scan", true);
                },
            ));
        }
    }
    if let Some(total) = po.lines().and_then(|lines| crate::store::inventory::orders::total(&lines).ok()) {
        let label = if receive { "Delivery" } else { "Order" };
        el = el.child(caption(format!("{label} total ₹{}", decimal(total))));
    }
    el.child(button(
        p,
        "submit-order",
        if receive {
            "Record delivery"
        } else {
            "Submit order"
        },
        Startup::commit_order,
    ))
}
