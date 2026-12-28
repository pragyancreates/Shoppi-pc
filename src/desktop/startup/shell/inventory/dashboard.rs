use super::super::{Panel, control};
use rune::{col, row};

fn panel(p: &theme::Palette, width: f32, title: &str) -> El {
    col().w(width).gap(8.).padding(14.).radius(12.).fill(p.card)
        .border(1., p.border).child(caption(title).font(theme::TITLE).wrap())
}

fn set_group(s: &mut Startup, group: Option<usize>) {
    s.shell.stock_group = group;
    s.shell.stock_page = 0;
}
use super::*;
use crate::store::inventory::dashboard::Dashboard;

impl Startup {
    fn dashboard_item(&mut self, id: u64, key: &str, tx: &mut Tx) {
        let Page::Open(session, ..) = &self.page else {
            return;
        };
        let Ok(item) = session.catalog_item(id, key) else {
            return;
        };
        let mut form = Form::new(&item);
        if form.select(session, id, &item.preset) {
            self.shell.inventory.opener = format!("stock-{key}");
            self.shell.inventory.form = Some(form);
            tx.focus_when_shown("record-0", true);
        }
    }
    fn dashboard_order(&mut self, number: &str, tx: &mut Tx) {
        if self.navigate("/app/purchase-orders", tx) {
            self.show_order(number, tx)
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
    let Ok(board) = session.dashboard(id) else {
        return el.child(caption("Stock unavailable. Refresh to retry."));
    };
    let labels = [
        "Total SKUs",
        "In Stock",
        "Low Stock",
        "Out of Stock",
        "Negative",
    ];
    let counts = board.counts();
    let group = s.shell.stock_group;
    let cols = if width > 660. { 4 } else { 2 };
    for start in (0..4).step_by(cols) {
        let mut row = rune::row().gap(8.).w_full();
        for n in start..start + cols {
            let label = format!("{} · {}", labels[n], counts[n]);
            row = row.child(
                control(p, &format!("metric-{n}"), &label, move |s, _| {
                    set_group(s, (group != Some(n)).then_some(n));
                })
                .w((width - 8. * (cols - 1) as f32) / cols as f32)
                .padding(14.).gap(6.).radius(12.)
                .border(1., if group == Some(n) { p.primary } else { p.border })
                .child(caption(labels[n]).color(p.muted_foreground).wrap())
                .child(caption(counts[n].to_string()).font(theme::TITLE))
                .fill(if group == Some(n) { p.muted } else { p.card }),
            );
        }
        el = el.child(row);
    }
    if counts[4] > 0 {
        el = el.child(button(
            p,
            "negative",
            &format!("Negative stock · {}", counts[4]),
            |s, _| set_group(s, Some(4)),
        ));
    }
    if let Some(n) = group {
        el = el.child(button(
            p,
            "clear-group",
            &format!("{} · Clear filter", labels[n]),
            |s, _| set_group(s, None),
        ));
    }
    let paired = width >= 760.;
    let half = if paired { (width - 16.) / 2. } else { width };
    let needs = attention(panel(p, half, "Needs Attention"), p, &board, group, id, s.shell.stock_page);
    let mut activity = panel(p, half, "Recent Activity");
    if board.activity.is_empty() {
        activity = activity.child(caption("No stock changes yet."));
    }
    for (n, (key, name, reason, delta)) in board.activity.into_iter().enumerate() {
        let order = reason.split("/R").next().unwrap_or_default().to_owned();
        let label = if reason.starts_with("Sale ") {
            format!("{name} · Sale · {delta:+}")
        } else {
            format!("{name} · {reason} · {delta:+}")
        };
        activity = activity.child(button(p, &format!("activity-{n}"), &label, move |s, tx| {
            if reason.starts_with("PO/")
                && let Page::Open(session, ..) = &s.page
                && session.order(id, &order).is_ok()
            {
                s.dashboard_order(&order, tx);
            } else if let Some(key) = reason.strip_prefix("Sale ")
                && let Page::Open(session, ..) = &s.page
                && session.invoice(id, key).is_ok()
                && s.navigate("/app/invoices", tx)
            {
                s.view_saved_invoice(key, tx);
            } else {
                s.dashboard_item(id, &key, tx)
            }
        }));
    }
    el = if paired {
        el.child(row().gap(16.).child(needs).child(activity))
    } else {
        el.child(needs).child(activity)
    };
    let mut presets = session.item_presets(id).unwrap_or_default();
    presets.insert(0, (String::new(), "New item".into()));
    el = el.child(caption("Quick add").font(theme::TITLE));
    let chips = ((width / 166.) as usize).max(1);
    for group in presets.chunks(chips) {
        let mut strip = row().gap(8.);
        for (key, label) in group {
            let key = key.clone();
            let opener = if key.is_empty() { "quick-add".into() } else { format!("preset-{key}") };
            strip = strip.child(button(p, &opener.clone(), label, move |s, tx| {
                let mut form = Form::new(&Item::default());
                if !key.is_empty() && let Page::Open(session, ..) = &s.page
                    && !form.select(session, id, &key) {
                    return s.feedback("Preset is unavailable.", tx);
                }
                s.shell.inventory.opener = opener.clone();
                s.shell.inventory.form = Some(form);
                tx.focus_when_shown("record-0", true);
            }).w(width / chips as f32 - 8.).radius(20.));
        }
        el = el.child(strip);
    }
    el = el.child(caption("Suggested Orders & Restock").font(theme::TITLE).wrap());
    let cols = ((width / 330.) as usize).clamp(1, 3);
    let suggestions: Vec<_> = board.stock.iter().filter(|item|
        item.group != 1 && !s.shell.dismissed.contains(&item.key)).take(9).collect();
    if suggestions.is_empty() {
        el = el.child(caption("No outstanding restock suggestions.").wrap());
    }
    if !s.shell.dismissed.is_empty() {
        el = el.child(button(p, "show-restock", "Restore dismissed suggestions", |s, _| s.shell.dismissed.clear()));
    }
    for group in suggestions.chunks(cols) {
        let mut strip = row().gap(12.);
        for item in group {
            let key = item.key.clone();
            let dismiss = key.clone();
            let qty = item.quantity;
            let reason = if item.units < 0 { "Negative stock" } else if item.units == 0 {
                "Out of stock"
            } else { "At or below reorder point" };
            let card = panel(p, (width + 12.) / cols as f32 - 12., &item.name)
                .child(caption(reason).color(if item.units <= 0 { p.destructive } else { p.foreground }).wrap())
                .child(caption(format!("On hand {} · Order {qty}", item.units)).font(theme::FIGURE).wrap())
                .child(button(p, &format!("restock-{key}"), &format!("Restock {}", item.name), move |s, tx| {
                    let Page::Open(session, ..) = &s.page else { return };
                    let Ok(item) = session.catalog_item(id, &key) else { return };
                    if s.navigate("/app/purchase-orders", tx) {
                        s.new_order(tx);
                        s.shell.po.restock(&item, qty);
                    }
                }))
                .child(button(p, &format!("dismiss-{dismiss}"), &format!("Dismiss {}", item.name), move |s, tx| {
                    s.shell.dismissed.insert(dismiss.clone());
                    tx.focus_when_shown("show-restock", true);
                }));
            strip = strip.child(card);
        }
        el = el.child(strip);
    }
    if let Ok(rows) = session.stock_report(id, 30) {
        for item in rows.into_iter().filter(|r| !r.archived && r.kind == "Tracked") {
            let f = crate::store::inventory::planning::forecast(&item.moves, None, item.units);
            if !f.alerts.is_empty() {
                el = el.child(caption(format!("Last 30 days · {} · {}", item.name, f.alerts.join(", "))).wrap());
            }
        }
    }
    el.child(button(p, "dashboard-tour", "Guided tour", |s, tx| {
        s.show_panel(Panel::Tour(0), tx)
    }))
}

fn attention(
    mut el: El,
    p: &theme::Palette,
    board: &Dashboard,
    group: Option<usize>,
    id: u64,
    page: usize,
) -> El {
    el = el.child(caption(format!("Default reorder point {}", board.point)).wrap());
    for o in board.overdue.iter().take(2) {
        let number = o.number.clone();
        el = el.child(button(
            p,
            &format!("late-{number}"),
            &format!("Overdue · {number} · {} · {}", o.party, o.due),
            move |s, tx| s.dashboard_order(&number, tx),
        ));
    }
    if board.overdue.len() > 2 {
        el = el.child(button(p, "overdue-list", &format!("View orders · {} overdue", board.overdue.len()),
            |s, tx| { s.navigate("/app/purchase-orders", tx); }));
    }
    let matches: Vec<_> = board.stock.iter()
        .filter(|v| group.map_or(v.group != 1, |n| n == 0 || n == v.group)).collect();
    let page = page.min(matches.len().saturating_sub(1) / 5);
    let mut last = 0;
    for item in matches.iter().skip(page * 5).take(5) {
        if last != item.group {
            last = item.group;
            el = el.child(caption(["", "In stock", "Low stock", "Out of stock", "Negative stock"][last])
                .color(if last >= 3 { p.destructive } else { p.foreground }));
        }
        let key = item.key.clone();
        el = el.child(button(
            p,
            &format!("stock-{key}"),
            &format!("{} · On hand {}", item.name, item.units),
            move |s, tx| s.dashboard_item(id, &key, tx),
        ));
    }
    for (enabled, label, index) in [
        (page > 0, "Previous stock", page.saturating_sub(1)),
        ((page + 1) * 5 < matches.len(), "Next stock", page + 1),
    ] {
        if enabled {
            el = el.child(button(p, label, label, move |s, tx| {
                s.shell.stock_page = index;
                tx.focus_when_shown(format!("metric-{}", group.unwrap_or(0)), true);
            }));
        }
    }
    if matches.is_empty() && (group.is_some() || board.overdue.is_empty()) {
        el = el.child(caption(if group.is_none() {
            "No stock or order alerts."
        } else {
            "No matching items."
        }))
    }
    el
}
