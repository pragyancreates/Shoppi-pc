use super::*;
use crate::desktop::startup::output;
use crate::store::inventory::planning::{Action, Change, Inbox, forecast};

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
    let action = |key: &str, label: &str, a| {
        button(p, key, label, move |s, tx| {
            if let Page::Open(session, ..) = &s.page
                && session.alert(id, a).is_err()
            {
                s.feedback("Cannot update alerts.", tx)
            }
        })
    };
    el = el
        .child(caption("Notifications").font(theme::TITLE))
        .child(action("read-all", "Mark all read", Action::ReadAll));
    for (bit, label) in [(1, "Sales"), (2, "Deliveries"), (4, "Adjustments")] {
        el = el.child(action(
            &format!("pref-{bit}"),
            &format!(
                "{label} alerts · {}",
                if inbox.muted & bit == 0 { "On" } else { "Off" }
            ),
            Action::Toggle(bit),
        ));
    }
    if inbox.events.is_empty() {
        el = el.child(caption("No local notifications."))
    }
    for e in inbox.events {
        el = el.child(caption(e.label).wrap());
        if !e.read {
            el = el.child(action(
                &format!("read-{}", e.id),
                "Mark read",
                Action::Read(e.id),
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
fn cell(s: &str) -> String {
    if s.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.into()
    }
}
pub(super) fn view(
    mut el: El,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    state: &State,
    insights: bool,
) -> El {
    let mut csv = csv::WriterBuilder::new().flexible(true).from_writer(vec![]);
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
        let _ = csv.write_record([
            "Supplier",
            "Received orders",
            "On time",
            "Dated",
            "Spend paise",
        ]);
        for r in rows {
            el = el.child(chart(
                p,
                format!(
                    "{} · ₹{:.2} · {} received · on time {}/{}",
                    r.name,
                    r.amount as f64 / 100.,
                    r.complete,
                    r.punctual,
                    r.dated
                ),
                r.amount,
                max,
            ));
            let _ = csv.serialize((
                cell(&r.name),
                r.complete,
                r.punctual,
                r.dated,
                r.amount.to_string(),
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
                    let _ = csv.serialize((
                        "Delivery",
                        cell(&r.name),
                        &d.day,
                        &d.voucher,
                        cell(&l.name),
                        l.qty,
                        l.cost,
                    ));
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
            for n in [30, 90, 365] {
                el = el.child(button(
                    p,
                    &format!("range-{n}"),
                    &format!("Last {n} days"),
                    move |s, _| s.shell.planning.days = n,
                ))
            }
        }
        for category in [true, false] {
            let options: std::collections::BTreeSet<_> = rows
                .iter()
                .map(|r| if category { &r.category } else { &r.supplier })
                .filter(|x| !x.is_empty())
                .collect();
            for (i, v) in options.into_iter().enumerate() {
                let value = v.clone();
                el = el.child(button(
                    p,
                    &format!("filter-{category}-{i}"),
                    &format!(
                        "{} · {value}",
                        if category { "Category" } else { "Supplier" }
                    ),
                    move |s, _| {
                        let st = &mut s.shell.planning;
                        if category {
                            st.category = value.clone()
                        } else {
                            st.vendor = value.clone()
                        }
                    },
                ));
            }
        }
        el = el.child(button(
            p,
            "reset-report",
            &format!("Clear filters · {} {}", state.category, state.vendor),
            |s, _| {
                s.shell.planning.category.clear();
                s.shell.planning.vendor.clear()
            },
        ));
        rows.retain(|r| {
            (state.category.is_empty() || r.category == state.category)
                && (state.vendor.is_empty() || r.supplier == state.vendor)
        });
        let max = rows.iter().map(|r| r.value()).max().unwrap_or_default();
        if !insights {
            el = el.child(
                caption(format!(
                    "{} SKUs · {} below reorder · ₹{:.2} · {} days",
                    rows.len(),
                    rows.iter().filter(|r| r.units < r.point).count(),
                    rows.iter().map(|r| r.value()).sum::<i128>() as f64 / 100.,
                    state.days
                ))
                .wrap(),
            );
            let _ = csv.write_record([
                "Stock",
                "Name",
                "SKU",
                "Category",
                "Supplier",
                "Units",
                "Cost paise",
                "Value paise",
                "Archived",
                "Turnover",
                "Point",
            ]);
        }
        for r in rows {
            if insights {
                let f = forecast(&r.moves, r.lead, r.units);
                let urgent = f.remaining.zip(r.lead).is_some_and(|(d, l)| d <= l);
                if state.urgent && !urgent {
                    continue;
                }
                let show = |n: Option<i64>| n.map_or("unknown".into(), |v| v.to_string());
                el=el.child(caption(format!("{} · {} · {} left · {} days to stockout · {} confidence · {:.2}/day ± {:.2} · {}",
                    r.name,if urgent{"Urgent"}else{"Forecast"},r.units,show(f.remaining),f.confidence,f.mean,f.deviation,f.alerts.join(", "))).wrap());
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
                let _ = csv.serialize((
                    "Stock",
                    cell(&r.name),
                    cell(&r.sku),
                    cell(&r.category),
                    cell(&r.supplier),
                    r.units,
                    r.cost,
                    r.value().to_string(),
                    r.archived,
                    r.turnover(),
                    r.point,
                ));
                for m in r.moves {
                    el = el
                        .child(caption(format!("{} · {:+} · {}", m.day, m.units, m.reason)).wrap());
                    let _ = csv.serialize((
                        "Movement",
                        cell(&r.name),
                        m.day,
                        m.units,
                        cell(&m.reason),
                        &r.key,
                    ));
                }
            }
        }
    }
    if insights {
        return el;
    }
    let bytes = csv.into_inner().ok();
    el.child(inventory::inventory_field(p,&state.path,"New absolute CSV path".into()).key("report-path").on_edit(|s:&mut Startup|&mut s.shell.planning.path))
      .child(button(p,"report-save","Export all matches to CSV",move|s,tx|{
          let path=std::path::Path::new(s.shell.planning.path.text.trim());
          let ok=matches!(&s.page,Page::Open(session,..) if session.shortcut(id,Settings).is_ok()) && path.extension().is_some_and(|v|v=="csv") && bytes.as_ref().is_some_and(|b|output::save_bytes(path,b).is_ok());
          s.feedback(if ok{"Report saved."}else{"Enter a new local CSV path."},tx)
      }))
}
