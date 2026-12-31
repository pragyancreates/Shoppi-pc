use super::*;
use rune::{Color, ScrollSpec, TextStyle, col, row};

impl Bill {
    pub(in crate::desktop::startup::shell) fn modal(&self, route: &str) -> bool {
        match route {
            "invoices" => self.history.is_none() && !self.recovering(),
            "customers" | "ledgers" => {
                self.account.is_some()
                    || self.preview.is_some()
                    || self.profile.is_some()
                    || !self.directory.drawer.is_empty()
            }
            _ => false,
        }
    }
}

pub(in crate::desktop::startup::shell) fn workspace(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let b = &s.shell.bill;
    if s.shell.current.slug != "invoices" {
        return reports::directory(el, s, p, session, id, width);
    }
    if b.recovering() || (b.history.is_some() && b.preview.is_some()) {
        return view(el, s, p, session, id, width);
    }
    if !b.message.is_empty() && b.history.is_some() {
        // The editor has already closed. Keep the posted amount stationary as
        // the check finishes, without shifting the history controls underneath.
        let mut mark = col().size(22., 22.);
        if let Some(t) = s.progress("saved") {
            let check = super::super::super::gestures::check((t * 1.6).min(1.), p.primary);
            mark = mark.child(check.opacity(((1. - t) * 6.).min(1.)));
        }
        el = el.child(row().w(width).center_y().gap(6.).child(mark).child(
            caption(b.message.clone())
                .role("status")
                .label(b.message.clone())
                .w(width - 28.)
                .wrap(),
        ));
    }
    b.history
        .as_ref()
        .unwrap_or(&b.parked)
        .view(el, p, session, id, s, width)
}

fn close(s: &mut Startup, tx: &mut Tx) {
    s.dismiss_editor(tx);
}

pub(in crate::desktop::startup::shell) fn dialog(
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
    height: f32,
) -> El {
    let b = &s.shell.bill;
    let drawer = !b.directory.drawer.is_empty() && b.account.is_none() && b.preview.is_none();
    let (title, max_width, max_height) = if b.confirm_discard {
        ("Discard invoice", 460., 290.)
    } else if b.edit_line.is_some() {
        ("Edit invoice line", 480., 460.)
    } else if b.preview.is_some() {
        if b.preview.as_ref().is_some_and(|v| v.statement()) {
            ("Statement of Account", 1024., height * 0.90)
        } else {
            ("Document preview", 896., height)
        }
    } else if b.account.is_some() {
        if b.debt {
            ("Edit opening debt", 448., 452.)
        } else {
            ("Receive payment", 560., 720.)
        }
    } else if drawer {
        ("Purchase History", 672., height)
    } else if b.profile.is_some() {
        ("Customer details", 540., height)
    } else if s.shell.inventory.form.is_some() {
        ("New item", 560., height)
    } else if b.receipt {
        (
            "Record Customer Receipt",
            896.,
            if b.receipt_query.text.is_empty() {
                393.
            } else {
                610.
            },
        )
    } else {
        ("Create GST Tax Invoice", 896., height)
    };
    if b.account.is_none()
        && b.preview.is_none()
        && !drawer
        && b.profile.is_none()
        && s.shell.inventory.form.is_none()
        && b.capture.is_none()
        && b.pairing.is_none()
        && b.edit_line.is_none()
        && !b.confirm_discard
    {
        return invoice_dialog(s, p, session, id, width, height, title, max_height);
    }
    let w = if drawer { width } else { width - 12. }.min(max_width);
    let h = if drawer {
        height
    } else {
        (height * 0.92).min(max_height)
    };
    let x = if drawer { width - w } else { (width - w) / 2. };
    let debt = b.account.is_some() && b.debt && b.preview.is_none();
    let statement = title == "Statement of Account";
    let pad = if statement {12.} else if w >= 540. || debt { 24. } else { 16. };
    let inner = w - 2. * pad;
    let mut body = col()
        .key("billing-body")
        .w(inner)
        .h(h - pad * 2.
            - if debt {
                34.
            } else if statement || drawer {
                0.
            } else {
                54.
            })
        .padding(4.)
        .gap(12.)
        .on_scroll_offset_state(|s: &mut Startup, pos, _| {
            if pos.offset[1] > 0. && s.progress("statement").is_some() {
                s.shell.motion.effects[0] = None;
            }
        })
        .scroll(ScrollSpec::default());
    if let Some((message, _)) = s.shell.feedback {
        body = body.child(s.feedback_view(message, p));
    }
    if let Some(preview) = &b.preview {
        body = preview.view(body.fill(p.muted.alpha(0.25)), s, p, inner - 10.);
    } else if let Some(editor) = &b.account {
        body = editor.view(
            s, body,
            p,
            !b.receipt
                && session
                    .shortcut(id, crate::store::Operation::EditOpeningDebt)
                    .is_ok(),
            &b.payment_fields,
            b.debt,
            inner - 8.,
            session,
            id,
        );
    } else if drawer {
        body = reports::purchases(body, s, p, session, id, inner - 10.);
    } else {
        body = view(body, s, p, session, id, inner - 10.);
    }
    let mut panel = col()
        .role("dialog")
        .label(title)
        .absolute(x, (height - h) / 2.)
        .size(w, h)
        .padding(pad)
        .gap(10.)
        .radius(if drawer { 0. } else { 12. })
        .fill(if drawer || debt || statement {
            p.background
        } else {
            p.card
        })
        .shadow(8., 32., Color::default().alpha(0.20));
    let cross = super::super::super::control(p, "close-dialog", "Close", close)
        .size(24., 24.)
        .center()
        .radius(12.)
        .hover(p.muted)
        .child(rune::icon(&super::super::super::icons::CROSS, 16.).color(p.muted_foreground));
    if drawer {
        panel = panel.child(cross.absolute(w - 40., 12.));
    } else if debt {
        panel = panel.child(
            row()
                .center_y()
                .child(
                    caption(title)
                        .font(TextStyle::new(16., 700.).lh(24.))
                        .w(inner - 24.),
                )
                .child(cross),
        );
    } else if !statement {
        panel = panel.child(
            row()
                .center_y()
                .child(
                    caption(title)
                        .font(TextStyle::new(20., 700.).lh(26.))
                        .w(inner - 82.)
                        .wrap(),
                )
                .child(button(p, "close-dialog", "Close", close).w(82.)),
        );
    }
    let panel = panel.child(body);
    col()
        .absolute(0., 0.)
        .size(width, height)
        .fill(Color::default().alpha(if drawer { 0.80 } else { 0.30 }))
        .backdrop_blur(rune::BackdropBlur::new(if drawer { 0. } else { 2. }))
        .child(panel)
}

fn invoice_dialog(
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
    height: f32,
    title: &str,
    max_height: f32,
) -> El {
    use super::super::super::{control, glass, icons};
    let b = &s.shell.bill;
    let small = width < 640.;
    let w = if small { width - 8. } else { width.min(896.) };
    let h = if small { height - 16. } else { height * 0.92 }.min(max_height);
    let pad = if small { 17. } else { 25. };
    let inner = w - 2. * pad - if b.receipt || small { 0. } else { 15. };
    let initial_focus = if h >= 752. && width >= 768. {
        "barcode"
    } else {
        "bill-0"
    };
    let mut heading = row().center_y().gap(8.).child(
        caption(title.to_owned()).font(
            TextStyle::new(if small { 18. } else { 20. }, 700.)
                .lh(28.)
                .tracking(-0.5),
        ),
    );
    if !b.receipt && !small {
        heading = heading.child(
            caption("Tally Format Compliant")
                .font(TextStyle::new(12., 700.).lh(16.).tracking(-0.5).mono())
                .color(p.primary)
                .px(10.)
                .py(2.)
                .radius(10.)
                .fill(p.primary.alpha(0.10)),
        );
    }
    let close_button = control(p, "close-dialog", "Close", close)
        .absolute(inner - 8., -8.)
        .size(16., 16.)
        .center()
        .child(rune::icon(&icons::CROSS, 16.).color(p.foreground.alpha(0.7)));
    let head=col().w(inner).gap(6.).child(heading).child(close_button)
        .child(caption(if b.receipt{"Record a payment against a customer's opening debt and unpaid invoices."}
        else{"Fill in customer details, electronics model number, serial number, and GST rates. Inventory stock will automatically decrement."})
        .font(TextStyle::new(if small{12.}else{14.},400.).lh(20.)).w(inner).wrap().color(p.muted_foreground));
    let mut tabs = row()
        .w(inner)
        .padding(5.)
        .gap(4.)
        .radius(12.)
        .border(1., p.border)
        .fill(p.muted.alpha(0.30));
    for (key, label, receipt) in [
        ("mode-sales", "Sales Invoice", false),
        ("mode-receipt", "Receipt", true),
    ] {
        let active = b.receipt == receipt;
        let dark = p.background.r < p.foreground.r;
        let tab = control(p, key, label, move |s, tx| {
            s.shell.bill.receipt = receipt;
            s.shell.bill.sale.menu = None;
            tx.scroll_to("billing-body", 0., 0.);
            tx.focus_when_shown(
                if receipt {
                    "receipt-search"
                } else {
                    initial_focus
                },
                true,
            );
        })
        .size((inner - 14.) / 2., if small { 44. } else { 32. })
        .center()
        .radius(12.)
        .hover(p.accent)
        .child(
            caption(label)
                .font(TextStyle::new(12., if active { 600. } else { 500. }).lh(16.))
                .color(if active && !dark {
                    p.primary_foreground
                } else {
                    p.foreground
                }),
        );
        tabs = tabs.child(if !active {
            tab
        } else if dark {
            tab.fill(p.accent)
        } else {
            glass::primary(tab.fill(p.primary), p).radius(12.)
        });
    }
    let mut content = col().w(inner).gap(if b.receipt { 16. } else { 24. });
    if let Some((message, _)) = s.shell.feedback {
        content = content.child(if s.shell.feedback_icon.is_some() {
            s.feedback_view(message, p)
        } else { caption(message).wrap().role("status") });
    }
    content = if b.receipt {
        receipt_lookup(content, b, p, session, id, inner)
    } else {
        view(content, s, p, session, id, inner)
    };
    if let Some(t) = s.progress("fresh") {
        content = content.transform_matrix([1., 0., 0., 1., 0., 6. * (1. - t).powi(3)]);
    }
    let panel = col()
        .role("dialog")
        .label(title.to_owned())
        .key("billing-body")
        .on_mount(move |s: &mut Startup, tx| {
            if std::mem::take(&mut s.shell.bill.opening_invoice) {
                tx.focus_when_shown(initial_focus, true);
            }
        })
        .on_scroll_offset_state(|s: &mut Startup, pos, tx| {
            let next = [pos.offset[1], pos.max[1]];
            if s.shell.bill.invoice_scroll == next {
                tx.live_only();
            } else {
                if s.shell.bill.invoice_scroll[0] != next[0] { s.shell.bill.gap = None; }
                s.shell.bill.invoice_scroll = next;
            }
        })
        .absolute((width - w) / 2., (height - h) / 2.)
        .size(w, h)
        .padding(pad)
        .scroll(ScrollSpec::default())
        .radius(12.)
        .border(1., p.border)
        .fill(p.background)
        .shadow(8., 18., Color::default().alpha(0.13))
        .child(col().w(inner).gap(16.).child(head).child(tabs))
        .child(col().h(24.))
        .child(content);
    let mut backdrop = col()
        .absolute(0., 0.)
        .size(width, height)
        .fill(Color::default().alpha(0.30))
        .backdrop_blur(rune::BackdropBlur::new(2.))
        .child(panel);
    let [offset, max] = b.invoice_scroll;
    if !small && !b.receipt && max > 0. && h > 80. {
        let track = h - 38.;
        let thumb = (track * h / (h + max)).max(24.);
        let travel = track - thumb;
        let y = 19. + travel * (offset / max).clamp(0., 1.);
        let arrow = |up: bool| {
            let target = if up { offset - 44. } else { offset + 44. };
            col()
                .size(15., 16.)
                .absolute(0., if up { 0. } else { h - 16. })
                .center()
                .on_press(move |_: &mut Startup, tx: &mut Tx| {
                    tx.scroll_bar_to("billing-body", 0., target.clamp(0., max));
                })
                .child(
                    caption(if up { "▲" } else { "▼" })
                        .font(TextStyle::new(9., 500.))
                        .color(p.muted_foreground),
                )
        };
        backdrop = backdrop.child(
            col()
                .absolute((width + w) / 2. - 15., (height - h) / 2.)
                .size(15., h)
                .fill(p.card)
                .child(arrow(true))
                .child(arrow(false))
                .child(
                    col()
                        .key("invoice-thumb")
                        .absolute(2., y)
                        .size(9., thumb)
                        .radius(5.)
                        .fill(p.foreground.alpha(0.48))
                        .hover(p.foreground.alpha(0.65))
                        .on_drag_any(move |drag, tx| {
                            if matches!(drag.phase, rune::Phase::Down) {
                                drag.data = offset;
                            }
                            tx.scroll_bar_to(
                                "billing-body",
                                0.,
                                (drag.data + drag.dy * max / travel).clamp(0., max),
                            );
                        }),
                ),
        );
    }
    backdrop
}

fn receipt_lookup(
    mut el: El,
    b: &Bill,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    el = el.child(
        col()
            .w_full()
            .padding(17.)
            .gap(10.)
            .border(1., p.border)
            .radius(16.)
            .fill(p.card)
            .child(caption("Customer").font(TextStyle::new(14., 600.)))
            .child(col().h(1.).w_full().fill(p.border))
            .child(caption("Search customer").font(TextStyle::new(12., 500.)))
            .child(
                col()
                    .w(width - 34.)
                    .child(
                        inventory_field(p, &b.receipt_query, "Find customer".into())
                            .key("receipt-search")
                            .placeholder("Name or phone", p.muted_foreground)
                            .h(44.)
                            .py(12.)
                            .focus_ring(1., 0., p.ring)
                            .border(1., p.input)
                            .radius(10.)
                            .w_full()
                            .on_edit(|s: &mut Startup| &mut s.shell.bill.receipt_query),
                    )
                    .child(
                        rune::icon(&theme::SEARCH, 14.)
                            .absolute(width - 58., 5.)
                            .color(p.muted_foreground)
                            .inert(),
                    ),
            ),
    );
    if !b.receipt_query.text.trim().is_empty() {
        let Ok(rows) = session.customers(id, &b.receipt_query.text) else {
            return el.child(caption("Cannot load customers."));
        };
        if rows.is_empty() {
            el = el.child(caption("No customers found."));
        }
        for c in rows.into_iter().take(12) {
            el = el.child(payment::customer(p, &c, false, false));
        }
    }
    el.child(
        row()
            .gap(8.)
            .child(col().w((width - 238.).max(0.)))
            .child(
                button(p, "cancel-receipt", "Cancel", close)
                    .w(80.)
                    .radius(12.),
            )
            .child(
                super::super::super::control(p, "receipt-submit", "Record payment", |_, _| {})
                    .size(142., 36.)
                    .radius(12.)
                    .fill(p.primary)
                    .center()
                    .child(
                        row()
                            .center_y()
                            .gap(6.)
                            .child(
                                rune::icon(&super::super::super::icons::TICK, 16.)
                                    .color(p.primary_foreground),
                            )
                            .child(
                                caption("Save Receipt")
                                    .font(TextStyle::new(14., 600.))
                                    .color(p.primary_foreground),
                            ),
                    )
                    .disabled(true)
                    .focusable(false)
                    .opacity(0.50),
            ),
    )
}
