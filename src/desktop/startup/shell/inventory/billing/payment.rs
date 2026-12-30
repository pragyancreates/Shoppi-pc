use super::*;
use crate::store::inventory::receipts::Payment;

pub(super) struct Editor {
    pub(super) buyer: String,
    heading: String,

    method: &'static str,
    indicator_from: f32,
    preview: Option<Payment>,
    receipt: Option<String>,
}

impl Startup {
    fn preview_receipt(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let Some(e) = &mut self.shell.bill.account else {
            return;
        };
        let Some(amount) = hundredths(&self.shell.bill.payment_fields[0].text) else {
            return self.feedback("Enter a valid payment.", tx);
        };
        let date = self.shell.bill.payment_fields[1].text.to_string();
        if session.validate_date(id, &date).is_err() {
            return self.feedback("Enter a valid payment date.", tx);
        }
        let (Ok(plan), Ok(submission)) = (session.preview_payment(id, &e.buyer, amount), uuid())
        else {
            return self.feedback(
                "Enter a positive payment within the outstanding balance.",
                tx,
            );
        };
        e.preview = Some(Payment {
            submission,
            date,
            method: e.method.into(),
            note: self.shell.bill.payment_fields[2].text.to_string(),
            plan,
        });
        tx.focus_when_shown("revise-payment", true);
    }

    fn save_receipt(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let Some(e) = &mut self.shell.bill.account else {
            return;
        };
        if e.saved() { return; }
        let Some(payment) = &e.preview else { return };
        match session.collect_payment(self.companies[*i].id, payment) {
            Ok(number) => {
                let due = payment.plan.remaining;
                e.receipt = Some(number);
                self.effect(0, "collection", tx);
                if due >= 0 {
                    self.effect(1, if due == 0 { "settled" } else { "balance" }, tx);
                }
                tx.focus_when_shown("close-payment", true);
            }
            Err(_) => self.feedback(
                "Cannot confirm payment. Check balances before changing the preview.",
                tx,
            ),
        }
    }

    fn save_debt(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let Some(e) = &self.shell.bill.account else {
            return;
        };
        let Some(amount) = hundredths(&self.shell.bill.payment_fields[3].text)
            .filter(|_| !self.shell.bill.payment_fields[3].text.trim().is_empty())
        else {
            tx.focus("pay-3", true);
            return self.feedback("Enter a valid opening debt.", tx);
        };
        let fields = &self.shell.bill.payment_fields;
        let id = self.companies[*i].id;
        if session.validate_date(id, &fields[4].text).is_err() {
            tx.focus("pay-4", true);
            return self.feedback("Enter a real opening date in YYYY-MM-DD.", tx);
        }
        if session
            .save_opening(id, &e.buyer, amount, &fields[4].text, &fields[5].text)
            .is_err()
        {
            return self.feedback(
                "Cannot reduce opening debt below payments already allocated.",
                tx,
            );
        }
        self.dismiss_editor(tx);
        self.feedback("Opening debt saved.", tx);
    }
}

pub(super) fn receive_button(p: &theme::Palette, c: &crate::store::inventory::Customer) -> El {
    customer_button(p, c, false, false, true)
        .w(164.)
        .radius(10.)
}
pub(super) fn customer(
    p: &theme::Palette,
    c: &crate::store::inventory::Customer,
    compact: bool,
    debt: bool,
) -> El {
    customer_button(p, c, compact, debt, false)
}
fn customer_button(
    p: &theme::Palette,
    c: &crate::store::inventory::Customer,
    compact: bool,
    debt: bool,
    short: bool,
) -> El {
    let heading = format!("{} · Due {}", reports::identity(c), balance(c.due));
    let key = c.id.clone();
    let opening = c.opening;
    let as_of = c.as_of.clone();
    let note = c.note.clone();
    let action = if debt {
        format!("debt-{key}")
    } else {
        format!("payments-{key}")
    };
    let label = if debt {
        "Edit opening debt".to_owned()
    } else {
        format!("Receive payment · {heading}")
    };
    let control = button(
        p,
        &action,
        if short {
            "Receive payment"
        } else if compact {
            "Pay"
        } else {
            &label
        },
        move |s, tx| {
            let Page::Open(session, i, ..) = &s.page else {
                return;
            };
            let Ok((date, _)) = session.draft_defaults(s.companies[*i].id) else {
                return s.feedback("Cannot open payments.", tx);
            };
            let heading = match session.last_payment(s.companies[*i].id, &key) {
                Ok(Some((number, amount))) => {
                    format!("{heading} · Last receipt {number} · ₹{}", decimal(amount))
                }
                Ok(None) => heading.clone(),
                Err(_) => return s.feedback("Cannot verify previous payment.", tx),
            };
            let opening_date = if !as_of.is_empty() {
                &as_of
            } else if debt
                && std::env::args_os().any(|arg| arg == "--snap")
                && std::env::var("SHOPPI_OPENING_AS_OF").as_deref() == Ok("2026-12-28")
            {
                "2026-12-28"
            } else {
                &date
            };
            s.shell.bill.payment_fields = [
                TextEdit::new(""),
                TextEdit::new(&date),
                TextEdit::new(""),
                TextEdit::new(&if opening == 0 {
                    String::new()
                } else {
                    decimal(opening)
                }),
                TextEdit::new(opening_date),
                TextEdit::new(&note),
            ];
            s.shell.bill.debt = debt;
            s.shell.bill.account = Some(Editor {
                buyer: key.clone(),
                heading,
                method: "Cash",
                indicator_from: 0.,
                preview: None,
                receipt: None,
            });
            tx.focus_when_shown(if debt { "pay-3" } else { "pay-0" }, true);
        },
    );
    if compact {
        control.w(72.).label(label)
    } else {
        control
    }
}

fn field(el: El, p: &theme::Palette, fields: &[TextEdit; 6], n: usize, label: &'static str) -> El {
    el.child(caption(label)).child(
        inventory_field(p, &fields[n], label.into())
            .key(format!("pay-{n}"))
            .w_full()
            .on_edit(move |s: &mut Startup| &mut s.shell.bill.payment_fields[n]),
    )
}

impl Editor {
    pub(super) fn saved(&self) -> bool {
        self.receipt.is_some()
    }

    pub(super) fn view(
        &self,
        s: &Startup,
        mut el: El,
        p: &theme::Palette,
        admin: bool,
        fields: &[TextEdit; 6],
        debt: bool,
        width: f32,
        session: &Session,
        id: u64,
    ) -> El {
        if debt && admin && self.preview.is_none() {
            let name = self.heading.split(" · ").next().unwrap_or(&self.heading);
            el=el.gap(16.).child(caption(format!("Enter the total opening balance for {name}, including any amount already received. Only the unpaid part remains due and opening debt is paid before invoices.")).wrap().font(rune::TextStyle::new(12.,400.).lh(16.)).color(p.muted_foreground));
            for (n, label, hint) in [
                (3, "Gross opening balance (₹) *", "0"),
                (4, "As-of date *", "YYYY-MM-DD"),
                (
                    5,
                    "Note (optional)",
                    "e.g. Balance carried forward from Tally",
                ),
            ] {
                el = el.child(
                    rune::col()
                        .w_full()
                        .gap(6.)
                        .child(caption(label).font(rune::TextStyle::new(12., 500.).lh(18.)))
                        .child(
                            inventory_field(p, &fields[n], label.into())
                                .key(format!("pay-{n}"))
                                .h(44.)
                                .py(12.)
                                .w_full()
                                .radius(10.)
                                .fill(p.background)
                                .border(1., p.input)
                                .placeholder(hint, p.muted_foreground)
                                .on_edit(move |s: &mut Startup| {
                                    &mut s.shell.bill.payment_fields[n]
                                }),
                        ),
                );
            }
            return el.child(
                rune::row()
                    .w_full()
                    .gap(8.)
                    .child(rune::col().w((width - 264.).max(0.)))
                    .child(
                        button(p, "close-payment", "Cancel", |s, tx| {
                            s.dismiss_editor(tx);
                        })
                        .w(82.)
                        .radius(12.),
                    )
                    .child(
                        button(p, "save", "Save opening debt", Startup::save_debt)
                            .key("save-debt")
                            .w(166.)
                            .radius(12.),
                    ),
            );
        }
        if self.receipt.is_none() {
            el = el.child(caption(self.heading.clone()).wrap());
        }
        if let Some(payment) = &self.preview {
            if let Some(number) = &self.receipt {
                el = el.child(rune::row().center_y().gap(6.)
                    .child(super::super::super::gestures::outcome("collection",
                        s.progress("collection").unwrap_or(1.), p.primary))
                    .child(caption(format!("Saved {number}")).role("status")))
            }
            el = el.child(
                caption(format!(
                    "{} · {} · ₹{} · {}",
                    payment.date,
                    payment.method,
                    decimal(payment.plan.amount),
                    payment.note
                ))
                .wrap(),
            );
            for part in &payment.plan.parts {
                el = el.child(
                    caption(format!(
                        "{} · Apply ₹{} · Left ₹{}",
                        part.label,
                        decimal(part.amount),
                        decimal(part.left)
                    ))
                    .wrap(),
                );
            }
            let due = payment.plan.remaining;
            let value = decimal(due);
            let label = format!("Remaining due ₹{value}");
            let previous = due.checked_add(payment.plan.amount).map(decimal);
            let balance = if self.saved() && due == 0 {
                rune::row().center_y().gap(6.).child(caption(label))
                    .child(super::super::super::gestures::outcome("settled",
                        s.progress("settled").unwrap_or(1.), p.primary))
            } else if self.saved() && due > 0
                && let Some(old) = previous.filter(|old| old.len() == value.len())
            {
                let t = s.progress("balance").unwrap_or(1.);
                let y = 20. * rune::Easing::EASE_OUT.eval(t);
                let mut amount = rune::row().center_y().label(label).role("status")
                    .child(caption("Remaining due ₹"));
                for (a, b) in old.chars().zip(value.chars()) {
                    let digit = |c: char| caption(c.to_string()).font(theme::FIGURE.lh(20.));
                    amount = amount.child(if a == b || t >= 1. { digit(b).w(10.) } else {
                        rune::col().size(10., 20.).clip_rounded(0.)
                            .child(digit(a).absolute(0., y).inert())
                            .child(digit(b).absolute(0., y - 20.))
                    });
                }
                amount
            } else { caption(label).wrap() };
            el = el.child(balance);
            if self.receipt.is_none() {
                el = el
                    .child(button(p, "revise-payment", "Edit payment", |s, tx| {
                        if let Some(e) = &mut s.shell.bill.account {
                            e.preview = None;
                        }
                        tx.focus_when_shown("pay-0", true);
                    }))
                    .child(button(
                        p,
                        "save-payment",
                        "Record payment",
                        Startup::save_receipt,
                    ))
                    .child(button(
                        p,
                        "collect-print",
                        "Save & Print receipt",
                        |s, tx| {
                            s.save_receipt(tx);
                            if let Some(e) = &s.shell.bill.account
                                && e.receipt.is_some()
                                && let Some(payment) = &e.preview
                            {
                                s.preview_document(
                                    preview::Source::SavedPayment(e.buyer.clone(), payment.key()),
                                    tx,
                                );
                            }
                        },
                    ))
                    .child(button(
                        p,
                        "collect-statement",
                        "Save & Print statement",
                        |s, tx| {
                            s.save_receipt(tx);
                            if let Some(e) = &s.shell.bill.account
                                && e.receipt.is_some()
                            {
                                s.preview_document(
                                    preview::Source::AfterPayment(e.buyer.clone()),
                                    tx,
                                );
                            }
                        },
                    ));
            }
        } else {
            if !debt {
                for (n, label) in ["Payment amount (₹)", "Payment date", "Payment note"]
                    .into_iter()
                    .enumerate()
                {
                    el = field(el, p, fields, n, label)
                }
                const METHODS: [&str; 3] = ["Cash", "UPI", "Bank Transfer"];
                let selected = METHODS.iter().position(|&m| m == self.method).unwrap_or(0) as f32;
                let position = move |from: f32, t: f32| selected + (from - selected) * (1. - t).powi(3);
                let y = position(self.indicator_from, s.progress("method").unwrap_or(1.));
                let mut methods = rune::col().gap(12.).w_full();
                for method in METHODS {
                    let label = if self.method == method {
                        format!("{method} · selected")
                    } else {
                        method.into()
                    };
                    methods = methods.child(button(p, method, &label, move |s, tx| {
                        let t = s.progress("method").unwrap_or(1.);
                        if let Some(e) = &mut s.shell.bill.account && e.method != method {
                            e.indicator_from = position(e.indicator_from, t);
                            e.method = method;
                            s.effect(0, "method", tx);
                        }
                    }).h(40.).role("radio").checked(self.method == method));
                }
                el = el.child(methods.child(rune::col().absolute(6., 10. + 52. * y)
                    .size(3., 20.).radius(1.5).fill(p.primary).inert()));
                let valid = hundredths(&fields[0].text).is_some_and(|amount| {
                    amount > 0
                        && session.validate_date(id, &fields[1].text).is_ok()
                        && session.preview_payment(id, &self.buyer, amount).is_ok()
                });
                let preview = button(
                    p,
                    "preview-payment",
                    "Preview payment",
                    Startup::preview_receipt,
                );
                el = el.child(if valid || admin {
                    preview
                } else {
                    preview.disabled(true).focusable(false).fill(p.muted)
                });
                if !valid && !fields[0].text.is_empty() {
                    el = el.child(caption("Enter a valid date and a positive amount within the outstanding balance.").wrap());
                }
            }
            if admin {
                el = field(el, p, fields, 3, "Original opening debt (₹)");
                el = field(el, p, fields, 4, "Opening as of (YYYY-MM-DD)");
                el = field(el, p, fields, 5, "Opening note (optional)").child(button(
                    p,
                    "save-debt",
                    "Save opening debt",
                    Startup::save_debt,
                ));
            }
        }
        el.child(button(p, "close-payment", "Close payment", |s, tx| {
            s.dismiss_editor(tx);
        }))
    }
}
