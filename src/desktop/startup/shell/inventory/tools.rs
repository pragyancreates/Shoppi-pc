use super::*;
use crate::desktop::startup::output;
use std::path::Path;

pub(in crate::desktop::startup::shell) struct Tools {
    selected: Vec<String>,
    price: TextEdit,
    preview: Option<i64>,
    path: TextEdit,
    report: Vec<String>,
    file_icon: Option<&'static str>,
    pub(super) history: Option<(String, String, bool)>,
    adjusting: bool,
    movement: Option<(i64, i64, &'static str)>,
    delta: TextEdit,
    reason: TextEdit,
}

impl Tools {
    pub(super) fn selected(&self) -> bool {
        !self.selected.is_empty()
    }
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            selected: vec![],
            price: TextEdit::new(""),
            preview: None,
            path: TextEdit::new(""),
            file_icon: None,
            report: vec![],
            history: None,
            adjusting: false,
            movement: None,
            delta: TextEdit::new(""),
            reason: TextEdit::new(""),
        }
    }
}

pub(super) fn actions(
    mut el: El,
    state: &State,
    p: &theme::Palette,
    row: &Item,
    inactive: bool,
) -> El {
    let item = row.clone();
    el = el.child(
        super::super::control(
            p,
            &format!("details-{}", row.id),
            "Details",
            move |s, tx| {
                let state = &mut s.shell.inventory;
                state.opener = format!("details-{}", item.id);
                state.product = Some(item.clone());
                state.tools.movement = None;
                state.tools.delta = TextEdit::new("");
                state.tools.reason = TextEdit::new("");
                tx.focus_when_shown("overview-tab", true);
            },
        )
        .size(36., 36.)
        .help("Details")
        .center()
        .radius(18.)
        .hover(p.muted)
        .child(rune::icon(&super::super::icons::BOX, 16.).color(p.muted_foreground))
        .label(format!("Details for {}", row.name)),
    );
    if inactive {
        return el;
    }
    let key = row.id.clone();
    let verb = if state.tools.selected.contains(&key) {
        "Deselect"
    } else {
        "Select"
    };
    el.child(
        super::super::control(p, &format!("select-{key}"), verb, move |s, tx| {
            s.shell.request = None;
            let t = &mut s.shell.inventory.tools;
            t.preview = None;
            t.report.clear();
            if let Some(index) = t.selected.iter().position(|k| k == &key) {
                t.selected.remove(index);
            } else {
                t.selected.push(key.clone());
                tx.focus_when_shown("bulk-price", true);
            }
        })
        .size(36., 36.)
        .help(verb)
        .center()
        .radius(18.)
        .hover(p.muted)
        .child(
            rune::icon(
                if verb == "Select" {
                    &super::super::icons::PLUS
                } else {
                    &super::super::icons::CHECK
                },
                16.,
            )
            .color(p.primary),
        )
        .label(format!("{verb} {} {}", row.name, row.model)),
    )
}

pub(super) fn toolbar(mut el: El, state: &State, p: &theme::Palette, id: u64, width: f32) -> El {
    let t = &state.tools;
    let wide = width >= 1170. && t.selected.is_empty();
    let mut bar = if wide {
        rune::row().absolute(width - 704., -22.).center_y()
    } else {
        rune::col().w_full()
    };
    bar = bar.gap(8.);
    if !t.selected.is_empty() {
        el = el
            .child(caption(format!(
                "{} selected · new sale price",
                t.selected.len()
            )))
            .child(
                inventory_field(p, &t.price, "New sale price".into())
                    .key("bulk-price")
                    .w_full()
                    .on_edit(|s: &mut Startup| {
                        let t = &mut s.shell.inventory.tools;
                        t.preview = None;
                        t.report.clear();
                        &mut t.price
                    }),
            )
            .child(button(p, "preview", "Preview prices", |s, tx| {
                s.update_prices(false, tx)
            }));
        if t.preview.is_some() {
            el = el.child(button(p, "apply", "Apply selected prices", |s, tx| {
                s.update_prices(true, tx)
            }));
        }
    }
    bar = bar.child(
        inventory_field(p, &t.path, "Absolute file path".into())
            .key("catalog-file")
            .placeholder("Absolute file path…", p.muted_foreground)
            .border(1., p.input)
            .radius(10.)
            .w(if wide { 276. } else { width - 10. })
            .on_edit(|s: &mut Startup| &mut s.shell.inventory.tools.path),
    );
    for (key, label) in [
        ("export", "Export CSV"),
        ("import", "Import CSV"),
        ("labels", "Save printable labels (.html)"),
    ] {
        if key == "labels" && t.selected.is_empty() {
            continue;
        }
        bar = bar.child(
            button(p, key, label, move |s, tx| {
                let Page::Open(session, ..) = &s.page else {
                    return;
                };
                s.shell.request = None;
                let term = s.shell.inventory.search.text.clone();
                let filter = FILTERS[s.shell.inventory.filter];
                let facets = s
                    .shell
                    .inventory
                    .facets
                    .each_ref()
                    .map(|(key, _)| key.as_str());
                let t = &mut s.shell.inventory.tools;
                t.preview = None;
                let path = Path::new(t.path.text.trim());
                let extension = if key == "labels" { "html" } else { "csv" };
                if !path.is_absolute()
                    || path.to_string_lossy().starts_with(r"\\")
                    || path.extension().and_then(|x| x.to_str()) != Some(extension)
                {
                    return s.feedback("Enter a local absolute path with the right extension.", tx);
                }
                let run = || -> Result<Vec<String>, Box<dyn std::error::Error>> {
                    match key {
                        "import" => session.import_items(id, &std::fs::read_to_string(path)?),
                        "export" => {
                            output::save(
                                path,
                                &session.export_filtered_catalog(
                                    id,
                                    &term,
                                    filter,
                                    &t.selected,
                                    facets,
                                )?,
                            )?;
                            Ok(vec!["Catalog exported.".into()])
                        }
                        _ => {
                            session.labels(id, &t.selected, |html| output::save(path, html))?;
                            Ok(vec![
                            "Open the saved HTML file to print. Missing barcodes were assigned."
                                .into(),
                        ])
                        }
                    }
                };
                let result = run();
                let icon = match key {
                    "labels" if result.is_ok() => Some("label"),
                    "export" if result.is_ok() => Some("export"),
                    _ => None,
                };
                t.file_icon = icon;
                t.report = result.unwrap_or_else(|e| vec![format!("File operation failed · {e}")]);
                if let Some(name) = icon { s.effect(1, name, tx); }
                tx.focus_when_shown("inventory-filter", true);
                tx.scroll_to("workspace", 0., 0.);
            })
            .w(if wide { 122. } else { width - 10. }),
        );
    }
    el.child(bar)
}

pub(super) fn feedback(mut el: El, state: &State, s: &Startup, p: &theme::Palette) -> El {
    let t = &state.tools;
    for line in &t.report {
        let status = caption(line.clone()).role("status").label(line.clone()).wrap();
        el = el.child(if let Some(name) = t.file_icon {
            rune::row().center_y().gap(6.).child(s.confirmation(name, p.primary)).child(status)
        } else { status });
    }
    el
}

pub(super) fn product(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    item: &Item,
    width: f32,
) -> El {
    let t = &s.shell.inventory.tools;
    let key = item.id.clone();
    let name = item.name.clone();
    let archived = item.archived;
    let history = t.history.is_some();
    let w = (width - 12.) / 2.;
    el = el.gap(if history { 14. } else { 16. }).child(
        rune::row()
            .gap(8.)
            .child(
                button(p, "overview-tab", "Overview", |s, tx| {
                    s.shell.inventory.tools.history = None;
                    tx.focus_when_shown("overview-tab", true);
                })
                .w(w)
                .fill(if history { p.muted } else { p.card }),
            )
            .child(
                button(p, "history-tab", "History", move |s, tx| {
                    s.shell.inventory.tools.adjusting = false;
                    s.shell.inventory.tools.movement = None;
                    s.shell.inventory.tools.history = Some((key.clone(), name.clone(), archived));
                    tx.focus_when_shown("history-tab", true);
                })
                .w(w)
                .fill(if history { p.card } else { p.muted }),
            ),
    );
    if history && item.kind != "Tracked" {
        return el.child(caption("Stock is not tracked for this item.").wrap());
    }
    if let Some((key, name, inactive)) = &t.history {
        let Ok((units, events)) = session.history(id, key) else {
            return el.child(caption("History unavailable"));
        };
        el = el.child(
            caption(format!("{name} · On hand {units}"))
                .label(format!("On hand {units}"))
                .wrap(),
        );
        if let Some((before, after, cue)) = t.movement && after == units {
            let icon = s.confirmation(cue, p.primary);
            el = el.child(rune::row().center_y().gap(6.)
                .child(caption(format!("Previous stock {before}")))
                .child(icon).child(caption(format!("Next stock {after}"))));
        }
        let mut adjust = rune::col().w_full().gap(10.);
        if !inactive && !t.adjusting {
            adjust = adjust.child(button(p, "show-adjust", "Adjust stock", |s, tx| {
                s.shell.inventory.tools.adjusting = true;
                tx.focus_when_shown("units", true);
                tx.scroll_center("units");
            }));
        } else if !inactive {
            adjust = adjust
                .child(caption("Change in whole units · use - for reductions"))
                .child(
                    inventory_field(p, &t.delta, "Quantity change".into())
                        .key("units")
                        .w_full()
                        .on_edit(|s: &mut Startup| &mut s.shell.inventory.tools.delta),
                )
                .child(button(p, "quick", "Quick Entry", |s, tx| {
                    s.change_stock(true, tx)
                }))
                .child(caption("Reason for adjustment"))
                .child(
                    inventory_field(p, &t.reason, "Adjustment reason".into())
                        .key("reason")
                        .w_full()
                        .on_edit(|s: &mut Startup| &mut s.shell.inventory.tools.reason),
                )
                .child(button(p, "adjust", "Record adjustment", |s, tx| {
                    s.change_stock(false, tx)
                }));
        }
        if events.is_empty() {
            el = el.child(caption("No movements yet."));
        }
        let net = events
            .iter()
            .map(|(_, delta)| i128::from(*delta))
            .sum::<i128>();
        if net != i128::from(units) {
            el = el.child(
                caption("Movement total differs from current balance.")
                    .role("status")
                    .wrap(),
            );
        }
        for (reason, delta) in events {
            let color = if delta > 0 { p.primary } else { p.destructive };
            el = el
                .child(
                    rune::row()
                        .gap(12.)
                        .w_full()
                        .py(10.)
                        .child(
                            rune::col()
                                .size(32., 32.)
                                .radius(16.)
                                .fill(color.alpha(0.1))
                                .center()
                                .child(
                                    rune::icon(
                                        if delta > 0 {
                                            &super::super::icons::INCOMING
                                        } else {
                                            &super::super::icons::OUTGOING
                                        },
                                        16.,
                                    )
                                    .color(color),
                                ),
                        )
                        .child(
                            rune::col()
                                .gap(4.)
                                .w(width - 142.)
                                .child(
                                    caption(if reason == "Opening" {
                                        "OPENING STOCK"
                                    } else {
                                        "ADJUSTED"
                                    })
                                    .font(rune::TextStyle::new(12., 600.).tracking(0.4)),
                                )
                                .child(caption(reason.clone()).wrap().color(p.muted_foreground)),
                        )
                        .child(
                            caption(format!("{delta:+}"))
                                .w(76.)
                                .align(rune::Align::End)
                                .font(rune::TextStyle::new(14., 700.).mono())
                                .color(color),
                        )
                        .label(format!("{reason} · {delta:+}")),
                )
                .child(rune::col().h(1.).w_full().fill(p.border));
        }
        if session
            .shortcut(id, crate::store::Operation::Billing)
            .is_ok()
        {
            el = el.child(
                button(
                    p,
                    "movements-daybook",
                    "View all transactions in Daybook  →",
                    |s, tx| {
                        s.navigate("/app/daybook", tx);
                    },
                )
                .w_full()
                .fill(p.background)
                .color(p.primary),
            );
        }
        return el.child(adjust);
    }
    if item.kind == "Tracked" {
        let units = session
            .history(id, &item.id)
            .map_or_else(|_| "Unavailable".into(), |(n, _)| n.to_string());
        el = el.child(
            rune::col()
                .w_full()
                .center()
                .gap(6.)
                .padding(16.)
                .radius(12.)
                .border(1., p.border)
                .child(
                    caption("QUANTITY ON HAND")
                        .font(rune::TextStyle::new(12., 500.))
                        .color(p.muted_foreground),
                )
                .child(
                    caption(units.clone())
                        .font(rune::TextStyle::new(30., 700.).mono())
                        .color(match units.parse::<i64>() {
                            Ok(n) if n <= 0 => p.destructive,
                            Ok(n) if n <= item.point.unwrap_or(0) => p.foreground,
                            _ => p.primary,
                        }),
                )
                .child(caption(item.unit.clone()).color(p.muted_foreground)),
        );
    }
    let cell = |(label, value): (&'static str, String)| {
        rune::col()
            .gap(4.)
            .w(w)
            .child(
                caption(label)
                    .font(rune::TextStyle::new(12., 500.))
                    .color(p.muted_foreground),
            )
            .child(
                caption(if value.is_empty() {
                    "—".into()
                } else {
                    value
                })
                .wrap(),
            )
    };
    for [left, right] in [
        [
            ("Model Number", item.model.clone()),
            ("Brand", item.brand.clone()),
        ],
        [
            ("Stock Group", item.category.clone()),
            ("HSN / SAC Code", item.code.clone()),
        ],
        [
            (
                "Selling Price",
                format!("₹{}", billing::reports::money(item.price)),
            ),
            (
                "Cost Price",
                format!("₹{}", billing::reports::money(item.cost)),
            ),
        ],
        [
            ("Unit of Measure", item.unit.clone()),
            (
                "Reorder Threshold",
                item.point.map(|n| n.to_string()).unwrap_or_default(),
            ),
        ],
        [
            ("Tracking", item.kind.clone()),
            ("GST", format!("{}%", decimal(item.gst))),
        ],
        [("SKU", item.sku.clone()), ("Barcode", item.barcode.clone())],
        [
            ("Specifications", item.specs.clone()),
            ("Description", item.description.clone()),
        ],
        [
            (
                "Supplier",
                session
                    .inventory_supplier_name(id, &item.supplier)
                    .unwrap_or_default(),
            ),
            ("Preset", item.preset.clone()),
        ],
    ] {
        el = el.child(
            rune::row()
                .gap(8.)
                .py(4.)
                .child(cell(left))
                .child(cell(right)),
        );
    }
    el
}

impl Startup {
    fn update_prices(&mut self, apply: bool, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let t = &mut self.shell.inventory.tools;
        let Some(price) = hundredths(&t.price.text).filter(|_| !t.price.text.trim().is_empty())
        else {
            return self.feedback("Enter a valid price.", tx);
        };
        if apply && t.preview != Some(price) {
            return;
        }
        let Ok(rows) = session.bulk_price(self.companies[*i].id, &t.selected, price, apply) else {
            return self.feedback("Access denied.", tx);
        };
        t.preview = (!apply).then_some(price);
        t.file_icon = None;
        t.report = rows
            .into_iter()
            .zip(&t.selected)
            .map(|(r, key)| match r {
                Ok(label) => format!("{} · {label}", if apply { "Saved" } else { "Preview" }),
                Err(e) => format!("{key} · {e}"),
            })
            .collect();
        if apply {
            tx.focus_when_shown("inventory-filter", true);
        }
        tx.scroll_to("workspace", 0., 0.);
    }
    fn change_stock(&mut self, quick: bool, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let t = &mut self.shell.inventory.tools;
        let Some((key, ..)) = &t.history else { return };
        let reason = if quick {
            "Quick Entry"
        } else {
            t.reason.text.as_str()
        };
        let Ok(delta) = t.delta.text.trim().parse() else {
            return self.feedback("Enter whole units.", tx);
        };
        let Ok(after) = session.adjust(self.companies[*i].id, key, delta, reason) else {
            return self.feedback("Check the reason and available units.", tx);
        };
        let before = after - delta;
        let cue = stock_cue(before, after, quick);
        t.movement = Some((before, after, cue));
        t.delta = TextEdit::new("");
        t.reason = TextEdit::new("");
        self.effect(1, cue, tx);
        tx.focus("units", true);
    }
}

#[test]
fn depletion_and_restoration_win_over_adjustment() {
    for quick in [false, true] {
        assert_eq!(stock_cue(3, 0, quick), "empty");
        assert_eq!(stock_cue(0, 4, quick), "restore");
    }
    assert_eq!(stock_cue(5, 8, true), "restock");
    assert_eq!(stock_cue(8, 3, true), "reduce");
    assert_eq!(stock_cue(8, 3, false), "adjust");
    assert_eq!(stock_cue(-4, -1, true), "restock");
}

fn stock_cue(before: i64, after: i64, quick: bool) -> &'static str {
    if before > 0 && after == 0 { "empty" }
    else if before == 0 && after > 0 { "restore" }
    else if !quick { "adjust" }
    else if after > before { "restock" }
    else { "reduce" }
}
