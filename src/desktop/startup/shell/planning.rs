use super::workspace_action as button;
use super::*;
use crate::desktop::startup::output;
use crate::store::inventory::planning::{Action, Change, Inbox, forecast, stock_csv, supplier_csv};

#[derive(Hash)]
pub(super) struct State {
    pub open: bool,
    pub tab: usize,
    draft: Option<i64>,
    error: bool,
    days: i64,
    suppliers: bool,
    category: String,
    vendor: String,
    path: TextEdit,
    lead: TextEdit,
    hidden: bool,
    urgent: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            tab: 0,
            draft: None,
            error: false,
            days: 30,
            suppliers: false,
            category: String::new(),
            vendor: String::new(),
            path: TextEdit::new(""),
            lead: TextEdit::new(""),
            hidden: false,
            urgent: false,
        }
    }
}
pub(super) fn close(s: &mut Startup, tx: &mut Tx) {
    let state = &mut s.shell.planning;
    state.open = false;
    s.shell.departing_alert = None;
    s.shell.alert_row = None;
    state.draft = None;
    state.error = false;
    tx.focus_when_shown("notifications", true);
}

pub(super) fn inbox(
    s: &Startup,
    p: &theme::Palette,
    id: u64,
    data: Option<std::sync::Arc<Inbox>>,
    width: f32,
    height: f32,
) -> El {
    use rune::TextStyle;
    let state = &s.shell.planning;
    let dismiss = control(p, "close-alerts", "Close notifications", close)
        .size(24., 24.)
        .center()
        .radius(12.)
        .focus_ring(1., 0., p.ring)
        .hover(p.muted)
        .child(icon(&icons::CROSS, 16.).color(p.muted_foreground));
    let layer = col().absolute(0., 0.).size(width, height);
    let small = TextStyle::new(12., 400.).lh(16.);
    let title = TextStyle::new(16., 600.).lh(24.);
    if let Some(mask) = state.draft {
        let w = (width - 24.).min(448.);
        let inner = w - 50.;
        let mut modal = col()
            .role("dialog")
            .label("Notification Preferences")
            .w(w)
            .padding(24.)
            .fill(p.background)
            .radius(12.)
            .border(1., p.border)
            .shadow(6., 18., Color::default().alpha(0.15))
            .child(dismiss.absolute(w - 38., 12.))
            .child(
                row()
                    .center_y()
                    .gap(8.)
                    .h(24.)
                    .child(icon(&icons::SLIDERS, 16.))
                    .child(caption("Notification Preferences").font(title)),
            )
            .child(col().h(16.));
        let mut rows = col().gap(12.);
        for (bit, name, description) in [
            (
                1,
                "Low Stock Alerts",
                "When an item drops below its reorder point",
            ),
            (2, "Zero Stock Alerts", "When an item reaches zero stock"),
            (
                4,
                "PO Reminders",
                "When a PO delivery date is within 3 days",
            ),
            (
                8,
                "PO Overdue",
                "When a PO passes its expected delivery date",
            ),
        ] {
            let on = mask & bit == 0;
            rows = rows.child(
                control(
                    p,
                    &format!("pref-{bit}"),
                    &format!("{name} · {}", if on { "On" } else { "Off" }),
                    move |s, tx| {
                        s.flip(&format!("pref-{bit}"), on, tx);
                        if let Some(value) = &mut s.shell.planning.draft {
                            *value ^= bit;
                        }
                    },
                )
                .role("switch").checked(on)
                .radius(12.)
                .border(1., p.border)
                .padding(13.)
                .w(inner)
                .min_h(66.)
                .center_y()
                .child(
                    row()
                        .center_y()
                        .gap(16.)
                        .child(
                            col()
                                .w(inner - 80.)
                                .child(caption(name).font(TextStyle::new(14., 500.).lh(22.)))
                                .child(
                                    caption(description)
                                        .font(small)
                                        .color(p.muted_foreground)
                                        .wrap(),
                                ),
                        )
                        .child(thumb(p, on, s.thumb(&format!("pref-{bit}"), on))),
                ),
            );
        }
        modal = modal.child(rows).child(col().h(24.));
        if state.error {
            modal = modal.child(caption("Cannot save preferences.").role("status"));
        }
        modal = modal.child(
            glass::primary(
                control(p, "save-alerts", "Save Preferences", move |s, tx| {
                    if let Page::Open(session, ..) = &s.page
                        && session.alert(id, Action::Preferences(mask)).is_ok()
                    {
                        s.shell.alert_counts.set(None);
                        close(s, tx);
                        s.feedback("Notification preferences saved.", tx);
                    } else {
                        s.shell.planning.error = true;
                    }
                }),
                p,
            )
            .size(inner, 36.)
            .radius(12.)
            .center()
            .child(
                caption("Save Preferences")
                    .font(TextStyle::new(14., 600.))
                    .color(p.primary_foreground),
            ),
        );
        if height < 490. || w < 390. {
            modal = modal
                .h((height - 24.).min(540.))
                .scroll(ScrollSpec::default());
        }
        return layer
            .center()
            .fill(Color::default().alpha(0.3))
            .child(modal);
    }
    let w = width.min(384.);
    let inner = w - 49.;
    let sheet = col()
        .role("dialog")
        .label("Notifications")
        .absolute(width - w, 0.)
        .size(w, height)
        .fill(p.background)
        .padding(24.)
        .child(dismiss.absolute(w - 36., 12.));
    let layer = layer.fill(Color::default().alpha(0.8)).child(
        col()
            .absolute(0., 0.)
            .size(width - w, height)
            .on_press(close),
    );
    let Some(inbox) = data else {
        return layer.child(sheet.child(caption("Notifications unavailable.")));
    };
    let unread = inbox.unread;
    let action = |key: &str, label: &str, a: Action, index: usize, departing: Option<(bool, String)>| {
        control(p, key, label, move |s, tx| {
            if let Page::Open(session, ..) = &s.page {
                s.shell.planning.error = session.alert(id, a.clone()).is_err();
                if !s.shell.planning.error {
                    let after = session.display_inbox(id, false).ok().map(|i| i.unread);
                    s.shell.alert_row = Some(index);
                    if matches!(a, Action::Dismiss(_)) {
                        s.shell.departing_alert = departing.clone();
                    }
                    s.effect(Effect::Alert {
                        dismissed: matches!(a, Action::Dismiss(_)),
                        last: unread > 0 && after == Some(0),
                        read: matches!(a, Action::Read(_)) && after.is_some_and(|n| n < unread),
                    }, tx);
                }
                tx.focus_when_shown(format!("alert-tab-{}", s.shell.planning.tab), true);
            }
        })
    };
    let mut header = row().px(16.).h(56.).center_y().child(
        caption("Notifications")
            .font(title)
            .w(inner - if unread > 0 { 214. } else { 64. }),
    );
    if unread > 0 {
        header = header
            .child(
                caption(unread.to_string())
                    .font(small.mono())
                    .w(48.)
                    .radius(10.)
                    .fill(p.destructive)
                    .color(p.primary_foreground),
            )
            .child(
                action("read-all", "Mark all read", Action::ReadAll, usize::MAX, None)
                    .size(102., 32.)
                    .center()
                    .hover(p.muted)
                    .child(caption("Mark all read").font(small)),
            );
    }
    let muted = inbox.muted;
    header = header.child(
        control(
            p,
            "preferences",
            "Notification Preferences",
            move |s, tx| {
                s.shell.planning.draft = Some(muted);
                s.shell.planning.error = false;
                tx.focus_when_shown("pref-1", false);
            },
        )
        .size(32., 32.)
        .center()
        .hover(p.muted)
        .child(icon(&icons::SLIDERS, 16.)),
    );
    let mut tabs = row().w(inner - 32.).padding(4.).radius(12.).fill(p.muted);
    for (i, name) in ["All", "Unread", "Stock", "PO"].into_iter().enumerate() {
        let mut tab = control(p, &format!("alert-tab-{i}"), name, move |s, tx| {
            s.shell.alert_row = None;
            s.shell.departing_alert = None;
            s.shell.planning.tab = i;
            tx.scroll_to("alert-list", 0., 0.);
        })
        .size((inner - 40.) / 4., 24.)
        .radius(10.)
        .center();
        if state.tab == i {
            tab = tab
                .fill(p.background)
                .label(format!("{name} · selected"))
                .shadow(1., 2., Color::default().alpha(0.12));
        }
        tabs = tabs.child(
            tab.child(caption(name).font(small).color(if state.tab == i {
                p.foreground
            } else {
                p.muted_foreground
            })),
        );
    }
    // Preserve the full focus and accessibility tree, including read and
    // dismiss controls outside the viewport. Only build it when inputs change.
    let dismissing = s.progress("dismiss");
    let reading = s.progress("read");
    let version = (s.shell.alert_row, dismissing.map(f32::to_bits), reading.map(f32::to_bits), id, inner.to_bits(), height.to_bits(), state.tab, state.error,
        inbox.orders_unavailable, &inbox.events, std::ptr::from_ref(p));
    let list = rune::memo("notification-rows", version, || {
        let mut list = col()
            .key("alert-list")
            .w(inner)
            .h((height - 170.).max(80.))
            .scroll(ScrollSpec::default());
        if state.error {
            list = list.child(caption("Cannot update alerts.").role("status"));
        }
        if inbox.orders_unavailable {
            list = list.child(caption("Order alerts unavailable. Showing stock alerts only.").wrap());
        }
        let mut empty = true;
        let mut index = 0;
        let ghost = |t: f32| {
            let Some((stock, label)) = &s.shell.departing_alert else { return col() };
            col().h(48. * (1. - t)).w(inner - 12.).clip_rounded(0.).inert()
                .child(row().absolute(8. * t, 0.).w(inner - 12.).padding(12.).gap(10.)
                    .center_y().opacity(1. - t)
                    .child(icon(if *stock { &icons::BOX } else { &icons::CART }, 16.))
                    .child(caption(label.clone()).font(TextStyle::new(14., 500.)).w(inner - 96.).wrap())
                    .child(icon(&icons::CROSS, 14.)))
        };
        for e in &inbox.events {
            let stock = e.id.starts_with("1-") || e.id.starts_with("2-");
            if match state.tab {
                1 => e.read,
                2 => !stock,
                3 => stock,
                _ => false,
            } {
                continue;
            }
            empty = false;
            let selected = s.shell.alert_row == Some(index);
            if selected && let Some(t) = dismissing { list = list.child(ghost(t)); }
            let dot = if !e.read { 6. } else if selected { 6. * (1. - reading.unwrap_or(1.)) } else { 0. };
            let label = caption(e.label.clone())
                .font(TextStyle::new(14., 500.))
                .w(inner - 96.)
                .wrap();
            let content = if e.read {
                label
            } else {
                action(
                    &format!("read-{}", e.id),
                    &format!("Mark read · {}", e.label),
                    Action::Read(e.id.clone()), index, None,
                )
                .child(label)
            };
            list = list.child(
                row()
                    .center_y()
                    .w(inner - 12.)
                    .gap(10.)
                    .padding(12.)
                    .fill(if e.read {
                        p.background
                    } else {
                        p.primary.alpha(0.05)
                    })
                    .child(
                        icon(if stock { &icons::BOX } else { &icons::CART }, 16.).color(if e.read {
                            p.muted_foreground
                        } else {
                            p.primary
                        }),
                    )
                    .child(content)
                    .child(col().absolute(26. - dot / 2., 10. - dot / 2.)
                        .size(dot, dot).radius(dot / 2.).fill(p.primary).inert())
                    .child(
                        action(
                            &format!("alert-dismiss-{}", e.id),
                            "Dismiss",
                            Action::Dismiss(e.id.clone()), index, Some((stock, e.label.clone())),
                        )
                        .size(24., 24.)
                        .center()
                        .hover(p.muted)
                        .child(icon(&icons::CROSS, 14.)),
                    ),
            );
            index += 1;
        }
        if s.shell.alert_row == Some(index) && let Some(t) = dismissing { list = list.child(ghost(t)); }
        if empty {
            list = list.child(
                col()
                    .w(inner)
                    .h(220.)
                    .center()
                    .gap(8.)
                    .child(icon(&icons::BELL, 32.).color(p.muted_foreground))
                    .child(
                        caption("No notifications")
                            .color(p.muted_foreground)
                            .font(TextStyle::new(14., 400.).lh(20.)),
                    ),
            );
        }
        list
    });
    let divider = || col().size(inner, 1.).fill(p.border);
    layer.child(
        sheet
            .child(header)
            .child(divider())
            .child(col().h(24.))
            .child(row().px(16.).child(tabs))
            .child(col().h(8.))
            .child(divider())
            .child(list),
    )
}

pub(in crate::desktop::startup) fn toggle(p: &theme::Palette, on: bool) -> El {
    thumb(p, on, (if on { 1. } else { 0. }, 1.))
}

pub(in crate::desktop::startup) fn thumb(p: &theme::Palette, on: bool, (x, scale): (f32, f32)) -> El {
    col()
        .size(36., 20.)
        .radius(10.)
        .fill(if on { p.primary } else { p.border })
        .child(
            col()
                .absolute(2. + 16. * x + 8. * (1. - scale), 2.)
                .size(16. * scale, 16.)
                .radius(8.)
                .fill(p.background)
                .shadow(1., 3., Color::default().alpha(0.14)),
        )
}

fn chart(p: &theme::Palette, label: String, value: i128, max: i128) -> El {
    col().gap(4.).child(caption(label).wrap()).child(
        row()
            .h(5.)
            .w((240. * value.max(0) as f32 / max.max(1) as f32).max(1.))
            .fill(p.foreground),
    )
}
pub(super) fn controls(mut el: El, s: &Startup, p: &theme::Palette, insights: bool) -> El {
    let state = &s.shell.planning;
    if !insights {
        el = el
            .child(button(
                p,
                "switch-report",
                if state.suppliers {
                    "Show stock"
                } else {
                    "Show suppliers"
                },
                |s, _| s.shell.planning.suppliers ^= true,
            ))
            .child(button(p, "insights", "Local reorder insights", |s, tx| {
                s.navigate("/app/ai-insights", tx);
            }));
    }
    if !insights && !state.suppliers {
            let mut ranges = row().gap(6.);
            for n in [30, 90, 365] {
                ranges = ranges.child(
                    button(
                        p,
                        &format!("range-{n}"),
                        &format!("{n} days"),
                        move |s, tx| {
                            if s.shell.planning.days != n {
                                s.shell.plot.previous = s.shell.plot.positions(1. - (1. - s.progress("period").unwrap_or(1.)).powi(3));
                                s.shell.plot.hover = None;
                                s.shell.plot.focus = None;
                                s.shell.planning.days = n;
                                s.effect("period", tx);
                            }
                        },
                    )
                    .w(90.)
                    .fill(if n == state.days { p.muted } else { p.card }),
                )
            }
            el = el.child(ranges);
        }
    el
}

pub(super) fn view(
    mut el: El,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    state: &State,
    insights: bool,
    plot: &Plot,
    width: f32,
) -> El {
    plot.days.borrow_mut().clear();
    // Keep exactly the rows reviewed on screen. Encoding is an export action,
    // never part of layout, scrolling or editing the destination.
    use crate::store::inventory::planning::{Row, Spend};
    enum Report {
        Stock(Vec<Row>),
        Suppliers(Vec<Spend>),
    }
    let report;
    if state.suppliers && !insights {
        let Ok(rows) = session.spend(id) else {
            return el.child(caption("Spending unavailable."));
        };
        let max = rows.iter().map(|r| r.amount).max().unwrap_or_default();
        el = el.child(
            caption(format!(
                "All deliveries · ₹{:.2} · independent of stock filters",
                rows.iter().map(|r| r.amount).sum::<i128>() as f64 / 100.
            ))
            .wrap(),
        );
        for r in &rows {
            let percent = |n: Option<usize>| n.map_or("unknown".to_owned(), |v| format!("{v}%"));
            el = el.child(chart(
                p,
                format!(
                    "{} · ₹{:.2} · {} received · on time {} · fulfilled {} · lead {} days",
                    r.name,
                    r.amount as f64 / 100.,
                    r.complete,
                    percent(r.on_time()),
                    percent(r.accuracy()),
                    r.lead().map_or("unknown".into(), |v| v.to_string())
                ),
                r.amount,
                max,
            ));

            for d in &r.deliveries {
                for l in &d.lines {
                    el = el.child(
                        caption(format!(
                            "{} · {} · {} × ₹{:.2}",
                            d.day,
                            l.name,
                            l.qty,
                            l.cost as f64 / 100.
                        ))
                        .wrap(),
                    );
                }
            }
        }
        report = Report::Suppliers(rows);
    } else {
        let Ok(mut rows) = session.stock_report(id, if insights { 90 } else { state.days }) else {
            return el.child(caption("Stock report unavailable."));
        };
        if insights {
            el = el
                .child(caption("90-day consumption · enter supplier lead time in days").wrap())
                .child(
                    inventory::inventory_field(p, &state.lead, "Lead time in days".into())
                        .key("lead")
                        .on_edit(|s: &mut Startup| &mut s.shell.planning.lead),
                )
                .child(button(
                    p,
                    "urgent",
                    if state.urgent {
                        "All urgency levels"
                    } else {
                        "Urgent only"
                    },
                    |s, _| s.shell.planning.urgent ^= true,
                ))
                .child(button(
                    p,
                    "hidden",
                    if state.hidden {
                        "Show active"
                    } else {
                        "Show dismissed"
                    },
                    |s, _| s.shell.planning.hidden ^= true,
                ));
            rows.retain(|r| !r.archived && r.kind == "Tracked" && r.hidden == state.hidden);
            rows.sort_by_key(|r| {
                forecast(&r.moves, r.lead, r.units, r.safety)
                    .remaining
                    .unwrap_or(i64::MAX)
            });
        }
        for category in [true, false] {
            let options: std::collections::BTreeSet<_> = rows
                .iter()
                .map(|r| {
                    if category {
                        (&r.category, &r.category)
                    } else {
                        (&r.vendor, &r.supplier)
                    }
                })
                .filter(|(key, _)| !key.is_empty())
                .collect();
            for (i, (key, label)) in options.into_iter().enumerate() {
                let value = key.clone();
                let active = if category {
                    state.category == value
                } else {
                    state.vendor == value
                };
                let prefix = if category { "Category" } else { "Supplier" };
                el = el.child(
                    button(
                        p,
                        &format!("filter-{category}-{i}"),
                        &format!(
                            "{prefix} · {label}{}",
                            if active { " · selected" } else { "" }
                        ),
                        move |s, _| {
                            let st = &mut s.shell.planning;
                            if category {
                                st.category = value.clone()
                            } else {
                                st.vendor = value.clone()
                            }
                        },
                    )
                    .fill(if active { p.muted } else { p.card }),
                );
            }
        }
        if !state.category.is_empty() || !state.vendor.is_empty() {
            el = el.child(button(p, "reset-report", "Clear filters", |s, _| {
                s.shell.planning.category.clear();
                s.shell.planning.vendor.clear()
            }));
        }
        rows.retain(|r| {
            (state.category.is_empty() || r.category == state.category)
                && (state.vendor.is_empty() || r.vendor == state.vendor)
        });
        let max = rows.iter().map(|r| r.value()).max().unwrap_or_default();
        if !insights {
            el = el.child(
                caption(format!(
                    "SKUs {} · {} below reorder · ₹{:.2} · {} days",
                    rows.len(),
                    rows.iter().filter(|r| r.units < r.point).count(),
                    rows.iter().map(|r| r.value()).sum::<i128>() as f64 / 100.,
                    state.days
                ))
                .wrap(),
            );
            let mut trend = std::collections::BTreeMap::new();
            for m in rows.iter().flat_map(|r| &r.moves) {
                let pair = trend
                    .entry(m.day.get(..10).unwrap_or(&m.day))
                    .or_insert([0i128; 2]);
                pair[usize::from(m.units < 0)] += i128::from(m.units).abs();
            }
            if !trend.is_empty() {
                *plot.days.borrow_mut() = trend.into_iter()
                    .map(|(day, units)| (day.to_owned(), units)).collect();
            }
            el = el.child(caption("Stock value and turnover").font(theme::TITLE));
        }
        for r in &rows {
            if insights {
                let f = forecast(&r.moves, r.lead, r.units, r.safety);
                let urgent = f.remaining.zip(r.lead).is_some_and(|(d, l)| d <= l);
                if state.urgent && !urgent {
                    continue;
                }
                let show = |n: Option<i64>| n.map_or("unknown".into(), |v| v.to_string());
                let alerts = if f.alerts.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", f.alerts.join(", "))
                };
                let remaining = f
                    .remaining
                    .map_or("Stockout date unknown".to_owned(), |days| {
                        format!("{days} days to stockout")
                    });
                el=el.child(caption(format!("{} · {} · {} left · {remaining} · {} confidence · {:.2}/day ± {:.2}{alerts}",
                    r.name,if urgent{"Urgent"}else{"Forecast"},r.units,f.confidence,f.mean,f.deviation)).wrap());
                let change = |action: Change, label: &str, slug: &str| {
                    let key = r.key.clone();
                    let point = r.point;
                    let suggestion = f.suggested.map(|(point, _)| point);
                    button(p, &format!("{slug}-{key}"), label, move |s, tx| {
                        let mut action = action;
                        if matches!(action, Change::Lead(_)) {
                            action = Change::Lead(
                                s.shell.planning.lead.text.trim().parse().unwrap_or(-1),
                            )
                        }
                        let Page::Open(session, ..) = &s.page else { return };
                        if session.change_plan(id, &key, action).is_err() {
                            return s.feedback("Check supplier and lead time (0–365 days).", tx);
                        }
                        let previous = s.shell.plot.marker.take();
                        let path = match action {
                            Change::Apply => suggestion.map(|to| (point, to)),
                            Change::Undo => previous.as_ref()
                                .filter(|m| m.matches(&key, point, width))
                                .map(|m| (point, m.before)),
                            _ => None,
                        };
                        if let Some((before, after)) = path.filter(|(a,b)| a != b) {
                            let start = previous.as_ref().filter(|m| m.matches(&key, before, width))
                                .map_or(before as f32, |m| m.position(s.progress("threshold").unwrap_or(1.)));
                            s.shell.plot.marker = Some(Marker::new(key.clone(), before, after, start, width));
                            s.effect("threshold", tx);
                        }
                    })
                };
                if !r.vendor.is_empty() {
                    el = el.child(change(
                        Change::Lead(0),
                        &format!("Set {} lead time · {}", r.supplier, show(r.supplier_lead)),
                        "set",
                    ))
                }
                el = el.child(
                    caption(format!(
                        "Effective lead · {} days ({}) · safety ×{}",
                        show(r.lead),
                        r.lead_source,
                        r.safety
                    ))
                    .wrap(),
                );
                let label = caption(format!("Reorder at {} · quantity {}", r.point, r.qty));
                el = el.child(if let Some(m) = plot.marker.as_ref().filter(|m| m.matches(&r.key, r.point, width)) {
                    row().center_y().gap(10.).child(label).child(m.track(p))
                } else { label });
                if r.applied {
                    el = el.child(change(Change::Undo, "Undo reorder change", "undo"))
                } else if let Some((point, qty)) = f.suggested {
                    el = el.child(change(
                        Change::Apply,
                        &format!("Apply point {point} · quantity {qty}"),
                        "apply",
                    ))
                }
                el = el.child(change(
                    Change::Hide(!r.hidden),
                    if r.hidden { "Restore" } else { "Dismiss" },
                    "hide",
                ));
            } else {
                el = el.child(chart(
                    p,
                    format!(
                        "{} · {} · {} units · ₹{:.2} · {:.2}× turnover",
                        r.name,
                        if r.archived { "Archived" } else { &r.kind },
                        r.units,
                        r.value() as f64 / 100.,
                        r.turnover()
                    ),
                    r.value(),
                    max,
                ));

                if !r.archived && r.kind == "Tracked" {
                    let preview = match r.suggestion {
                        Some((point, qty)) => format!(
                            "Suggested point {point} · quantity {qty} · {} days ({}) · safety ×{}",
                            r.lead.unwrap_or_default(), r.lead_source, r.safety
                        ),
                        None => "Lead time unknown · no reorder suggestion".to_owned(),
                    };
                    el = el.child(caption(preview).wrap());
                }
                let unresolved = r.moves.iter().filter(|m| m.unresolved).count();
                if unresolved > 0 {
                    el = el.child(
                        caption(format!(
                            "{unresolved} unlinked movements · check stock history"
                        ))
                        .wrap(),
                    );
                }
                for m in &r.moves {
                    el = el
                        .child(caption(format!("{} · {:+} · {}", m.day, m.units, m.reason)).wrap());
                }
            }
        }
        report = Report::Stock(rows);
    }
    if insights {
        return el;
    }

    let report = std::sync::Arc::new(report);
    el.child(caption("Export all rows · new local .csv path")).child(inventory::inventory_field(p,&state.path,"New absolute CSV path".into()).key("report-path").on_edit(|s:&mut Startup|&mut s.shell.planning.path))
      .child(button(p,"report-save","Export all matches to CSV",move|s,tx|{
          let path=std::path::Path::new(s.shell.planning.path.text.trim());
          let ok=matches!(&s.page,Page::Open(session,..) if session.shortcut(id,Settings).is_ok()) && path.extension().is_some_and(|v|v=="csv") && path.is_absolute()
              && !path.exists()
              && (match report.as_ref() {
                  Report::Stock(rows) => stock_csv(rows),
                  Report::Suppliers(rows) => supplier_csv(rows),
              }).is_ok_and(|bytes| output::save_bytes(path, &bytes).is_ok());
          s.feedback(if ok{"Report saved."}else{"Enter a new local CSV path."},tx)
      }))
}

// The report memo owns the query. Only the compact daily series is redrawn
// on visual frames. No product, account or supplier details enter the plot.
#[derive(Default)]
pub(super) struct Plot {
    marker: Option<Marker>,
    days: std::cell::RefCell<Vec<(String, [i128; 2])>>,
    previous: Vec<(String, f32)>,
    entered: bool,
    hover: Option<usize>,
    focus: Option<usize>,
    target: Option<usize>,
    from: f32,
}

// The memoized report binds only one visible marker. Its live offset can
// change without repeating the stock query or rebuilding every product row.
struct Marker {
    key: String,
    before: i64,
    after: i64,
    start: f32,
    width: f32,
    valid: std::cell::Cell<bool>,
    offset: rune::Live<[f32; 2]>,
}

#[test]
fn threshold_undo_retains_only_matching_geometry() {
    let applied = Marker::new("tea".into(), 5, 8, 5., 900.);
    assert!(applied.matches("tea", 8, 900.));
    assert!(!applied.matches("coffee", 8, 900.));
    assert!(!applied.matches("tea", 7, 900.));
    assert!(!applied.matches("tea", 8, 420.));
    let current = applied.position(0.5);
    assert!(current > 5. && current < 8.);
    let undo = Marker::new("tea".into(), 8, 5, current, 900.);
    assert_eq!(undo.position(0.), current);
    assert_eq!(undo.position(1.), 5.);
}

impl Marker {
    fn new(key: String, before: i64, after: i64, start: f32, width: f32) -> Self {
        Self { key, before, after, start, width, valid: true.into(), offset: rune::Live::new([0., 0.]) }
    }

    fn matches(&self, key: &str, point: i64, width: f32) -> bool {
        self.valid.get() && self.key == key && self.after == point && self.width == width
    }

    fn position(&self, t: f32) -> f32 {
        self.start + (self.after as f32 - self.start) * rune::Easing::EASE_OUT.eval(t)
    }

    fn track(&self, p: &theme::Palette) -> El {
        col().size(54., 10.)
            .child(col().size(48., 2.).fill(p.border).absolute(3., 4.))
            .child(col().size(6., 6.).radius(3.).fill(p.primary).absolute(0., 2.).live_offset(&self.offset))
    }
}

impl Plot {
    pub(super) fn update_marker(&self, width: f32, t: f32) {
        if let Some(m) = &self.marker {
            if width != m.width { m.valid.set(false); }
            let scale = m.before.max(m.after).max(1) as f32;
            let x = 48. * (m.position(t) / scale).clamp(0., 1.);
            m.offset.set([x, 0.]);
        }
    }

    pub(super) fn empty(&self) -> bool { self.days.borrow().is_empty() }

    fn positions(&self, t: f32) -> Vec<(String, f32)> {
        let days = self.days.borrow();
        let peak = days.iter().map(|(_, [a,b])| a + b).max().unwrap_or(1).max(1);
        days.iter().map(|(day, [a,b])| {
            let end = (a + b) as f32 / peak as f32;
            let start = self.previous.binary_search_by(|(key, _)| key.cmp(day))
                .ok().map_or(end, |i| self.previous[i].1);
            (day.clone(), start + (end - start) * t)
        }).collect()
    }

    fn radius(&self, t: f32) -> f32 {
        let end = if self.hover.or(self.focus).is_some() { 5. } else { 3. };
        self.from + (end - self.from) * t * t * (3. - 2. * t)
    }

    fn select(s: &mut Startup, index: usize, pointer: bool, active: bool, tx: &mut Tx) {
        let t = s.progress("point").unwrap_or(1.);
        let plot = &mut s.shell.plot;
        let old = plot.hover.or(plot.focus);
        let radius = plot.radius(t);
        let slot = if pointer { &mut plot.hover } else { &mut plot.focus };
        if active { *slot = Some(index); }
        else if *slot == Some(index) { *slot = None; }
        let next = plot.hover.or(plot.focus);
        if old != next {
            plot.from = radius;
            plot.target = next.or(old);
            s.effect("point", tx);
        }
    }

    pub(super) fn draw(&self, s: &Startup, p: &theme::Palette, width: f32) -> El {
        let days = self.days.borrow();
        if days.is_empty() { return col(); }
        let width = width.clamp(64., 760.);
        let t = s.progress("period").unwrap_or(1.);
        let points = self.positions(1. - (1. - t).powi(3));
        let path = |series: &[(String, f32)]| {
            let mut d = String::new();
            for (i, (_, v)) in series.iter().enumerate() {
                let x = 6. + (width - 12.) * i as f32 / (series.len() - 1).max(1) as f32;
                let y = 90. - 80. * v;
                d += &format!("{} {x} {y} ", if i == 0 { "M" } else { "L" });
            }
            let svg = format!(r#"<path d="{d}" fill="none" stroke="currentColor" stroke-width="2"/>"#);
            icon(rune::OwnedIcon::from_parts("daily", width, svg), width)
                .color(p.primary).absolute(0., 0.).inert()
        };
        let fade = t < 1. && !self.previous.is_empty()
            && !points.iter().any(|(d, _)| self.previous.binary_search_by(|(k, _)| k.cmp(d)).is_ok());
        let reveal = s.progress("plot").unwrap_or(1.);
        let mut graph = col().size(width, 100.).clip_rounded(0.)
            .child(col().absolute(0., 90.).size(width, 1.).fill(p.border))
            .on_mount(|s: &mut Startup, tx| {
                if !s.shell.plot.entered {
                    s.shell.plot.entered = true;
                    s.effect("plot", tx);
                }
            });
        if fade { graph = graph.child(path(&self.previous).opacity(1. - t)); }
        let mut series = col().absolute(0., 0.).size(width * reveal, 100.).clip_rounded(0.)
            .child(path(&points)).opacity(if fade { t } else { 1. });
        let mut labels = col().gap(4.).h((days.len() as f32 * 26.).min(112.)).scroll(ScrollSpec::default());
        let radius = self.radius(s.progress("point").unwrap_or(1.));
        for (n, (day, v)) in points.iter().enumerate() {
            let [added, removed] = days[n].1;
            let label = format!("{day} · +{added} in · −{removed} out");
            let step = (width - 12.) / (points.len() - 1).max(1) as f32;
            let x = 6. + n as f32 * step;
            let y = 90. - 80. * v;
            let r = if self.target == Some(n) { radius } else { 3. };
            series = series.child(col().absolute(x - r, y - r).size(2. * r, 2. * r)
                .radius(r).fill(p.primary).inert());
            let hit = step.min(12.);
            graph = graph.child(col().absolute(x - hit / 2., 0.).size(hit, 100.)
                .key(format!("movement-{n}")).label(label.clone()).focusable(true)
                .focus_ring(1., 0., p.ring)
                .on_hover_change(move |s: &mut Startup, on, tx| Self::select(s, n, true, on, tx))
                .on_focus_change(move |s: &mut Startup, on, tx| Self::select(s, n, false, on, tx)));
            labels = labels.child(caption(label).wrap().color(if self.hover.or(self.focus) == Some(n) {
                p.primary
            } else { p.foreground }));
        }
        let selected = self.hover.or(self.focus).and_then(|n| days.get(n));
        let mut result = col().gap(6.).child(caption("Movement by day · UTC").font(theme::TITLE))
            .child(graph.child(series.inert()));
        if let Some((day, [added, removed])) = selected {
            result = result.child(caption(format!("{day} · +{added} in · −{removed} out")).color(p.primary));
        }
        result.child(labels)
    }
}
