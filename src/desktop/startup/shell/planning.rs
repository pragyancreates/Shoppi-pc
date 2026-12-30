use super::workspace_action as button;
use super::*;
use crate::desktop::startup::output;
use crate::store::inventory::planning::{Action, Change, Inbox, forecast, stock_csv, supplier_csv};

fn rupees(paise: i128) -> String {
    let sign = if paise < 0 { "-" } else { "" };
    let magnitude = paise.unsigned_abs();
    format!("{sign}{}.{:02}", magnitude / 100, magnitude % 100)
}

#[test]
fn report_amounts_preserve_exported_paise() {
    use crate::store::inventory::planning::Spend;
    for (amount, expected) in [
        (0, "0.00"), (-1, "-0.01"), (99, "0.99"), (100, "1.00"),
        (-101, "-1.01"), (9_007_199_254_740_993, "90071992547409.93"),
        (i128::MAX, "1701411834604692317316873037158841057.27"),
        (i128::MIN, "-1701411834604692317316873037158841057.28"),
    ] {
        let mut row = Spend::default();
        row.amount = amount;
        let csv = String::from_utf8(supplier_csv(&[row]).unwrap()).unwrap();
        let exported = csv.lines().nth(1).unwrap().split(',').nth(6).unwrap();
        assert_eq!(exported, amount.to_string());
        assert_eq!(rupees(amount), expected);
    }
}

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
                    move |s, _| {
                        if let Some(value) = &mut s.shell.planning.draft {
                            *value ^= bit;
                        }
                    },
                )
                .role("switch")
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
                        .child(toggle(p, on)),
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
    let action = |key: &str, label: &str, a: Action| {
        control(p, key, label, move |s, tx| {
            if let Page::Open(session, ..) = &s.page {
                s.shell.planning.error = session.alert(id, a.clone()).is_err();
                tx.focus_when_shown(format!("alert-tab-{}", s.shell.planning.tab), true);
            }
        })
    };
    let unread = inbox.unread;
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
                action("read-all", "Mark all read", Action::ReadAll)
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
    let version = (id, inner.to_bits(), height.to_bits(), state.tab, state.error,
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
                    Action::Read(e.id.clone()),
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
                    .child(
                        action(
                            &format!("alert-dismiss-{}", e.id),
                            "Dismiss",
                            Action::Dismiss(e.id.clone()),
                        )
                        .size(24., 24.)
                        .center()
                        .hover(p.muted)
                        .child(icon(&icons::CROSS, 14.)),
                    ),
            );
        }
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
    col()
        .size(36., 20.)
        .radius(10.)
        .fill(if on { p.primary } else { p.border })
        .child(
            col()
                .absolute(if on { 18. } else { 2. }, 2.)
                .size(16., 16.)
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
pub(super) fn view(
    mut el: El,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    state: &State,
    insights: bool,
) -> El {
    // Keep exactly the rows reviewed on screen. Encoding is an export action,
    // never part of layout, scrolling or editing the destination.
    use crate::store::inventory::planning::{Row, Spend};
    enum Report {
        Stock(Vec<Row>),
        Suppliers(Vec<Spend>),
    }
    let report;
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
    if state.suppliers && !insights {
        let Ok(rows) = session.spend(id) else {
            return el.child(caption("Spending unavailable."));
        };
        let max = rows.iter().map(|r| r.amount).max().unwrap_or_default();
        el = el.child(
            caption(format!(
                "All deliveries · ₹{} · independent of stock filters",
                rupees(rows.iter().map(|r| r.amount).sum::<i128>())
            ))
            .wrap(),
        );
        for r in &rows {
            let percent = |n: Option<usize>| n.map_or("unknown".to_owned(), |v| format!("{v}%"));
            el = el.child(chart(
                p,
                format!(
                    "{} · ₹{} · {} received · on time {} · fulfilled {} · lead {} days",
                    r.name,
                    rupees(r.amount),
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
                            "{} · {} · {} × ₹{}",
                            d.day,
                            l.name,
                            l.qty,
                            rupees(i128::from(l.cost))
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
                forecast(&r.moves, r.lead, r.units)
                    .remaining
                    .unwrap_or(i64::MAX)
            });
        } else {
            let mut ranges = row().gap(6.);
            for n in [30, 90, 365] {
                ranges = ranges.child(
                    button(
                        p,
                        &format!("range-{n}"),
                        &format!("{n} days"),
                        move |s, _| s.shell.planning.days = n,
                    )
                    .w(90.)
                    .fill(if n == state.days { p.muted } else { p.card }),
                )
            }
            el = el.child(ranges);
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
                    "SKUs {} · {} below reorder · ₹{} · {} days",
                    rows.len(),
                    rows.iter().filter(|r| r.units < r.point).count(),
                    rupees(rows.iter().map(|r| r.value()).sum::<i128>()),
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
                let peak = trend.values().map(|v| v[0] + v[1]).max().unwrap_or(0);
                el = el.child(caption("Movement by day · UTC").font(theme::TITLE));
                for (day, [added, removed]) in trend {
                    el = el.child(chart(
                        p,
                        format!("{day} · +{added} in · −{removed} out"),
                        added + removed,
                        peak,
                    ));
                }
            }
            el = el.child(caption("Stock value and turnover").font(theme::TITLE));
        }
        for r in &rows {
            if insights {
                let f = forecast(&r.moves, r.lead, r.units);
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
                    button(p, &format!("{slug}-{key}"), label, move |s, tx| {
                        let mut action = action;
                        if matches!(action, Change::Lead(_)) {
                            action = Change::Lead(
                                s.shell.planning.lead.text.trim().parse().unwrap_or(-1),
                            )
                        }
                        if let Page::Open(session, ..) = &s.page
                            && session.change_plan(id, &key, action).is_err()
                        {
                            s.feedback("Check supplier and lead time (0–365 days).", tx)
                        }
                    })
                };
                if !r.vendor.is_empty() {
                    el = el.child(change(
                        Change::Lead(0),
                        &format!("Set {} lead time · {}", r.supplier, show(r.lead)),
                        "set",
                    ))
                }
                el = el.child(caption(format!(
                    "Reorder at {} · quantity {}",
                    r.point, r.qty
                )));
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
                        "{} · {} · {} units · ₹{} · {:.2}× turnover",
                        r.name,
                        if r.archived { "Archived" } else { &r.kind },
                        r.units,
                        rupees(r.value()),
                        r.turnover()
                    ),
                    r.value(),
                    max,
                ));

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
