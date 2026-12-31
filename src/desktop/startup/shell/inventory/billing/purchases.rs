mod calendar;
mod editor;
mod list;
use super::*;
use crate::store::inventory::orders::{Line, Order};
pub(in crate::desktop::startup::shell) use editor::drawer;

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
    date_dirty: bool,
    confirmation: Option<&'static str>,
    notes: TextEdit,
    scanner: bool,
    calendar: Option<(usize, i32)>,
    supplier_query: TextEdit,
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
            date_dirty: false,
            confirmation: None,
            notes: TextEdit::new(""),
            scanner: false,
            calendar: None,
            supplier_query: TextEdit::new(""),
            rows: vec![],
            token: String::new(),
            receiving_company: None,
        }
    }
}

#[derive(Default)]
struct OrderFilters {
    search: String,
    statuses: [bool; 3],
    history: bool,
    choosing: bool,
    menu_from: f32,
    check_from: f32,
    operated: usize,
    dates: [Option<TextEdit>; 2],
    page: [usize; 2],
    supplier: Option<(String, String)>,
}

impl Purchases {
    pub(in crate::desktop::startup::shell) fn drawer_open(&self, s: &Startup) -> bool {
        s.shell.current.slug == "purchase-orders"
            && self.mode == Mode::Edit
            && s.shell.inventory.form.is_none()
            && s.shell.bill.preview.is_none()
    }

    pub(in crate::desktop::startup::shell) fn list_visible(&self, s: &Startup) -> bool {
        matches!(self.mode, Mode::List | Mode::Edit)
            && s.shell.inventory.form.is_none()
            && s.shell.bill.preview.is_none()
    }
    pub(in crate::desktop::startup::shell) fn editing(&self) -> bool {
        matches!(self.mode, Mode::Edit | Mode::Receive)
    }

    pub(in crate::desktop::startup::shell) fn entry_focus(&self) -> &'static str {
        if self.supplier.is_empty() {
            "po-supplier"
        } else {
            "po-scan"
        }
    }

    pub(in crate::desktop::startup::shell) fn choose_supplier(&mut self, key: &str, name: &str) {
        self.previous_supplier = None;
        self.supplier = key.into();
        self.party = name.into();
        self.supplier_query = TextEdit::new("");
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
        self.shell.motion.effects = Default::default();
        self.shell.po = Purchases {
            mode: Mode::Edit,
            list: self.shell.po.take_filters(),
            ..Default::default()
        };
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown("po-supplier", true);
    }
    pub(in crate::desktop::startup::shell) fn show_order(&mut self, n: &str, tx: &mut Tx) {
        self.shell.motion.effects = Default::default();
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
        if let Some((field, _)) = po.calendar.take() {
            tx.focus_when_shown(calendar::key(field), true);
            return true;
        }
        if po.list.choosing {
            list::toggle_menu(self, tx);
            return true;
        }
        if std::mem::take(&mut po.scanner) {
            tx.focus_when_shown("po-scan", true);
            return true;
        }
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
            self.shell.po = Purchases {
                search: TextEdit::new(&list.search),
                list,
                ..Default::default()
            };
            tx.focus_when_shown("new-order", true);
        } else {
            let number = po.number.clone();
            self.show_order(&number, tx);
        }
        tx.scroll_to("workspace", 0., 0.);
        true
    }

    fn change_order(&mut self, o: &Order, receive: bool, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        if session
            .shortcut(id, crate::store::Operation::Inventory)
            .is_err()
        {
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
            notes: TextEdit::new(&o.notes),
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

    pub(super) fn accept_order_code(&mut self, code: &str, tx: &mut Tx) {
        if !self.shell.po.drawer_open(self) {
            return;
        }
        self.shell.po.search = TextEdit::new(code);
        self.shell.po.scanner = false;
        self.scan_order(tx);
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
        if po.mode == Mode::Edit {
            if po.supplier.is_empty() {
                tx.focus_when_shown("po-supplier", true);
                return self.feedback("Select a supplier.", tx);
            }
            if po.rows.is_empty() {
                tx.focus_when_shown("po-scan", true);
                return self.feedback("Add at least one item.", tx);
            }
            if session.order_filter_date(id, &po.due.text).is_err() {
                tx.focus_when_shown("po-date", true);
                return self.feedback("Enter a valid expected delivery date.", tx);
            }
            for (i, row) in po.rows.iter().enumerate() {
                if !row.qty.text.trim().parse::<i64>().is_ok_and(|q| q > 0) {
                    tx.focus_when_shown(format!("qty-{i}"), true);
                    return self.feedback("Quantity must be a positive whole number.", tx);
                }
                if row.cost.text.trim().is_empty()
                    || !hundredths(&row.cost.text).is_some_and(|n| n >= 0)
                {
                    tx.focus_when_shown(format!("cost-{i}"), true);
                    return self.feedback("Enter a non-negative unit cost.", tx);
                }
            }
        }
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
            session.submit_order_with_notes(
                id,
                edit,
                &po.supplier,
                &po.due.text,
                &lines,
                Some(&po.notes.text),
            )
        };
        match result{
            Ok(number) => {
                let cue = if po.mode == Mode::Receive { Some("delivery") }
                    else if po.number.is_empty() { Some("created") } else { None };
                self.show_order(&number, tx);
                self.shell.po.confirmation = cue;
                if let Some(name) = cue { self.effect(1, name, tx); }
            }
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
    if session
        .shortcut(id, crate::store::Operation::Inventory)
        .is_err()
        || s.shell
            .po
            .receiving_company
            .is_some_and(|company| company != id)
    {
        return el.child(caption("Purchase access unavailable. Reopen the company."));
    }
    if let Some(v) = &s.shell.bill.preview {
        return v.view(el, s, p, width);
    }
    if s.shell.inventory.form.is_some() {
        return super::super::view(el, s, p, session, id);
    }
    let po = &s.shell.po;
    if po.mode == Mode::Edit {
        return list::workspace(el, s, p, session, id, width);
    }
    if po.mode == Mode::List {
        return list::workspace(el, s, p, session, id, width);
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
        let title = caption(format!("{} · {} · {}", o.number, o.party, o.status)).wrap();
        let cue = if o.status == "Cancelled" {
            Some(s.confirmation("cancelled", p.primary))
        } else {
            po.confirmation.map(|name| s.confirmation(name, p.primary))
        };
        let completed = o.status == "Received";
        el = el.child(if cue.is_some() || completed {
            rune::row().center_y().gap(6.).children(cue)
                .children(completed.then(|| super::super::super::gestures::check(1., p.primary)))
                .child(title)
        } else { title });
        if !o.notes.is_empty() {
            el = el.child(caption(o.notes.clone()).wrap());
        }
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
                            s.show_order(&o.number, tx);
                            s.effect(1, "cancelled", tx);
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

    el = el
        .child(caption(po.party.clone()).wrap())
        .child(caption("Enter delivered units and actual unit costs. Use 0 to skip.").wrap());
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
        if let Some(amount) = row
            .qty
            .text
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|q| *q >= 0)
            .and_then(|q| q.checked_mul(hundredths(&row.cost.text)?))
        {
            el = el.child(caption(format!("Line total ₹{}", decimal(amount))));
        }
    }
    if let Some(total) = po
        .lines()
        .and_then(|lines| crate::store::inventory::orders::total(&lines).ok())
    {
        let label = "Delivery";
        el = el.child(caption(format!("{label} total ₹{}", decimal(total))));
    }
    el.child(button(
        p,
        "submit-order",
        "Record delivery",
        Startup::commit_order,
    ))
}
