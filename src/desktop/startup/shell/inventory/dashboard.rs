use super::super::Panel;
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
        if form.select(session, id, &item.preset) && self.navigate("/app/catalog", tx) {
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
                button(p, &format!("metric-{n}"), &label, move |s, _| {
                    s.shell.stock_group = if group == Some(n) { None } else { Some(n) };
                })
                .w((width - 8. * (cols - 1) as f32) / cols as f32)
                .min_h(58.)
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
            |s, _| s.shell.stock_group = Some(4),
        ));
    }
    if let Some(n) = group {
        el = el.child(button(
            p,
            "clear-group",
            &format!("{} · Clear filter", labels[n]),
            |s, _| s.shell.stock_group = None,
        ));
    }
    el = attention(el, p, &board, group, id);
    if let Ok(rows) = session.stock_report(id, 30) {
        for item in rows
            .into_iter()
            .filter(|r| !r.archived && r.kind == "Tracked")
        {
            let f = crate::store::inventory::planning::forecast(&item.moves, None, item.units);
            if !f.alerts.is_empty() {
                el = el.child(
                    caption(format!(
                        "Last 30 days · {} · {}",
                        item.name,
                        f.alerts.join(", ")
                    ))
                    .wrap(),
                );
            }
        }
    }
    el = el.child(caption("Recent activity").font(theme::TITLE));
    if board.activity.is_empty() {
        el = el.child(caption("No stock changes yet."))
    }
    for (n, (key, name, reason, delta)) in board.activity.into_iter().enumerate() {
        let order = reason.split("/R").next().unwrap_or_default().to_owned();
        let label = if reason.starts_with("Sale ") {
            format!("{name} · Sale · {delta:+}")
        } else {
            format!("{name} · {reason} · {delta:+}")
        };
        el = el.child(button(p, &format!("activity-{n}"), &label, move |s, tx| {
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
    el = el
        .child(caption("Quick add").font(theme::TITLE))
        .child(button(p, "quick-add", "New item", |s, tx| {
            if s.navigate("/app/catalog", tx) {
                s.new_record(tx)
            }
        }));
    if let Ok(presets) = session.item_presets(id) {
        for (key, label) in presets.into_iter().take(8) {
            el = el.child(button(p, &format!("preset-{key}"), &label, move |s, tx| {
                if s.navigate("/app/catalog", tx) {
                    s.new_record(tx);
                    if let Page::Open(session, ..) = &s.page
                        && let Some(form) = &mut s.shell.inventory.form
                    {
                        form.select(session, id, &key);
                    }
                }
            }));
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
) -> El {
    el = el.child(caption(format!("Needs attention · Reorder point {}", board.point)).wrap());
    for o in &board.overdue {
        let number = o.number.clone();
        el = el.child(button(
            p,
            &format!("late-{number}"),
            &format!("Overdue · {number} · {} · {}", o.party, o.due),
            move |s, tx| s.dashboard_order(&number, tx),
        ));
    }
    let mut shown = 0;
    for item in board
        .stock
        .iter()
        .filter(|v| group.map_or(v.group != 1, |n| n == 0 || n == v.group))
    {
        if group.is_none() && shown == 5 {
            el = el.child(button(p, "more-stock", "Show all stock", |s, _| {
                s.shell.stock_group = Some(0)
            }));
            break;
        }
        shown += 1;
        let key = item.key.clone();
        el = el.child(button(
            p,
            &format!("stock-{key}"),
            &format!("{} · On hand {}", item.name, item.units),
            move |s, tx| s.dashboard_item(id, &key, tx),
        ));
        if item.group != 1 {
            let key = item.key.clone();
            let qty = item.quantity;
            el = el.child(button(
                p,
                &format!("restock-{key}"),
                &format!("Restock {}", item.name),
                move |s, tx| {
                    let Page::Open(session, ..) = &s.page else {
                        return;
                    };
                    let Ok(item) = session.catalog_item(id, &key) else {
                        return;
                    };
                    if s.navigate("/app/purchase-orders", tx) {
                        s.new_order(tx);
                        s.shell.po.restock(&item, qty);
                    }
                },
            ));
        }
    }
    if shown == 0 && board.overdue.is_empty() {
        el = el.child(caption(if group.is_none() {
            "No stock or order alerts."
        } else {
            "No matching items."
        }))
    }
    el
}
