use super::super::super::super::{control, glass, icons};
use super::*;
use rune::{Align, Color, ScrollSpec, TextStyle, col, row};

fn label(value: impl Into<String>) -> El {
    caption(value.into()).font(TextStyle::new(14., 500.).lh(20.))
}

fn input(p: &theme::Palette, edit: &TextEdit, key: &str, name: &str, hint: &str, w: f32) -> El {
    inventory_field(p, edit, name.into())
        .key(key.to_owned())
        .w(w)
        .h(36.)
        .px(12.)
        .py(6.)
        .font(theme::BODY.lh(20.))
        .border(1., p.border)
        .radius(10.)
        .fill(p.background)
        .placeholder(hint.to_owned(), p.muted_foreground)
        .shadow(1., 3., Color::default().alpha(0.12))
}

fn supplier(
    mut body: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    w: f32,
) -> El {
    let po = &s.shell.po;
    let mut group = col().gap(2.).child(label("Supplier *"));
    if !po.supplier.is_empty() {
        return body.child(
            group.child(
                control(p, "change-party", "Change supplier", |s, tx| {
                    s.shell.motion.effects[0] = None;
                    s.shell.po.previous_supplier = Some(std::mem::take(&mut s.shell.po.supplier));
                    s.shell.po.supplier_query = TextEdit::new("");
                    tx.focus_when_shown("po-supplier", true);
                })
                .w(w)
                .min_h(36.)
                .border(1., p.border)
                .radius(10.)
                .px(12.)
                .py(7.)
                .child(caption(po.party.clone()).wrap())
                .children(s.outcome("supplier", p.primary).map(|icon| icon.absolute(w - 36., 6.).inert())),
            ),
        );
    }
    group = group.child(
        input(
            p,
            &po.supplier_query,
            "po-supplier",
            "Find supplier",
            "Search or create supplier",
            w,
        )
        .on_edit(|s: &mut Startup| &mut s.shell.po.supplier_query),
    );
    if !po.supplier_query.text.is_empty() {
        let mut options = col()
            .key("supplier-options")
            .w(w)
            .h(154.)
            .scroll(ScrollSpec::default())
            .fill(p.card);
        if let Ok(rows) = session.suppliers(id, &po.supplier_query.text, false, 0) {
            for r in rows {
                let name = r.name.clone();
                options = options.child(
                    control(p, &r.id.clone(), &name, move |s, tx| {
                        s.shell.po.choose_supplier(&r.id, &r.name);
                        s.effect(0, "supplier", tx);
                        tx.focus_when_shown("po-scan", true);
                    })
                    .w(w)
                    .min_h(34.)
                    .hover(p.muted)
                    .child(caption(name).wrap()),
                );
            }
        }
        options = options.child(button(p, "po-new-supplier", "New supplier", |s, tx| {
            s.new_record(tx);
            if let Some(f) = &mut s.shell.inventory.form {
                f.inline_supplier = true;
                f.fields = super::super::super::SUPPLIER_FIELDS
                    .iter()
                    .map(|_| TextEdit::new(""))
                    .collect();
                f.fields[0] = TextEdit::new(&s.shell.po.supplier_query.text);
            }
        }));
        group = group.child(options);
    }
    body = body.child(group);
    body
}

fn lines(mut el: El, po: &Purchases, p: &theme::Palette, session: &Session, id: u64, w: f32) -> El {
    let wide = w >= 510.;
    let muted = |s: &str| {
        caption(s.to_owned())
            .font(TextStyle::new(12., 500.).lh(16.))
            .color(p.muted_foreground)
    };
    for (i, r) in po.rows.iter().enumerate() {
        let mut item = col()
            .w(if wide { w - 370. } else { w - 26. })
            .gap(4.)
            .child(muted("Item"))
            .child(label(r.name.clone()).wrap());
        if let Ok(product) = session.catalog_item(id, &r.key) {
            item = item.child(
                muted(&format!(
                    "{} · {}",
                    product.sku,
                    if product.model.trim().is_empty() {
                        "No model number"
                    } else {
                        &product.model
                    }
                ))
                .font(TextStyle::new(12., 400.).mono().lh(16.))
                .wrap(),
            );
        }
        let qty = input(
            p,
            &r.qty,
            &format!("qty-{i}"),
            &format!("Quantity for {}", r.name),
            "",
            80.,
        )
        .h(32.)
        .font(TextStyle::new(12., 400.).mono().lh(16.))
        .on_edit(move |s: &mut Startup| &mut s.shell.po.rows[i].qty);
        let cost = input(
            p,
            &r.cost,
            &format!("cost-{i}"),
            &format!("Unit cost for {}", r.name),
            "",
            110.,
        )
        .h(32.)
        .font(TextStyle::new(12., 400.).mono().lh(16.))
        .on_edit(move |s: &mut Startup| &mut s.shell.po.rows[i].cost);
        let amount = r
            .qty
            .text
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|q| *q > 0)
            .and_then(|q| q.checked_mul(hundredths(&r.cost.text)?))
            .filter(|v| *v >= 0)
            .map_or_else(|| "—".into(), |v| format!("₹{}", reports::money(v)));
        let remove = control(
            p,
            &format!("remove-{i}"),
            &format!("Remove {}", r.name),
            move |s, tx| {
                s.shell.po.rows.remove(i);
                tx.focus_when_shown("po-scan", true);
            },
        )
        .size(32., 32.)
        .center()
        .radius(10.)
        .hover(p.muted)
        .child(rune::icon(&icons::CROSS, 16.).color(p.muted_foreground));
        let mut group = if wide { row() } else { col() };
        let mut numbers = if w >= 370. { row() } else { col() };
        numbers = numbers
            .gap(8.)
            .child(col().gap(4.).child(muted("Qty")).child(qty))
            .child(col().gap(4.).child(muted("Unit cost")).child(cost))
            .child(
                col().gap(4.).w(90.).child(muted("Total")).child(
                    col().min_h(32.).center_y().child(
                        caption(amount)
                            .font(TextStyle::new(12., 500.).mono().lh(20.))
                            .wrap(),
                    ),
                ),
            )
            .child(if w >= 370. {
                col().child(col().h(20.)).child(remove)
            } else {
                remove
            });
        if wide {
            numbers = col().child(col().h(20.)).child(numbers);
        }
        group = group
            .min_h(98.)
            .fill(p.muted.alpha(0.3))
            .gap(8.)
            .padding(12.)
            .border(1., p.border)
            .radius(10.)
            .w(w)
            .child(item)
            .child(numbers);
        el = el.child(group);
    }
    if !po.rows.is_empty() {
        let amount = po
            .lines()
            .and_then(|l| crate::store::inventory::orders::total(&l).ok())
            .map_or_else(|| "—".into(), |v| format!("₹{}", reports::money(v)));
        el = el.child(col().w(w).h(1.).fill(p.border)).child(
            row()
                .w(w)
                .gap(4.)
                .center_y()
                .child(
                    label("Total:")
                        .w((w - 4. - amount.chars().count() as f32 * 9.65).max(40.))
                        .align(Align::End),
                )
                .child(
                    caption(amount)
                        .font(TextStyle::new(16., 700.).mono().lh(24.))
                        .color(p.primary),
                ),
        );
    }
    el
}

fn items(po: &Purchases, p: &theme::Palette, session: &Session, id: u64, w: f32) -> El {
    let new_item = control(p, "po-item", "New item", |s, tx| {
        s.new_record(tx);
        if let Some(f) = &mut s.shell.inventory.form {
            f.fields[2] = TextEdit::new(&s.shell.po.search.text);
        }
    })
    .size(99., 32.)
    .center()
    .radius(12.)
    .border(1., p.border)
    .fill(p.card)
    .child(
        row()
            .gap(5.)
            .center_y()
            .child(rune::icon(&icons::PLUS, 16.))
            .child(label("New item").font(TextStyle::new(12., 500.))),
    );
    let title = row()
        .center_y()
        .child(label("Items *").w(w - 99.))
        .child(new_item);
    let empty = po.rows.is_empty();
    let inner = if empty { w - 26. } else { w };
    let wide = inner >= 460.;
    let scan = input(
        p,
        &po.search,
        "po-scan",
        "Search or scan item",
        "Search or scan barcode / model / SKU…",
        if wide { inner - 234. } else { inner },
    )
    .on_edit(|s: &mut Startup| &mut s.shell.po.search)
    .on_submit(Startup::scan_order);
    let camera = control(p, "po-camera", "Scan with phone or camera", |s, _| {
        s.shell.po.scanner ^= true
    })
    .size(226., 36.)
    .radius(12.)
    .center()
    .border(1., p.border)
    .fill(p.card)
    .child(
        row()
            .center_y()
            .gap(6.)
            .child(rune::icon(&icons::CAMERA, 16.))
            .child(label("Scan with phone or camera")),
    );
    let mut search = if wide { row() } else { col() };
    search = search.gap(8.).child(scan).child(camera);
    let mut picker = col().w(w).gap(8.).child(search);
    if empty {
        picker = picker
            .padding(12.)
            .fill(p.card.alpha(0.5))
            .border(1., p.border)
            .radius(10.);
    }
    if po.scanner {
        picker = super::super::capture::controls(picker, p, inner);
    }
    if !po.search.text.trim().is_empty() {
        let exact = session
            .purchase_matches(id, &po.search.text)
            .unwrap_or_default();
        let results = if exact.is_empty() {
            session
                .catalog(id, &po.search.text, "Active", false, 0)
                .unwrap_or_default()
        } else {
            exact
                .iter()
                .filter_map(|k| session.catalog_item(id, k).ok())
                .collect()
        };
        if results.is_empty() {
            picker = picker.child(caption("No matching items").role("status"));
        }
        for item in results {
            let title = format!("{} · {} · {}", item.name, item.sku, item.model);
            picker = picker.child(
                control(
                    p,
                    &item.id.clone(),
                    &format!("Add {title}"),
                    move |s, tx| {
                        s.shell.po.add(&item);
                        tx.focus_when_shown("po-scan", true);
                    },
                )
                .w(inner)
                .min_h(36.)
                .hover(p.muted)
                .child(caption(title).wrap()),
            );
        }
    } else if empty {
        picker = picker.child(
            caption("Search or scan a code, or create a new item.")
                .w(inner)
                .wrap()
                .align(Align::Center)
                .font(theme::BODY.lh(20.))
                .color(p.muted_foreground),
        );
    }
    lines(
        col().gap(12.).child(title).child(picker),
        po,
        p,
        session,
        id,
        w,
    )
}

pub(in crate::desktop::startup::shell) fn drawer(
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
    height: f32,
) -> El {
    let po = &s.shell.po;
    let b = &s.shell.bill;
    let busy = b.pairing.is_some() || b.capture.is_some();
    let edit = !po.number.is_empty();
    let title = if edit {
        format!("Edit {}", po.number)
    } else {
        "New Purchase Order".into()
    };
    let panel = width.min(600.);
    let pad = if panel < 540. { 16. } else { 24. };
    let w = panel - pad * 2. - 1.;
    let mut body = col()
        .key("order-editor")
        .w(panel)
        .h((height - 85.).max(1.))
        .px(pad + 0.5)
        .py(pad)
        .scroll(ScrollSpec::default())
        .gap(16.)
        .child(
            col()
                .gap(8.)
                .child(caption(title.clone()).font(TextStyle::new(18., 600.).lh(28.)))
                .child(
                    caption(if edit {
                        "Update purchase order details."
                    } else {
                        "Create a new purchase order for a supplier."
                    })
                    .color(p.muted_foreground)
                    .font(theme::BODY.lh(20.))
                    .wrap(),
                ),
        )
        .child(col().h(10.));
    if let Some((message, _)) = s.shell.feedback {
        body = body.child(caption(message).role("alert").wrap());
    }
    if !b.message.is_empty() && po.scanner {
        body = body.child(caption(b.message.clone()).wrap().role("status"));
    }
    if busy {
        body = if let Some(pair) = &b.pairing {
            pair.view(body, p)
        } else {
            body.child(caption("Waiting for local capture…").role("status"))
        };
    } else if session
        .shortcut(id, crate::store::Operation::Inventory)
        .is_ok()
    {
        body = supplier(body, s, p, session, id, w)
            .child(col().w(w).h(1.).fill(p.border))
            .child(items(po, p, session, id, w))
            .child(
                col()
                    .gap(2.)
                    .child(label("Expected Delivery"))
                    .child(
                        input(p, &po.due, "po-date", "Expected date", "dd-mm-yyyy", w)
                            .on_edit(|s: &mut Startup| &mut s.shell.po.due)
                            .on_input_change(|s: &mut Startup, _| s.shell.po.date_dirty = true)
                            .on_focus_change(|s: &mut Startup, focused, tx| {
                                if !focused && std::mem::take(&mut s.shell.po.date_dirty)
                                    && let Page::Open(session, i, ..) = &s.page
                                    && session.order_filter_date(s.companies[*i].id, &s.shell.po.due.text)
                                        .is_ok_and(|date| !date.is_empty()) {
                                    s.effect(1, "expected", tx);
                                }
                            }),
                    )
                    .child(calendar::trigger(p, 2).absolute(119., 28.))
                    .children(s.outcome("expected", p.primary).map(|icon| icon.absolute(150., 28.).inert())),
            );
        if let Some((2, index)) = po.calendar {
            body = body.child(calendar::view(p, 2, index, w));
        }
        body = body.child(
            col().gap(4.).child(label("Notes")).child(
                rune::text_input(&po.notes, theme::BODY.lh(20.))
                    .label("Additional notes")
                    .key("po-notes")
                    .placeholder("Additional notes…", p.muted_foreground)
                    .w(w)
                    .h(60.)
                    .px(12.)
                    .py(8.)
                    .radius(10.)
                    .fill(p.background)
                    .color(p.foreground)
                    .border(1., p.border)
                    .focus_ring(1., 0., p.ring)
                    .shadow(1., 3., Color::default().alpha(0.12))
                    .on_edit(|s: &mut Startup| &mut s.shell.po.notes),
            ),
        );
    } else {
        body = body.child(caption("Purchase access unavailable.").role("alert"));
    }
    let close = |s: &mut Startup, tx: &mut Tx| {
        s.dismiss_editor(tx);
    };
    let mut footer = row()
        .w(panel)
        .gap(8.)
        .px(pad)
        .py(12.)
        .child(col().w((w - if busy { 88. } else { 193. }).max(0.)))
        .child(
            control(
                p,
                if busy { "cancel-scan" } else { "cancel-po" },
                "Cancel",
                close,
            )
            .size(78., 32.)
            .radius(12.)
            .border(1., p.border)
            .fill(p.card)
            .center()
            .child(label("Cancel")),
        );
    if !busy {
        let save = if edit { "Save changes" } else { "Create PO" };
        footer = footer.child(
            glass::primary(control(p, "submit-order", save, Startup::commit_order), p)
                .size(99., 36.)
                .center()
                .radius(12.)
                .child(label(save).color(p.primary_foreground)),
        );
    }
    let sheet = col()
        .role("dialog")
        .label(title)
        .absolute(width - panel, 0.)
        .size(panel, height)
        .fill(p.background)
        .child(body)
        .child(col().w(panel).h(1.).fill(p.border))
        .child(footer)
        .child(
            control(p, "close-po", "Close", close)
                .absolute(panel - 36., 12.)
                .size(24., 24.)
                .center()
                .radius(12.)
                .hover(p.muted)
                .child(rune::icon(&icons::CROSS, 16.).color(p.muted_foreground)),
        );
    col()
        .absolute(0., 0.)
        .size(width, height)
        .fill(Color::default().alpha(0.8))
        .child(sheet)
}
