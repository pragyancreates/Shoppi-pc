use super::super::{Panel, control, icons};
use super::*;
use crate::store::inventory::dashboard::Dashboard;
use rune::{col, row};

fn panel(p: &theme::Palette, width: f32, title: &str) -> El {
    col().w(width).gap(8.).padding(14.).radius(12.).fill(p.card)
        .border(1., p.border).shadow(2., 7., rune::Color::default().alpha(0.07))
        .child(caption(title).font(rune::TextStyle::new(17., 600.)).wrap())
}

fn set_group(s: &mut Startup, group: Option<usize>) {
    s.shell.stock_group = group;
    s.shell.stock_page = 0;
}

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
            let tile = (width - 8. * (cols - 1) as f32) / cols as f32;
            let glyph = [&icons::BOX, &icons::CHECK, &icons::ALERT, &icons::ALERT][n];
            let tone = [p.muted_foreground, p.primary, p.chart_2, p.destructive][n];
            row = row.child(
                control(p, &format!("metric-{n}"), &label, move |s, _| {
                    set_group(s, (group != Some(n)).then_some(n));
                })
                .w(tile).padding(14.).gap(12.).radius(12.)
                .shadow(2., 8., rune::Color::default().alpha(0.08))
                .child(rune::icon(glyph, 18.).color(tone).absolute(tile - 32., 14.))
                .border(1., if group == Some(n) { p.primary } else { p.border })
                .child(caption(labels[n].to_uppercase()).w(tile - 48.).color(p.muted_foreground).wrap())
                .child(caption(counts[n].to_string()).font(rune::TextStyle::new(if tile > 180. { 34. } else { 22. }, 600.)
                    .family(rune::Family::Named("Geist Mono"))).wrap())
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
        ).w(width.min(250.)).border(1., p.destructive));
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
        let tone = if delta < 0 { p.destructive } else { p.primary };
        let arrow = if delta < 0 { &icons::OUTGOING } else { &icons::INCOMING };
        let detail = if reason.starts_with("Sale ") { "Sale".to_owned() } else { reason.clone() };
        activity = activity.child(control(p, &format!("activity-{n}"), &label, move |s, tx| {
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
        }).w_full().radius(10.).py(9.).hover(p.muted)
            .child(row().gap(10.).center_y()
                .child(rune::icon(arrow, 18.).color(tone))
                .child(col().w((half - 154.).max(80.)).gap(3.)
                    .child(caption(name).wrap()).child(caption(detail).color(p.muted_foreground).wrap()))
                .child(caption(format!("{delta:+}")).font(theme::FIGURE).w(72.).align(rune::Align::End).wrap())));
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
    let limit = if s.shell.all_presets { presets.len() } else { chips.min(presets.len()) };
    for group in presets[..limit].chunks(chips) {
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
    if presets.len() > chips {
        el = el.child(button(p, "all-presets",
            if s.shell.all_presets { "Show fewer presets" } else { "Show all presets" },
            |s, _| s.shell.all_presets ^= true).w(width.min(192.)));
    }
    el = el.child(caption("Suggested Orders & Restock").font(theme::TITLE).wrap());
    let cols = ((width / 330.) as usize).clamp(1, 3);
    let report = session.stock_report(id, 90).ok();
    let plans: std::collections::HashMap<_, _> = report.iter().flatten()
        .map(|r| (r.key.as_str(), r)).collect();
    let suggestions: Vec<_> = board.stock.iter().filter(|item|
        item.group != 1 && !s.shell.dismissed.contains(&item.key)
        && !plans.get(item.key.as_str()).is_some_and(|r| r.hidden)).collect();
    let page = s.shell.restock_page.min(suggestions.len().saturating_sub(1) / 9);
    if suggestions.is_empty() {
        el = el.child(caption("No outstanding restock suggestions.").wrap());
    }
    if !s.shell.dismissed.is_empty() {
        el = el.child(button(p, "show-restock", "Restore dismissed suggestions", |s, _| s.shell.dismissed.clear()));
    }
    if suggestions.len() > 9 {
        let pages = suggestions.len().div_ceil(9);
        el = el.child(button(p, "restock-page",
            &format!("Suggestions · Page {} of {pages} · Next", page + 1),
            move |s, _| s.shell.restock_page = (page + 1) % pages).w(width.min(312.)));
    }
    let start = page * 9;
    for group in suggestions[start..(start + 9).min(suggestions.len())].chunks(cols) {
        let mut strip = row().gap(12.);
        for item in group {
            let key = item.key.clone();
            let dismiss = key.clone();
            let mut qty = item.quantity;
            let mut detail = String::new();
            if let Some(plan) = plans.get(item.key.as_str()) {
                let f = crate::store::inventory::planning::forecast(&plan.moves, plan.lead, item.units);
                let suggested = if let Some((point, units)) = f.suggested {
                    qty = units;
                    format!("Suggested point {point}")
                } else {
                    "Lead time unknown · using saved quantity".to_owned()
                };
                detail = format!("{} · Reorder at {}\n{suggested}\n{:.2}/day · {} confidence",
                    plan.sku, plan.point, f.mean, f.confidence);
            }
            let reason = if item.units < 0 { "Negative stock" } else if item.units == 0 {
                "Out of stock"
            } else { "At or below reorder point" };
            let card = panel(p, (width + 12.) / cols as f32 - 12., &item.name)
                .child(caption(reason).color(p.foreground).wrap().px(8.).py(4.)
                    .fill(p.destructive.alpha(0.09)).radius(10.))
                .child(caption(detail).wrap())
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
    if let Some(rows) = report {
        for item in rows.into_iter().filter(|r| !r.archived && r.kind == "Tracked") {
            let alerts = item.recent_alerts();
            if !alerts.is_empty() {
                el = el.child(caption(format!("Last 30 days · {} · {}", item.name, alerts.join(", "))).wrap());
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
    let matches: Vec<_> = if let Some(n) = group {
        board.stock.iter().filter(|v| n == 0 || n == v.group).collect()
    } else {
        // Keep every shortage severity visible even for a large catalogue.
        [4, 3, 2].into_iter().flat_map(|n|
            board.stock.iter().filter(move |v| v.group == n).take(if n == 4 { 1 } else { 2 })
        ).collect()
    };
    if group.is_none() && board.stock.iter().filter(|v| v.group != 1).count() > matches.len() {
        el = el.child(button(p, "more-stock", "View all stock", |s, _| set_group(s, Some(0))));
    }
    let page = page.min(matches.len().saturating_sub(1) / 5);
    let mut last = 0;
    for item in matches.iter().skip(page * 5).take(5) {
        if last != item.group {
            last = item.group;
            el = el.child(caption(["", "In stock", "Low stock", "Out of stock", "Negative stock"][last])
                .color(p.foreground));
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
