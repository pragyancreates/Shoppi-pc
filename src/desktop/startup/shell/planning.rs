use super::workspace_action as button;
use super::*;
use crate::desktop::startup::output;
use crate::store::inventory::planning::{Action, Change, Inbox, forecast, stock_csv, supplier_csv};

pub(super) struct State {
    pub open: bool,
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
pub(super) fn inbox(mut el: El, p: &theme::Palette, id: u64, inbox: Option<Inbox>) -> El {
    let Some(inbox) = inbox else {
        return el.child(caption("Notifications unavailable."));
    };
    let action = |key: &str, label: &str, a: Action| {
        button(p, key, label, move |s, tx| {
            if let Page::Open(session, ..) = &s.page
                && session.alert(id, a.clone()).is_err()
            {
                s.feedback("Cannot update alerts.", tx)
            }
        })
    };
    el = el
        .child(caption("Notifications").font(theme::TITLE))
        .child(action("read-all", "Mark all read", Action::ReadAll));
    for (bit, label) in [
        (1, "Low Stock Alerts"),
        (2, "Zero Stock Alerts"),
        (4, "PO Reminders"),
        (8, "PO Overdue"),
    ] {
        el = el.child(action(
            &format!("pref-{bit}"),
            &format!(
                "{label} · {}",
                if inbox.muted & bit == 0 { "On" } else { "Off" }
            ),
            Action::Toggle(bit),
        ));
    }
    if inbox.orders_unavailable {
        el = el.child(caption("Order alerts unavailable. Showing stock alerts only.").wrap());
    } else if inbox.events.is_empty() {
        el = el.child(caption("No local notifications."))
    }
    for e in inbox.events {
        el = el.child(caption(e.label).wrap());
        if !e.read {
            el = el.child(action(
                &format!("read-{}", e.id),
                "Mark read",
                Action::Read(e.id.clone()),
            ))
        }
        el = el.child(action(
            &format!("dismiss-{}", e.id),
            "Dismiss",
            Action::Dismiss(e.id),
        ));
    }
    el.child(button(p, "close-alerts", "Close notifications", |s, tx| {
        s.shell.planning.open = false;
        tx.focus_when_shown("notifications", true)
    }))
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
    let mut bytes = None;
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
                "All deliveries · ₹{:.2} · independent of stock filters",
                rows.iter().map(|r| r.amount).sum::<i128>() as f64 / 100.
            ))
            .wrap(),
        );
        bytes = supplier_csv(&rows).ok();
        for r in rows {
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

            for d in r.deliveries {
                for l in d.lines {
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
                    "SKUs {} · {} below reorder · ₹{:.2} · {} days",
                    rows.len(),
                    rows.iter().filter(|r| r.units < r.point).count(),
                    rows.iter().map(|r| r.value()).sum::<i128>() as f64 / 100.,
                    state.days
                ))
                .wrap(),
            );
            bytes = stock_csv(&rows).ok();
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
        for r in rows {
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

                for m in r.moves {
                    el = el
                        .child(caption(format!("{} · {:+} · {}", m.day, m.units, m.reason)).wrap());
                }
            }
        }
    }
    if insights {
        return el;
    }

    el.child(caption("Export all rows · new local .csv path")).child(inventory::inventory_field(p,&state.path,"New absolute CSV path".into()).key("report-path").on_edit(|s:&mut Startup|&mut s.shell.planning.path))
      .child(button(p,"report-save","Export all matches to CSV",move|s,tx|{
          let path=std::path::Path::new(s.shell.planning.path.text.trim());
          let ok=matches!(&s.page,Page::Open(session,..) if session.shortcut(id,Settings).is_ok()) && path.extension().is_some_and(|v|v=="csv") && bytes.as_ref().is_some_and(|b|output::save_bytes(path,b).is_ok());
          s.feedback(if ok{"Report saved."}else{"Enter a new local CSV path."},tx)
      }))
}
