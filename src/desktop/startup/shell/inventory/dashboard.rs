use super::super::glass;
use super::super::{Panel, control, icons};
use super::*;
use crate::store::inventory::dashboard::Dashboard;
use rune::{TextStyle, col, row};

const SMALL: TextStyle = TextStyle::new(12., 400.).lh(16.);
const LABEL: TextStyle = TextStyle::new(12., 500.).lh(16.);
const GROUP: TextStyle = TextStyle::new(12., 600.).lh(16.).tracking(0.6);
const SECTION: TextStyle = TextStyle::new(16., 600.).lh(24.).tracking(-0.4);

fn panel(p: &theme::Palette, width: f32, title: &str) -> El {
    glass::card(
        col()
            .w(width)
            .gap(8.)
            .padding(if width >= 400. { 24. } else { 16. }),
        p,
    )
    .child(caption(title).font(SECTION).wrap())
}

fn metric(
    p: &theme::Palette,
    n: usize,
    title: &str,
    counts: [usize; 5],
    group: Option<usize>,
    width: f32,
) -> El {
    let label = format!("{title} · {}", counts[n]);
    let glyph = [&icons::BOX, &icons::CHECK, &icons::ALERT, &icons::EMPTY][n];
    let tone = [
        p.muted_foreground,
        p.stock_healthy,
        p.stock_low_text,
        p.stock_out,
    ][n];
    let base = [
        p.metric_neutral_bg,
        p.metric_healthy_bg,
        p.metric_warning_bg,
        p.metric_danger_bg,
    ][n];
    let edge = if group == Some(n) {
        p.primary
    } else if n == 3 {
        tone.alpha(0.6)
    } else {
        p.border.alpha(0.6)
    };
    let pad = if width >= 200. { 20. } else { 12. };
    let mut tile = glass::card(
        control(p, &format!("metric-{n}"), &label, move |s, _| {
            set_group(s, (group != Some(n)).then_some(n));
        }),
        p,
    )
    .w(width)
    .padding(pad)
    .gap(16.)
    .border(1., edge)
    .fill(base)
    .hover(p.muted);
    if n == 0 {
        tile = tile.linear_gradient(
            135_f32.to_radians(),
            [
                (0., p.primary.alpha(0.16)),
                (0.58, p.card.alpha(0.82)),
                (1., p.card.alpha(0.82)),
            ],
        );
    }
    let chip = col()
        .size(32., 32.)
        .radius(16.)
        .center()
        .fill(if n == 3 {
            tone.alpha(0.10)
        } else {
            p.card.alpha(0.70)
        })
        .child(rune::icon(glyph, 16.).color(tone));
    let chip = if n == 3 {
        chip.border(1., tone.alpha(0.4))
    } else {
        chip
    };
    let mut value = counts[n].to_string();
    for pos in (1..value.len()).rev().skip(2).step_by(3) {
        value.insert(pos, ',');
    }
    let size = if width >= 250. {
        36.
    } else if width >= 180. {
        28.
    } else {
        22.
    };
    tile = tile
        .child(
            row()
                .center_y()
                .gap(6.)
                .child(
                    caption(title.to_uppercase())
                        .font(LABEL.tracking(0.3))
                        .color(p.muted_foreground)
                        .w((width - 2. * pad - 40.).max(46.))
                        .wrap(),
                )
                .child(chip),
        )
        .child(
            caption(value)
                .font(
                    TextStyle::new(size, 600.)
                        .lh(size * 1.25)
                        .tracking(-0.025 * size)
                        .family(rune::Family::Named("Geist Mono")),
                )
                .wrap(),
        );
    if n == 1 {
        let share = if counts[0] == 0 {
            "No SKUs yet".to_owned()
        } else {
            format!(
                "{}% of SKUs in stock",
                (counts[1] * 100 + counts[0] / 2) / counts[0]
            )
        };
        let hint = caption(share).font(SMALL).color(p.muted_foreground);
        tile = tile.child(if width >= 272. && counts[n] < 10000 {
            hint.absolute(width - 138., 90.)
        } else {
            hint.wrap()
        });
    }
    tile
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
        let mut row = rune::row().gap(16.).w_full();
        let width = (width - 16. * (cols - 1) as f32) / cols as f32;
        for n in start..start + cols {
            row = row.child(metric(p, n, labels[n], counts, group, width));
        }
        el = el.child(row);
    }
    if counts[4] > 0 {
        el = el.child(
            button(
                p,
                "negative",
                &format!("Negative stock · {}", counts[4]),
                |s, _| set_group(s, Some(4)),
            )
            .w(width.min(224.))
            .radius(20.)
            .border(1., p.stock_out.alpha(0.5))
            .fill(p.metric_danger_bg),
        );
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
    let left = if paired {
        (width - 24.) * 5. / 9.
    } else {
        width
    };
    let right = if paired { width - 24. - left } else { width };
    let needs = attention(
        glass::card(
            col()
                .w(left)
                .gap(8.)
                .padding(if left >= 400. { 24. } else { 16. }),
            p,
        ),
        p,
        &board,
        group,
        id,
        s.shell.stock_page,
        left,
    );
    let mut activity = panel(p, right, "Recent Activity")
        .key("stock-movements")
        .gap(3.);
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
        let arrow = if delta < 0 {
            &icons::OUTGOING
        } else {
            &icons::INCOMING
        };
        let detail = if reason.starts_with("Sale ") {
            "Sale".to_owned()
        } else {
            reason.clone()
        };
        activity = activity.child(
            control(p, &format!("activity-{n}"), &label, move |s, tx| {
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
            })
            .w_full()
            .radius(16.)
            .py(10.)
            .px(10.)
            .hover(p.muted)
            .child(
                row()
                    .gap(12.)
                    .center_y()
                    .child(
                        col()
                            .size(32., 32.)
                            .radius(16.)
                            .center()
                            .fill(tone.alpha(0.10))
                            .child(rune::icon(arrow, 16.).color(tone)),
                    )
                    .child(
                        col()
                            .w((right - 198.).max(60.))
                            .gap(2.)
                            .child(caption(name).font(LABEL).wrap())
                            .child(caption(detail).font(SMALL).color(p.muted_foreground).wrap()),
                    )
                    .child(
                        caption(format!("{delta:+}"))
                            .font(TextStyle::new(12., 600.).lh(16.).mono())
                            .color(tone)
                            .w(68.)
                            .align(rune::Align::End)
                            .wrap(),
                    ),
            ),
        );
    }
    activity = activity
        .child(col().h(1.).w_full().fill(p.border.alpha(0.5)))
        .child(
            caption("Latest stock movements")
                .font(SMALL)
                .color(p.muted_foreground),
        );
    if session
        .shortcut(id, crate::store::Operation::Billing)
        .is_ok()
    {
        activity = activity.child(
            control(p, "activity-daybook", "View Daybook", |s, tx| {
                s.navigate("/app/daybook", tx);
            })
            .py(6.)
            .child(caption("View Daybook →").font(LABEL).color(p.primary)),
        );
    }
    el = if paired {
        el.child(row().gap(24.).child(needs).child(activity))
    } else {
        el.child(needs).child(activity)
    };
    let mut presets = session.item_presets(id).unwrap_or_default();
    presets.insert(0, (String::new(), "New item".into()));
    el = el.child(caption("Quick add").font(TextStyle::new(14., 600.).lh(20.)));
    let chips = ((width / 142.) as usize).clamp(1, 5);
    let limit = if s.shell.all_presets {
        presets.len()
    } else {
        chips.min(presets.len())
    };
    for group in presets[..limit].chunks(chips) {
        let mut strip = row().gap(8.);
        for (key, label) in group {
            let key = key.clone();
            let opener = if key.is_empty() {
                "quick-add".into()
            } else {
                format!("preset-{key}")
            };
            let primary = key.is_empty();
            let chip = control(p, &opener.clone(), label, move |s, tx| {
                let mut form = Form::new(&Item::default());
                if !key.is_empty()
                    && let Page::Open(session, ..) = &s.page
                    && !form.select(session, id, &key)
                {
                    return s.feedback("Preset is unavailable.", tx);
                }
                s.shell.inventory.opener = opener.clone();
                s.shell.inventory.form = Some(form);
                tx.focus_when_shown("record-0", true);
            })
            .w((width / chips as f32 - 8.)
                .min((label.chars().count() as f32 * 7. + 28.).clamp(60., 134.)))
            .min_h(36.)
            .radius(20.)
            .px(8.)
            .center()
            .border(1., p.border)
            .hover(p.muted)
            .fill(if primary {
                p.primary.alpha(0.09)
            } else {
                p.card
            })
            .child(
                caption(label.clone())
                    .font(LABEL)
                    .color(if primary { p.primary } else { p.foreground })
                    .wrap(),
            );
            strip = strip.child(chip);
        }
        el = el.child(strip);
    }
    if presets.len() > chips {
        el = el.child(
            button(
                p,
                "all-presets",
                if s.shell.all_presets {
                    "Show fewer presets"
                } else {
                    "Show all presets"
                },
                |s, _| s.shell.all_presets ^= true,
            )
            .w(width.min(192.)),
        );
    }
    el = el.child(
        col()
            .gap(3.)
            .py(10.)
            .child(caption("Suggested Orders & Restock").font(SECTION).wrap())
            .child(
                caption("Suggested reorder points based on turnover and lead times.")
                    .font(SMALL)
                    .color(p.muted_foreground)
                    .wrap(),
            ),
    );
    let cols = ((width / 330.) as usize).clamp(1, 3);
    let report = session.stock_report(id, 90).ok();
    let plans: std::collections::HashMap<_, _> = report
        .iter()
        .flatten()
        .map(|r| (r.key.as_str(), r))
        .collect();
    let suggestions: Vec<_> = board
        .stock
        .iter()
        .filter(|item| {
            item.group != 1
                && !s.shell.dismissed.contains(&item.key)
                && !plans.get(item.key.as_str()).is_some_and(|r| r.hidden)
        })
        .collect();
    let page = s
        .shell
        .restock_page
        .min(suggestions.len().saturating_sub(1) / 9);
    if suggestions.is_empty() {
        el = el.child(caption("No outstanding restock suggestions.").wrap());
    }
    if !s.shell.dismissed.is_empty() {
        el = el.child(button(
            p,
            "show-restock",
            "Restore dismissed suggestions",
            |s, _| s.shell.dismissed.clear(),
        ));
    }
    if suggestions.len() > 9 {
        let pages = suggestions.len().div_ceil(9);
        let next = format!("Suggestions · Page {} of {pages} · Next →", page + 1);
        el = el.child(
            control(p, "restock-page", &next, move |s, _| {
                s.shell.restock_page = (page + 1) % pages
            })
            .w(width.min(260.))
            .py(6.)
            .child(caption(next).font(LABEL).color(p.primary).wrap()),
        );
    }
    let start = page * 9;
    for group in suggestions[start..(start + 9).min(suggestions.len())].chunks(cols) {
        let mut strip = row().gap(16.);
        for item in group {
            let key = item.key.clone();
            let dismiss = key.clone();
            let mut qty = item.quantity;
            let mut detail = "Using the saved order quantity.".to_owned();
            let mut daily = "No forecast".to_owned();
            let mut confidence = None;
            let mut proposed = "—".to_owned();
            let mut point = "—".to_owned();
            if let Some(plan) = plans.get(item.key.as_str()) {
                let f =
                    crate::store::inventory::planning::forecast(&plan.moves, plan.lead, item.units);
                confidence = Some(f.confidence);
                daily = format!("Avg daily: {:.1}/day", f.mean);
                if let Some((threshold, units)) = f.suggested {
                    qty = units;
                    point = threshold.to_string();
                    proposed = units.to_string();
                    detail = format!(
                        "Based on turnover and a lead time of {} days.",
                        plan.lead.unwrap_or_default()
                    );
                } else {
                    detail = format!(
                        "Lead time unknown. Add a supplier lead time for a suggestion. Saved order quantity: {qty}."
                    );
                }
            }
            let reason = if item.units < 0 {
                "Negative stock"
            } else if item.units == 0 {
                "Out of stock"
            } else {
                "Low stock"
            };
            let card_width = (width + 16.) / cols as f32 - 16.;
            let tone = if item.units <= 0 {
                p.stock_out
            } else {
                p.stock_low_text
            };
            let mut stats = row()
                .padding(10.)
                .gap(6.)
                .radius(16.)
                .fill(p.muted.alpha(0.3));
            for (label, value, fraction) in [
                ("CURRENT", item.units.to_string(), 0.23),
                ("REORDER POINT", format!("{} → {point}", item.point), 0.36),
                ("SUGGESTED REORDER", proposed, 0.41),
            ] {
                stats = stats.child(
                    col()
                        .gap(3.)
                        .w((card_width - 76.) * fraction)
                        .child(
                            caption(label)
                                .font(TextStyle::new(11., 400.).lh(16.).tracking(0.275))
                                .color(p.muted_foreground)
                                .wrap(),
                        )
                        .child(caption(value).font(TextStyle::new(14., 600.).mono()).wrap()),
                );
            }
            let mut meta = if card_width >= 360. {
                row().center_y()
            } else {
                col()
            };
            meta = meta
                .gap(8.)
                .child(caption(item.sku.clone()).font(SMALL.mono()).w(100.).wrap())
                .child(
                    caption(reason)
                        .font(SMALL)
                        .color(tone)
                        .px(6.)
                        .py(2.)
                        .border(1., tone.alpha(0.28))
                        .fill(tone.alpha(0.07))
                        .radius(10.),
                );
            if let Some(level) = confidence {
                meta = meta.child(
                    caption(level)
                        .font(SMALL.mono())
                        .color(p.muted_foreground)
                        .fill(p.muted)
                        .radius(12.)
                        .px(8.)
                        .py(2.),
                );
            }
            let mut footer = if card_width >= 360. {
                row().center_y()
            } else {
                col()
            };
            footer = footer
                .gap(8.)
                .child(
                    caption(daily)
                        .font(SMALL)
                        .color(p.muted_foreground)
                        .w((card_width - 258.).max(92.))
                        .wrap(),
                )
                .child(
                    glass::primary(
                        button(p, &format!("restock-{key}"), "Restock", move |s, tx| {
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
                        })
                        .label(format!("Restock {}", item.name))
                        .w(94.)
                        .px(8.),
                        p,
                    )
                    .radius(12.),
                )
                .child(
                    button(
                        p,
                        &format!("dismiss-{dismiss}"),
                        "×  Dismiss",
                        move |s, tx| {
                            s.shell.dismissed.insert(dismiss.clone());
                            tx.focus_when_shown("show-restock", true);
                        },
                    )
                    .label(format!("Dismiss {}", item.name))
                    .w(96.)
                    .px(6.)
                    .radius(12.),
                );
            let card = glass::card(col().w(card_width).padding(20.).gap(10.), p)
                .child(
                    caption(item.name.clone())
                        .font(TextStyle::new(14., 600.).lh(20.).tracking(-0.35))
                        .wrap(),
                )
                .child(meta)
                .child(stats)
                .child(col().h(1.).w_full().fill(p.border.alpha(0.6)))
                .child(caption(detail).font(SMALL).color(p.muted_foreground).wrap())
                .child(col().h(1.).w_full().fill(p.border.alpha(0.4)))
                .child(footer);
            strip = strip.child(card);
        }
        el = el.child(strip);
    }
    if let Some(rows) = report {
        for item in rows
            .into_iter()
            .filter(|r| !r.archived && r.kind == "Tracked")
        {
            let alerts = item.recent_alerts();
            if !alerts.is_empty() {
                el = el.child(
                    caption(format!(
                        "Last 30 days · {} · {}",
                        item.name,
                        alerts.join(", ")
                    ))
                    .wrap(),
                );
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
    width: f32,
) -> El {
    let counts = board.counts();
    let alerts = counts[2] + counts[3] + counts[4];
    let mut heading = if width > 470. {
        row().center_y()
    } else {
        col()
    };
    heading = heading
        .gap(10.)
        .child(caption("Needs Attention").font(SECTION))
        .child(
            caption(format!("{alerts} alerts"))
                .font(LABEL)
                .color(p.stock_low_text)
                .fill(p.metric_warning_bg)
                .border(1., p.border)
                .radius(12.)
                .px(10.)
                .py(2.),
        );
    let mut orders = col().gap(6.);
    for o in board.overdue.iter().take(2) {
        let number = o.number.clone();
        orders = orders.child(button(
            p,
            &format!("late-{number}"),
            &format!("Overdue · {number} · {} · {}", o.party, o.due),
            move |s, tx| s.dashboard_order(&number, tx),
        ));
    }
    if board.overdue.len() > 2 {
        orders = orders.child(button(
            p,
            "overdue-list",
            &format!("View orders · {} overdue", board.overdue.len()),
            |s, tx| {
                s.navigate("/app/purchase-orders", tx);
            },
        ));
    }
    let matches: Vec<_> = if let Some(n) = group {
        board
            .stock
            .iter()
            .filter(|v| n == 0 || n == v.group)
            .collect()
    } else {
        // Keep every shortage severity visible even for a large catalogue.
        [4, 3, 2]
            .into_iter()
            .flat_map(|n| {
                board
                    .stock
                    .iter()
                    .filter(move |v| v.group == n)
                    .take(if n == 4 { 1 } else { 2 })
            })
            .collect()
    };
    if group.is_none() && board.stock.iter().filter(|v| v.group != 1).count() > matches.len() {
        let link = control(p, "more-stock", "View all stock", |s, _| {
            set_group(s, Some(0))
        })
        .py(4.)
        .child(caption("View all stock →").font(LABEL).color(p.primary));
        heading = heading.child(if width >= 480. {
            link.absolute(width - 154., 0.)
        } else {
            link
        });
    }
    el = el.child(heading);
    let page = page.min(matches.len().saturating_sub(1) / 5);
    let mut last = 0;
    for item in matches.iter().skip(page * 5).take(5) {
        if last != item.group {
            last = item.group;
            let title = [
                "",
                "In stock",
                "Low stock",
                "Out of stock",
                "Negative stock",
            ][last];
            let tone = if last == 1 {
                p.primary
            } else if last == 2 {
                p.stock_low_text
            } else {
                p.stock_out
            };
            el = el.child(
                caption(format!("{} ({})", title.to_uppercase(), counts[last]))
                    .font(GROUP)
                    .color(tone)
                    .py(4.),
            );
        }
        let key = item.key.clone();
        let label = format!("{} · On hand {}", item.name, item.units);
        let tone = if last == 1 {
            p.stock_healthy
        } else if last == 2 {
            p.stock_low
        } else {
            p.stock_out
        };
        let mut line = if width >= 400. {
            row().center_y()
        } else {
            col()
        };
        line = line
            .gap(10.)
            .child(col().size(6., 6.).radius(3.).fill(tone))
            .child(
                col()
                    .gap(2.)
                    .w(if width >= 400. {
                        width - 214.
                    } else {
                        width - 72.
                    })
                    .child(caption(item.name.clone()).font(LABEL).wrap())
                    .child(
                        caption(item.sku.clone())
                            .font(SMALL.mono())
                            .color(p.muted_foreground)
                            .wrap(),
                    ),
            )
            .child(
                caption(if last == 2 {
                    format!("{} left · reorder at {}", item.units, item.point)
                } else {
                    format!("{} in stock", item.units)
                })
                .font(SMALL.mono())
                .color(if last == 2 { p.stock_low_text } else { tone })
                .w(112.)
                .align(rune::Align::End)
                .wrap(),
            );
        el = el.child(
            control(p, &format!("stock-{key}"), &label, move |s, tx| {
                s.dashboard_item(id, &key, tx)
            })
            .w_full()
            .padding(11.)
            .radius(12.)
            .border(1., p.border.alpha(0.6))
            .fill(p.card.alpha(0.5))
            .hover(p.muted)
            .child(line),
        );
    }
    if !board.overdue.is_empty() {
        el = el
            .child(
                caption("PURCHASE ORDERS")
                    .font(GROUP)
                    .color(p.muted_foreground),
            )
            .child(orders);
    }
    el = el.child(
        caption(format!("Default reorder point {}", board.point))
            .font(SMALL)
            .color(p.muted_foreground),
    );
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
