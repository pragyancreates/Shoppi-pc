use super::*;
use crate::store::inventory::history::Invoice;

use super::super::super::{control, glass, icons, table_row};
use reports::money;
use rune::{TextStyle, col, row};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Browser {
    page: usize,
    page_query: String,
    by_number: bool,
    key: Option<String>,
    pub(super) pending: bool,
    confirm: bool,
    copying: Option<Arc<()>>,
    copy_status: Option<&'static str>,
}

impl Bill {
    pub(in crate::desktop::startup::shell) fn sync_history_query(&mut self) -> bool {
        // Rune also accesses the editor for focus and selection changes.
        // Only a changed search term invalidates the current page.
        if let Some(browser) = &mut self.history
            && browser.page_query != self.history_query.text.as_str()
        {
            browser.page_query = self.history_query.text.to_string();
            let changed = browser.page != 0;
            browser.page = 0;
            return changed;
        }
        false
    }

    pub(in crate::desktop::startup::shell) fn recent(&mut self) {
        if !self.recovering() {
            self.history = Some(Browser::default());
            self.history_query = TextEdit::new("");
        }
    }
}

impl Startup {
    pub(in crate::desktop::startup) fn start_invoice(&mut self, tx: &mut Tx) {
        let b = &mut self.shell.bill;
        if b.recovering() || b.pending_receipt() {
            return;
        }
        if let Some(browser) = b.history.take() {
            b.parked = browser;
            // The posted receipt belongs to history, never to the next draft.
            b.message.clear();
        }
        self.shell.motion.leave_record();
        b.opening_invoice = true;
        b.invoice_scroll = [0.; 2];
        let blank = !b.saved && b.lines.is_empty() && b.buyer.is_none()
            && b.last.as_ref().is_some_and(|last| last.fields.iter().zip(&b.fields)
                .all(|(value, field)| value == field.text.as_str())
                && last.entry.as_ref().is_some_and(|entry| b.sale.matches_saved(entry)));
        if blank { self.effect("fresh", tx); }
        tx.focus_when_shown("barcode", true);
        tx.scroll_to("billing-body", 0., 0.);
    }

    pub(in crate::desktop::startup::shell) fn view_saved_invoice(
        &mut self,
        key: &str,
        tx: &mut Tx,
    ) {
        self.show_history(Some(key.to_owned()), false, tx);
    }

    pub(super) fn open_history(&mut self, key: Option<String>, tx: &mut Tx) {
        let pending = key.is_some();
        self.show_history(key, pending, tx);
    }

    fn show_history(&mut self, key: Option<String>, pending: bool, tx: &mut Tx) {
        let detail = key.is_some();
        if !detail {
            self.shell.bill.history = Some(std::mem::take(&mut self.shell.bill.parked));
            tx.focus_when_shown("history-search", true);
            return;
        }
        self.shell.bill.history_query = TextEdit::new("");
        self.shell.bill.history = Some(Browser {
            page: 0,
            page_query: String::new(),
            by_number: false,
            key,
            pending,
            confirm: false,
            copying: None,
            copy_status: None,
        });
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown(
            if detail {
                "back-history"
            } else {
                "history-search"
            },
            true,
        );
    }

    pub(super) fn close_history(&mut self, tx: &mut Tx) {
        let Some(browser) = &mut self.shell.bill.history else {
            return;
        };
        tx.scroll_to("workspace", 0., 0.);
        if browser.confirm {
            browser.confirm = false;
            tx.focus_when_shown("back-history", true);
        } else if let Some(key) = &browser.key {
            if browser.pending {
                let Page::Open(session, i, ..) = &self.page else {
                    return;
                };
                if session.acknowledge(self.companies[*i].id, key).is_err() {
                    return self.feedback("Could not confirm receipt.", tx);
                }
                browser.pending = false;
            }
            browser.copy_status = None;
            browser.copying = None;
            browser.key = None;
            tx.focus_when_shown("history-search", true);
        } else {
            tx.focus_when_shown("start-invoice", true);
        }
    }
}

impl Browser {
    pub(super) fn view(
        &self,
        mut el: El,
        p: &theme::Palette,
        session: &Session,
        id: u64,
        s: &Startup,
        width: f32,
    ) -> El {
        if let Some(key) = &self.key {
            el = el.child(button(
                p,
                "back-history",
                "Back to history",
                Startup::close_history,
            ));
            if self.pending {
                el = el.child(caption("Already posted · Do not submit again").wrap());
            }
            return match session.invoice(id, key) {
                Ok(invoice) => self.detail(el, p, session, id, invoice, s.progress("copy")),
                Err(_) => el.child(caption("Saved invoice unavailable.")),
            };
        }
        let query = &s.shell.bill.history_query;
        let wide = width >= 1080.;
        let Ok(rows) = session.invoices(id, &query.text, self.page, self.by_number) else {
            return el.child(caption("Unable to read invoices."));
        };
        let first = if rows.is_empty() {
            0
        } else {
            self.page * 50 + 1
        };
        let last = self.page * 50 + rows.len();
        el = el.gap(24.);
        let range = if let Some(head) = rows.first() {
            format!("Showing {first}–{last} of {} invoices", head.matches)
        } else {
            "No matching invoices".into()
        };
        let callout = if wide { row().center_y() } else { col() };
        let intro = col().gap(4.).w(if wide { width - 262. } else { width - 42. })
            .child(row().center_y().gap(8.).child(rune::icon(&icons::RECEIPT,20.).color(p.primary)).child(caption("Ready to Bill a Customer?").font(TextStyle::new(16., 600.).lh(24.))))
            .child(caption("Fast GST billing with automatic stock deduction, HSN summary, and a print-ready Tally A4 tax invoice.")
                .font(TextStyle::new(12., 400.).lh(16.)).color(p.muted_foreground).wrap());
        el = el.child(
            callout
                .w(width)
                .padding(20.)
                .gap(16.)
                .radius(12.)
                .border(1., p.border)
                .fill(p.card)
                .child(intro)
                .child(
                    glass::primary(
                        button(p, "save", "+   Start New Invoice", Startup::start_invoice)
                            .key("start-invoice")
                            .label("Start New Invoice")
                            .w(204.)
                            .min_h(44.),
                        p,
                    )
                    .radius(10.),
                ),
        );
        let tools = if wide { row().center_y() } else { col() };
        let tools = tools
            .padding(16.)
            .gap(8.)
            .child(
                col()
                    .gap(3.)
                    .w(if wide { width - 680. } else { width - 36. })
                    .child(caption("Recent Invoices").font(TextStyle::new(20., 700.)))
                    .child(
                        caption(format!(
                            "{range}. Open an invoice to view, print or download a PDF."
                        ))
                        .font(TextStyle::new(12., 400.))
                        .color(p.muted_foreground)
                        .wrap(),
                    ),
            )
            .child(
                inventory_field(p, query, "Search invoices".into())
                    .key("history-search")
                    .placeholder(
                        "Search by invoice, date, buyer or item…",
                        p.muted_foreground,
                    )
                    .border(1., p.input)
                    .radius(10.)
                    .w((width - 40.).min(316.))
                    .on_edit(|s: &mut Startup| &mut s.shell.bill.history_query),
            )
            .child(
                button(
                    p,
                    "sort-history",
                    if self.by_number {
                        "Sort by newest"
                    } else {
                        "Sort by number"
                    },
                    |s, tx| {
                        if let Some(h) = &mut s.shell.bill.history {
                            h.by_number = !h.by_number;
                            h.page = 0;
                            tx.focus("history-search", true);
                        }
                    },
                )
                .w(150.),
            )
            .child(button(p, "back-bill", "Return to draft", Startup::start_invoice).w(146.));
        let mut table = glass::card(col().w(width), p).radius(12.).child(tools);
        let labels = [
            "Invoice No.",
            "Date",
            "Customer / Buyer",
            "Items & Model",
            "Taxable",
            "GST",
            "Total Amount",
        ];
        let fractions = [0.14, 0.09, 0.15, 0.25, 0.12, 0.11, 0.14];
        let data = if wide {
            width - 218.
        } else {
            (width - 2.).min(790.)
        };
        if wide {
            table = table.child(
                row()
                    .center_y()
                    .fill(p.accent.alpha(0.7))
                    .child(table_row(
                        p,
                        data,
                        labels,
                        labels.map(String::from),
                        fractions,
                        4,
                        true,
                    ))
                    .child(
                        caption("STATUS                 ACTIONS")
                            .font(TextStyle::new(12., 600.))
                            .color(p.muted_foreground),
                    ),
            );
        }
        if rows.is_empty() {
            table = table.child(caption("No invoices found.").padding(24.));
        }
        let more = rows.first().is_some_and(|row| row.more);
        let can_delete = session
            .shortcut(id, crate::store::Operation::DeleteInvoice)
            .is_ok();
        let can_print = session
            .shortcut(id, crate::store::Operation::Export)
            .is_ok();
        // Lazy virtual rows remove offscreen actions from Tab order. Keep every
        // action addressable while reusing unchanged cells across view commits.
        for row in &rows {
            let version = (id, row, data.to_bits(), wide, can_print, can_delete, std::ptr::from_ref(p));
            let line = rune::memo(format!("invoice-row-{}", row.key), version, || {
                let label = format!(
                    "{} · {} · {} · {} · ₹{} · Due ₹{}",
                    row.number,
                    row.date,
                    row.buyer,
                    row.first,
                    decimal(row.total),
                    decimal(row.due)
                );
                let mut items = row.first.clone();
                if !row.model.is_empty() {
                    items.push_str(&format!("\nModel: {}", row.model));
                }
                if row.lines > 1 {
                    items.push_str(&format!("\n+ {} more", row.lines - 1));
                }
                let status = if row.due == 0 {
                    "Paid"
                } else if row.due == row.total {
                    "Unpaid"
                } else {
                    "Partial"
                };
                let tone = if row.due == 0 {
                    p.primary
                } else {
                    p.destructive
                };
                let mut buyer = row.buyer.replacen(" · ", "\n", 1);
                if !row.phone.is_empty() && !buyer.contains(&row.phone) {
                    buyer.push_str(&format!("\n{}", row.phone));
                }
                let [central, state, integrated] = row.tax_parts;
                let tax = if integrated > 0 {
                    format!("₹{}\nIGST", money(integrated))
                } else if central > 0 || state > 0 {
                    format!(
                        "₹{}\nCGST {}\nSGST {}",
                        money(row.gst),
                        money(central),
                        money(state)
                    )
                } else {
                    format!("₹{}", money(row.gst))
                };
                let cells = table_row(
                    p,
                    data,
                    labels,
                    [
                        row.number.clone(),
                        row.date.clone(),
                        buyer,
                        items,
                        format!("₹{}", money(row.taxable)),
                        tax,
                        if row.due > 0 {
                            format!("₹{}\n₹{} due", money(row.total), money(row.due))
                        } else {
                            format!("₹{}", money(row.total))
                        },
                    ],
                    fractions,
                    4,
                    false,
                );
                let line = if wide { rune::row().center_y() } else { col() };
                let print_key = row.key.clone();
                let delete_key = row.key.clone();
                let open_key = row.key.clone();
                let open = control(p, &format!("open-{}", row.key), "View", move |s, tx| {
                    if let Some(h) = &mut s.shell.bill.history {
                        h.key = Some(open_key.clone());
                        tx.scroll_to("workspace", 0., 0.);
                        tx.focus_when_shown("back-history", true);
                    }
                })
                .size(36., 36.)
                .radius(18.)
                .center()
                .hover(p.muted)
                .help("View invoice")
                .child(rune::icon(&icons::BOOK, 16.).color(p.primary))
                .label(label);
                let mut actions = rune::row().gap(6.).center_y().child(open);
                if can_print {
                    actions = actions.child(
                        control(
                            p,
                            &format!("print-{print_key}"),
                            "Preview and print invoice",
                            move |s, tx| {
                                if let Some(h) = &mut s.shell.bill.history {
                                    h.key = Some(print_key.clone());
                                    s.preview_document(preview::Source::Invoice(print_key.clone()), tx);
                                }
                            },
                        )
                        .size(36., 36.)
                        .center()
                        .hover(p.muted)
                        .radius(18.)
                        .child(rune::icon(&icons::PRINT, 16.).color(p.foreground)),
                    );
                }
                if can_delete {
                    actions = actions.child(
                        control(
                            p,
                            &format!("delete-{delete_key}"),
                            "Review invoice deletion",
                            move |s, tx| {
                                if let Some(h) = &mut s.shell.bill.history {
                                    h.key = Some(delete_key.clone());
                                    h.confirm = true;
                                    tx.focus_when_shown("cancel-delete", true);
                                    tx.scroll_center("cancel-delete");
                                }
                            },
                        )
                        .size(36., 36.)
                        .center()
                        .hover(p.muted)
                        .radius(18.)
                        .child(rune::icon(&icons::ARCHIVE, 16.).color(p.muted_foreground)),
                    );
                }
                line.hover(p.muted.alpha(0.5)).child(cells).child(
                        rune::row()
                            .gap(6.)
                            .center_y()
                            .child(
                                caption(status.to_uppercase())
                                    .w(68.)
                                    .px(7.)
                                    .py(4.)
                                    .radius(14.)
                                    .font(TextStyle::new(11., 600.).mono())
                                    .fill(tone.alpha(0.10))
                                    .color(tone),
                            )
                            .child(actions),
                    )
            });
            table = table.child(col().w_full().h(1.).fill(p.border)).child(line);
        }
        el = el
            .child(table)
            .child(caption(format!("Page {}", self.page + 1)));
        for (show, page, label) in [
            (self.page > 0, self.page.saturating_sub(1), "Previous page"),
            (more, self.page + 1, "Next page"),
        ] {
            if show {
                el = el.child(button(p, label, label, move |s, tx| {
                    if let Some(h) = &mut s.shell.bill.history {
                        h.page = page;
                        tx.scroll_to("workspace", 0., 0.);
                        tx.focus("history-search", true);
                    }
                }));
            }
        }
        el
    }

    fn detail(
        &self,
        mut el: El,
        p: &theme::Palette,
        session: &Session,
        id: u64,
        invoice: Invoice,
        copy_progress: Option<f32>,
    ) -> El {
        let h = invoice.header;
        el = el
            .child(caption(format!("Saved invoice {} · {}", h.number, h.date)).wrap())
            .child(
                caption(format!(
                    "{} · Supply {} · Cashier {}",
                    h.buyer, invoice.supply, invoice.cashier
                ))
                .wrap(),
            );
        for (index, row) in invoice.lines.iter().enumerate() {
            let item = &row.product;
            let mut parts = vec![format!("{}. {}", index + 1, item.name)];
            for value in [&item.model, &item.code, &row.note] {
                if !value.is_empty() {
                    parts.push(value.clone());
                }
            }
            parts.push(format!(
                "{} × ₹{} · GST {}%",
                row.units,
                decimal(item.price),
                decimal(item.gst)
            ));
            if let Some(off) = row.discount {
                parts.push(format!("Discount {}%", decimal(off)));
            }
            if !row.serials.is_empty() {
                parts.push(format!("Serials: {}", row.serials.join(", ")));
            }
            let label = parts.join(" · ");
            el = el.child(caption(label.clone()).label(label).wrap());
        }
        let [base, cgst, sgst, igst] = invoice.tax.map(decimal);
        el = el
            .child(
                caption(format!(
                    "Taxable ₹{base} · CGST ₹{cgst} · SGST ₹{sgst} · IGST ₹{igst}"
                ))
                .wrap(),
            )
            .child(
                caption(format!(
                    "{} · Total ₹{} · Collected ₹{} · Due ₹{}",
                    invoice.payment,
                    decimal(h.total),
                    decimal(h.total - h.due),
                    decimal(h.due)
                ))
                .wrap(),
            );
        el = el.child(preview::open(
            p,
            preview::Source::Invoice(h.key.clone()),
            "Preview, PDF & print",
        ));
        let number = h.number.clone();
        let label = "Copy invoice number";
        let sheets = super::super::super::gestures::sheets(copy_progress.unwrap_or(1.), p.primary);
        let copy = control(p, "copy-invoice", label, move |s, tx| {
            s.copy_invoice_number(number.clone(), tx);
        })
        .w(236.).radius(10.).hover(p.muted)
        .child(row().center_y().gap(8.).padding(10.).child(sheets).child(caption(label)));
        // Reserve the live region so feedback never moves the button or the invoice.
        let mut status = col().min_h(24.);
        if let Some(message) = self.copy_status {
            status = status.child(caption(message).role("status").label(message).wrap());
        }
        el = el.child(col().child(copy).child(status));
        if self.pending
            || session
                .shortcut(id, crate::store::Operation::DeleteInvoice)
                .is_err()
        {
            return el;
        }
        if self.confirm {
            el.child(
                caption(format!(
                    "Delete {} and reverse stock and accounting?",
                    h.number
                ))
                .wrap(),
            )
            .child(button(
                p,
                "cancel-delete",
                "Cancel deletion",
                Startup::close_history,
            ))
            .child(button(
                p,
                "confirm-delete",
                "Confirm deletion",
                Startup::delete_sale,
            ))
        } else {
            el.child(button(p, "delete-invoice", "Delete invoice", |s, tx| {
                if let Some(h) = &mut s.shell.bill.history {
                    h.confirm = true;
                    tx.focus_when_shown("cancel-delete", true);
                    tx.scroll_center("cancel-delete");
                }
            }))
        }
    }
}

impl Startup {
    fn copy_invoice_number(&mut self, number: String, tx: &mut Tx) {
        let Some(browser) = self.shell.bill.history.as_mut() else { return };
        let request = Arc::new(());
        browser.copying = Some(request.clone());
        browser.copy_status = None;
        self.shell.motion.stop_gesture();
        // Native replay uses an isolated clipboard outcome on hosted runners.
        if let Some(result) = super::super::super::replay_outcome("copy") {
            self.finish_copy(request, result == "accepted", tx);
            return;
        }
        tx.copy_then(number, move |s: &mut Startup, result, tx| {
            s.finish_copy(request, result.is_ok(), tx);
        });
    }

    fn finish_copy(&mut self, request: Arc<()>, accepted: bool, tx: &mut Tx) {
        // Ignore superseded writes and callbacks from a closed invoice or session.
        let Some(browser) = self.shell.bill.history.as_mut() else { return };
        if !browser.copying.as_ref().is_some_and(|id| Arc::ptr_eq(id, &request)) {
            return;
        }
        browser.copying = None;
        browser.copy_status = Some(if accepted {
            "Invoice number copied."
        } else {
            "Could not copy invoice number."
        });
        if accepted {
            self.animate("copy", tx);
        }
    }

    fn delete_sale(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let Some(h) = &mut self.shell.bill.history else {
            return;
        };
        let Some(key) = h.key.as_deref().filter(|_| h.confirm && !h.pending) else {
            return;
        };
        let id = self.companies[*i].id;
        if session.delete_invoice(id, key).is_err() {
            return self.feedback("Deletion failed. Check allocations and import status.", tx);
        }
        h.copy_status = None;
        h.copying = None;
        h.key = None;
        h.confirm = false;
        if h.page > 0
            && session
                .invoices(id, &self.shell.bill.history_query.text, h.page, h.by_number)
                .is_ok_and(|rows| rows.is_empty())
        {
            h.page -= 1;
        }
        self.shell.invoices = session.invoice_count(id).ok();
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown("history-search", true);
        self.feedback("Invoice deleted. Stock and accounts updated.", tx);
    }
}

#[test]
fn invoice_copy_waits_for_one_host_result_and_ignores_closed_details() {
    let mut state = Startup::launch(Ok(vec![]));
    state.animations = true;
    state.shell.bill.recent();
    let mut rt = rune::Runtime::new(state, |_, _| rune::col(), (320., 200.), rune::Env::new(false, 1.));
    rt.frame(0.);
    let status = |s: &Startup| s.shell.bill.history.as_ref().unwrap().copy_status;
    for accepted in [false, true] {
        rt.update(|s, tx| s.copy_invoice_number("INV/42".into(), tx));
        let write = rt.take_copy_request().unwrap();
        assert_eq!(write.content().text(), "INV/42");
        assert!(rt.take_copy_request().is_none());
        assert!(status(&rt.state).is_none());
        assert!(rt.state.progress("copy").is_none());
        let result = if accepted { Ok(()) } else { Err(rune::CopyError::Failed("denied".into())) };
        assert!(rt.complete_copy(write.id().unwrap(), result));
        rt.frame(0.01);
        assert_eq!(rt.state.progress("copy").is_some(), accepted);
        let expected = if accepted { "Invoice number copied." } else { "Could not copy invoice number." };
        assert_eq!(status(&rt.state).unwrap(), expected);
    }
    rt.update(|s, tx| s.copy_invoice_number("INV/43".into(), tx));
    let id = rt.take_copy_request().unwrap().id().unwrap();
    rt.state.shell.bill.recent();
    assert!(rt.complete_copy(id, Ok(())));
    rt.frame(0.02);
    assert!(status(&rt.state).is_none());
    assert!(rt.state.progress("copy").is_none());
}
