use super::super::super::super::{control, gestures, glass, icons};
use super::*;
use rune::{Align, ScrollSpec, TextStyle, col, row};

const STATES: [&str; 3] = ["Submitted", "Received", "Cancelled"];
const PAGE: usize = 20;

fn small(value: impl Into<String>, p: &theme::Palette) -> El {
    caption(value.into())
        .font(TextStyle::new(12., 400.).lh(16.))
        .color(p.muted_foreground)
}

fn date(value: &str) -> String {
    let mut parts = value.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return "—".into();
    };
    let months = [
        "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some(month) = m.parse::<usize>().ok().and_then(|n| months.get(n)) else {
        return value.into();
    };
    format!("{month} {}, {y}", d.trim_start_matches('0'))
}

fn clear(s: &mut Startup, tx: &mut Tx) {
    s.shell.po = Purchases::default();
    tx.focus("new-order", true);
}

fn menu_pose(s: &Startup) -> f32 {
    let list = &s.shell.po.list;
    s.dropdown_pose(list.choosing, list.menu_from)
}

pub(super) fn toggle_menu(s: &mut Startup, tx: &mut Tx) {
    s.shell.po.list.menu_from = menu_pose(s);
    let open = !s.shell.po.list.choosing;
    s.shell.po.list.choosing = open;
    if !open { tx.focus_when_shown("filter-party", true); }
    s.effect(0, if open { "dropdown" } else { "collapse" }, tx);
}

// Distance in arms, with the bend at one. Reverse from the visible stroke.
fn mark(s: &Startup, i: usize) -> f32 {
    let list = &s.shell.po.list;
    let checked = list.statuses[i];
    let target = if checked { 2. } else { 0. };
    if i != list.operated { return target; }
    let from = list.check_from;
    if checked {
        let elapsed = s.progress("check").unwrap_or(1.) * 156.
            + from.min(1.) * 60. + (from - 1.).max(0.) * 96.;
        (elapsed / 60.).min(1.) + ((elapsed - 60.) / 96.).clamp(0., 1.)
    } else {
        let elapsed = s.progress("uncheck").unwrap_or(1.) * 132.
            + (2. - from).min(1.) * 84. + (1. - from).max(0.) * 48.;
        2. - (elapsed / 84.).min(1.) - ((elapsed - 84.) / 48.).clamp(0., 1.)
    }
}

fn filters(
    s: &Startup,
    p: &theme::Palette,
    width: f32,
    suppliers: Vec<(String, String)>,
    active: bool,
    searchable: bool,
) -> El {
    let po = &s.shell.po;
    let wide = width >= 1024.;
    let w = if wide {
        (width - 82.) / 4.
    } else {
        width - 34.
    };
    let mut strip = if wide { row() } else { col() };
    strip = strip
        .w(width)
        .min_h(108.)
        .gap(16.)
        .padding(16.)
        .radius(12.)
        .fill(p.card)
        .border(1., p.border);
    let mut checks = if w >= 275. { row() } else { col() };
    checks = checks.gap(8.);
    for (i, name) in STATES.into_iter().enumerate() {
        let checked = po.list.statuses[i];
        let mut circle = col()
            .size(16., 16.)
            .radius(8.)
            .border(1., p.border)
            .center();
        let arms = mark(s, i);
        if checked { circle = circle.fill(p.primary); }
        if arms > 0. {
            let ink = if checked { p.primary_foreground } else { p.primary };
            circle = circle.child(gestures::tick_mark(arms, ink));
        }
        checks = checks.child(
            control(
                p,
                &format!("po-status-{i}"),
                &format!(
                    "{name} · {}",
                    if checked { "selected" } else { "unselected" }
                ),
                move |s, tx| {
                    s.shell.po.list.check_from = mark(s, i);
                    s.shell.po.list.operated = i;
                    s.shell.po.list.statuses[i] ^= true;
                    s.effect(0, if checked { "uncheck" } else { "check" }, tx);
                    s.shell.po.list.page[0] = 0;
                },
            ).role("checkbox").checked(checked)
            .child(
                row()
                    .center_y()
                    .gap(6.)
                    .child(circle)
                    .child(caption(name).font(theme::BODY.lh(20.))),
            ),
        );
    }
    strip = strip.child(col().w(w).gap(6.).child(small("Status", p)).child(checks));
    let current = po
        .list
        .supplier
        .as_ref()
        .map_or("All suppliers", |v| v.1.as_str());
    let mut selector = col().w(w).gap(6.).child(small("Supplier", p)).child(
        control(
            p,
            "filter-party",
            &format!("Supplier · {current}"),
            toggle_menu,
        )
        .w(w)
        .min_h(32.)
        .px(12.)
        .radius(10.)
        .border(1., p.border)
        .center()
        .child(
            row()
                .center_y()
                .child(
                    caption(current.to_owned())
                        .font(TextStyle::new(12., 400.))
                        .w(w - 42.)
                        .wrap(),
                )
                .child(gestures::chevron(menu_pose(s), 16., p.muted_foreground)),
        ),
    );
    if po.list.choosing || s.progress("collapse").is_some() {
        let mut menu = col()
            .w(w)
            .h(180.)
            .key("po-suppliers")
            .scroll(ScrollSpec::default())
            .fill(p.card);
        for (key, name) in std::iter::once((String::new(), "All suppliers".into())).chain(suppliers)
        {
            let choice = (!key.is_empty()).then(|| (key.clone(), name.clone()));
            menu = menu.child(
                control(p, &format!("po-party-{key}"), &name, move |s, tx| {
                    s.shell.po.list.supplier.clone_from(&choice);
                    toggle_menu(s, tx);
                    s.shell.po.list.page[0] = 0;
                })
                .w(w)
                .min_h(32.)
                .hover(p.muted)
                .child(caption(name).wrap()),
            );
        }
        let k = menu_pose(s);
        if !po.list.choosing { menu = menu.inert(); }
        selector = selector.child(col().size(w, 180.).clip_rounded(0.)
            .child(menu.opacity(k).absolute(0., -4. * (1. - k))));
    }
    let mut dates = row().gap(4.);
    for (i, name) in ["From", "To"].into_iter().enumerate() {
        let blank = TextEdit::new("");
        let edit = po.list.dates[i].as_ref().unwrap_or(&blank);
        let dw = (w - 4.) / 2.;
        dates = dates.child(
            col()
                .gap(4.)
                .w(dw)
                .child(small(name, p))
                .child(
                    inventory_field(p, edit, format!("Created {name}"))
                        .key(format!("po-date-{i}"))
                        .placeholder("dd-mm-yyyy", p.muted_foreground)
                        .w(dw)
                        .h(32.)
                        .py(4.)
                        .px(10.)
                        .font(TextStyle::new(13., 400.))
                        .border(1., p.border)
                        .radius(10.)
                        .on_edit(move |s: &mut Startup| {
                            s.shell.po.list.page[0] = 0;
                            s.shell.po.list.dates[i].get_or_insert_with(|| TextEdit::new(""))
                        }),
                )
                .child(calendar::trigger(p, i, None).absolute(dw - 31., 24.)),
        );
    }
    strip = strip.child(selector).child(
        col()
            .w(w)
            .gap(6.)
            .child(small("Date Range", p))
            .child(dates),
    );
    let mut actions = col().w(w).gap(4.);
    if searchable {
        actions = actions.child(
            inventory_field(p, &po.search, "Search order or supplier".into())
                .key("po-search")
                .placeholder("Search order or supplier", p.muted_foreground)
                .w(w)
                .h(32.)
                .py(4.)
                .border(1., p.border)
                .radius(10.)
                .on_edit(|s: &mut Startup| {
                    s.shell.po.list.page[0] = 0;
                    &mut s.shell.po.search
                }),
        );
    }
    if active {
        actions = actions.child(button(p, "clear-orders", "Clear filters", clear));
    }
    strip.child(actions)
}

fn grid<const N: usize>(
    p: &theme::Palette,
    width: f32,
    names: [&str; N],
    values: Option<[String; N]>,
    widths: [f32; N],
    amount: usize,
) -> El {
    let wide = width >= 850.;
    let header = values.is_none();
    let mut line = if wide { row().center_y() } else { col() };
    line = line.w(width).padding(8.).gap(if wide { 16. } else { 4. });
    if header {
        line = line.fill(p.card).min_h(40.);
    }
    let data = values.unwrap_or_else(|| names.map(String::from));
    for (i, value) in data.into_iter().enumerate() {
        let w = if wide { widths[i] - 16. } else { width - 16. };
        let value = if wide || header {
            value
        } else {
            format!("{}   {value}", names[i])
        };
        let mut font = TextStyle::new(
            14.,
            if header || i == 0 || i == amount {
                500.
            } else {
                400.
            },
        )
        .lh(20.);
        if !header && (i == 0 || i == amount) {
            font = font.mono();
        }
        let mut cell = caption(value).w(w).font(font).wrap();
        if i == amount && wide {
            cell = cell.align(Align::End);
        }
        if header || (N == 5 && (i == 1 || i == 4)) || (N == 7 && i >= 5) {
            cell = cell.color(p.muted_foreground);
        }
        if i == 0 && N == 5 && !header {
            cell = col().w(w).gap(4.).child(cell).child(
                caption("Imported from Tally")
                    .font(TextStyle::new(12., 600.).lh(16.))
                    .border(1., p.border)
                    .radius(12.)
                    .px(10.)
                    .py(3.)
                    .w(w)
                    .wrap(),
            );
        }
        line = line.child(cell);
    }
    col().child(line).child(col().w(width).h(1.).fill(p.border))
}

fn pages(mut el: El, p: &theme::Palette, tab: usize, page: usize, count: usize) -> El {
    if count <= PAGE {
        return el;
    }
    let mut bar = row().center_y().gap(12.).child(caption(format!(
        "Showing {}–{} of {count}",
        page * PAGE + 1,
        ((page + 1) * PAGE).min(count)
    )));
    for (name, next) in [
        ("Previous", page.checked_sub(1)),
        ("Next", ((page + 1) * PAGE < count).then_some(page + 1)),
    ] {
        if let Some(next) = next {
            bar = bar.child(button(p, name, name, move |s, tx| {
                s.shell.po.list.page[tab] = next;
                tx.scroll_to("workspace", 0., 0.);
            }));
        } else {
            bar = bar.child(small(name, p));
        }
    }
    el = el.child(bar);
    el
}

pub(super) fn workspace(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let po = &s.shell.po;
    let Ok(suppliers) = session.order_suppliers(id) else {
        return el.child(caption("Failed to load purchase orders").role("alert"));
    };
    let imports = session.purchase_imports(id, po.list.page[1], PAGE);
    let show_tabs = imports.as_ref().is_ok_and(|book| book.matches > 0);
    let history = po.list.history && show_tabs;
    let query = if po.mode == Mode::Edit {
        po.list.search.trim()
    } else {
        po.search.text.trim()
    }
    .to_lowercase();
    let f = &po.list;
    let [from, to] = f
        .dates
        .each_ref()
        .map(|d| session.order_filter_date(id, d.as_ref().map_or("", |d| d.text.as_str())));
    let active = f.statuses.contains(&true)
        || f.supplier.is_some()
        || !query.is_empty()
        || f.dates.iter().flatten().any(|d| !d.text.is_empty());
    let valid = matches!((&from,&to),(Ok(a),Ok(b)) if b.is_empty() || a<=b);
    let mut has_orders = false;
    let mut orders = Vec::with_capacity(PAGE);
    let mut count = 0;
    let mut stats_by_status = [(0usize, Some(0i64)); 3];
    let read = session.visit_orders(id, |o, created| {
        has_orders = true;
        let day = created.as_ref();
        let matches = (!f.statuses.contains(&true)
            || STATES
                .iter()
                .enumerate()
                .any(|(i, name)| f.statuses[i] && o.status == *name))
            && f.supplier
                .as_ref()
                .is_none_or(|(key, _)| key == &o.supplier)
            && from
                .as_ref()
                .is_ok_and(|a| a.is_empty() || day.is_some_and(|d| d >= a))
            && to
                .as_ref()
                .is_ok_and(|b| b.is_empty() || day.is_some_and(|d| d <= b))
            && (query.is_empty()
                || format!("{} {} {} {}", o.number, o.party, o.status, o.due)
                    .to_lowercase()
                    .contains(&query));
        if !matches { return; }
        if let Some(index) = STATES.iter().position(|&state| state == o.status) {
            let (n, total) = &mut stats_by_status[index];
            *n += 1;
            *total = total.and_then(|sum| sum.checked_add(o.lines.1?));
        }
        if !history && count / PAGE <= f.page[0] {
            if count % PAGE == 0 { orders.clear(); }
            orders.push((o, created));
        }
        count += 1;
    });
    if read.is_err() {
        return el.child(caption("Failed to load purchase orders").role("alert"));
    }
    let heading = col()
        .w(width - 98.)
        .child(
            caption("Purchase orders")
                .font(TextStyle::new(24., 600.).lh(32.))
                .wrap()
                .label("Workspace: Purchase Orders"),
        )
        .child(small(format!("{} orders", count), p));
    let new = glass::primary(
        control(p, "new-order", "New purchase order", Startup::new_order),
        p,
    )
    .radius(12.)
    .size(98., 32.)
    .center()
    .child(
        row()
            .center_y()
            .gap(10.)
            .child(rune::icon(&icons::PLUS, 16.).color(p.primary_foreground))
            .child(
                caption("New PO")
                    .font(TextStyle::new(12., 600.))
                    .color(p.primary_foreground),
            ),
    );
    el = el
        .gap(24.)
        .child(row().center_y().child(heading).child(new));
    let mut section = col().w(width).gap(8.);
    if show_tabs {
        let mut tabs = row().w(270.).padding(4.).radius(12.).fill(p.muted);
        for (is_history, key, name) in [
            (false, "po-live", "Purchase orders"),
            (true, "po-history", "Imported history"),
        ] {
            let mut tab = control(p, key, name, move |s, _| {
                s.shell.po.calendar = None;
                s.shell.po.list.history = is_history;
                s.shell.po.list.choosing = false;
            })
            .size(130., 28.)
            .radius(10.)
            .center();
            if history == is_history {
                tab = tab.fill(p.background).label(format!("{name} · selected"));
            }
            tabs = tabs.child(
                tab.child(caption(name).font(TextStyle::new(14., 500.)).color(
                    if history == is_history {
                        p.foreground
                    } else {
                        p.muted_foreground
                    },
                )),
            );
        }
        section = section.child(tabs);
    }
    let mut table = glass::card(col().w(width), p).radius(16.);
    let w = width - 2.;
    if history {
        let records = imports.unwrap_or_default();
        let page = f.page[1].min(records.matches.saturating_sub(1) / PAGE);
        let names = ["Voucher No", "Date", "Supplier", "Amount", "Narration"];
        let widths = [140., 130., 140., 118., w - 528.];
        if w >= 850. {
            table = table.child(grid(p, w, names, None, widths, 3));
        }
        for v in &records.rows {
            table = table.child(grid(
                p,
                w,
                names,
                Some([
                    v.number.clone(),
                    date(&v.date),
                    v.party.clone(),
                    format!("₹{}", reports::money(v.credit.max(v.debit))),
                    v.detail.clone(),
                ]),
                widths,
                3,
            ));
        }
        section = section
            .child(
                caption("These are imported accounting records, not purchase orders.")
                    .font(theme::BODY.lh(20.))
                    .color(p.muted_foreground)
                    .wrap(),
            )
            .child(col().py(4.).child(table));
        return el.child(pages(section, p, 1, page, records.matches));
    }
    if imports.is_err()
        && session
            .shortcut(id, crate::store::Operation::Billing)
            .is_ok()
    {
        section = section.child(caption("Imported purchases unavailable").role("alert"));
    }
    let mut stats = col().gap(8.);
    let columns = if width >= 640. { 4 } else { 2 };
    let cw = (width + 8.) / columns as f32 - 8.;
    for group in ["Total", "Submitted", "Received", "Cancelled"].chunks(columns) {
        let mut line = row().gap(8.);
        for &name in group {
            let (number, sum) = STATES.iter().position(|&state| state == name)
                .map_or((count, None), |i| stats_by_status[i]);
            let mut card = glass::card(col().size(cw, 82.).py(8.).gap(2.), p)
                .radius(16.)
                .child(small(name, p).w(cw - 2.).align(Align::Center))
                .child(
                    caption(number.to_string())
                        .font(TextStyle::new(18., 600.).mono().lh(28.))
                        .w(cw - 2.)
                        .align(Align::Center),
                );
            if matches!(name, "Submitted" | "Received") {
                let amount = sum.map_or_else(
                    || "Amount unavailable".into(),
                    |n| format!("₹{}", reports::money(n)),
                );
                card = card.child(
                    small(amount, p)
                        .font(TextStyle::new(12., 400.).mono().lh(16.))
                        .w(cw - 2.)
                        .align(Align::Center),
                );
            }
            line = line.child(card);
        }
        stats = stats.child(line);
    }
    el = el
        .child(section.child(stats))
        .child(filters(s, p, width, suppliers, active, has_orders));
    if let Some((i @ 0..=1, index)) = po.calendar {
        el = el.child(
            row()
                .child(col().w(if width >= 1024. { width / 2. } else { 0. }))
                .child(calendar::view(p, i, index, width)),
        );
    }
    if !valid {
        return el.child(
            caption("Check the date range. Enter valid dates in ascending order.")
                .role("alert")
                .wrap(),
        );
    }
    if orders.is_empty() {
        let title = if active {
            "No purchase orders match these filters"
        } else {
            "No purchase orders created"
        };
        let description = if active {
            "Try clearing the filters to see all purchase orders."
        } else if show_tabs {
            "Create your first purchase order to track inventory procurement from your suppliers. Imported accounting records are in the Imported history tab."
        } else {
            "Create your first purchase order to track inventory procurement from your suppliers."
        };
        let mut actions = row().gap(12.).center_y();
        if active {
            actions = actions.child(button(p, "po-reset", "Clear filters", clear));
        } else {
            actions = actions.child(
                glass::primary(control(p, "create-po", "Create PO", Startup::new_order), p)
                    .size(99., 36.)
                    .center()
                    .radius(12.)
                    .child(
                        caption("Create PO")
                            .font(TextStyle::new(14., 600.))
                            .color(p.primary_foreground),
                    ),
            );
            if show_tabs {
                actions = actions.child(
                    control(p, "view-imports", "View imported history", |s, _| {
                        s.shell.po.list.history = true
                    })
                    .px(16.)
                    .min_h(36.)
                    .center()
                    .child(caption("View imported history").font(TextStyle::new(14., 500.))),
                );
            }
        }
        return el.child(
            col()
                .w(width)
                .py(64.)
                .center()
                .gap(16.)
                .child(rune::icon(&icons::CLIPBOARD, 48.).color(p.muted_foreground.alpha(0.5)))
                .child(
                    col()
                        .gap(4.)
                        .center()
                        .child(
                            caption(title)
                                .font(TextStyle::new(18., 600.).lh(28.))
                                .wrap(),
                        )
                        .child(
                            caption(description)
                                .w(width.min(384.))
                                .align(Align::Center)
                                .font(theme::BODY.lh(20.))
                                .color(p.muted_foreground)
                                .wrap(),
                        ),
                )
                .child(col().py(4.).child(actions)),
        );
    }
    let page = f.page[0].min((count - 1) / PAGE);
    let names = [
        "PO Number",
        "Supplier",
        "Status",
        "Items",
        "Total Cost",
        "Expected",
        "Created",
    ];
    let widths = [130., w - 750., 160., 80., 120., 130., 130.];
    if w >= 850. {
        table = table.child(grid(p, w, names, None, widths, 4));
    }
    for (o, created) in &orders {
        let number = o.number.clone();
        let label = format!("{} · {} · {}", number, o.party, o.status);
        let amount = o.lines.1.map_or_else(
            || "Unavailable".into(),
            |n| format!("₹{}", reports::money(n)),
        );
        let values = [
            number.clone(),
            o.party.clone(),
            o.status.clone(),
            o.lines.0.to_string(),
            amount,
            date(&o.due),
            created.as_ref().map_or_else(|| "—".into(), |s| date(s)),
        ];
        table = table.child(
            control(p, &format!("open-{number}"), &label, move |s, tx| {
                s.show_order(&number, tx)
            })
            .hover(p.muted)
            .child(grid(p, w, names, Some(values), widths, 4)),
        );
    }
    pages(el.child(table), p, 0, page, count)
}
