use super::*;
use crate::store::inventory::history::Invoice;

pub(super) struct Browser {
    page: usize,
    by_number: bool,
    key: Option<String>,
    pub(super) pending: bool,
    confirm: bool,
}

impl Startup {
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
        self.shell.bill.history_query = TextEdit::new("");
        self.shell.bill.history = Some(Browser {
            page: 0,
            by_number: false,
            key,
            pending,
            confirm: false,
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
            browser.key = None;
            tx.focus_when_shown("history-search", true);
        } else {
            self.shell.bill.history = None;
            tx.focus_when_shown("bill-0", true);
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
        query: &TextEdit,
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
                Ok(invoice) => self.detail(el, p, session, id, invoice),
                Err(_) => el.child(caption("Saved invoice unavailable.")),
            };
        }
        el = el
            .child(caption("Invoice history"))
            .child(caption("Search invoices by number, date, buyer or first item").wrap())
            .child(
                inventory_field(p, query, "Search invoices".into())
                    .key("history-search")
                    .w_full()
                    .on_edit(|s: &mut Startup| {
                        if let Some(h) = &mut s.shell.bill.history {
                            h.page = 0;
                        }
                        &mut s.shell.bill.history_query
                    }),
            )
            .child(button(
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
            ))
            .child(button(
                p,
                "back-bill",
                "Return to draft",
                Startup::close_history,
            ))
            .child(caption(format!("Page {}", self.page + 1)));
        let Ok(rows) = session.invoices(id, &query.text, self.page, self.by_number) else {
            return el.child(caption("Unable to read invoices."));
        };
        if rows.is_empty() {
            el = el.child(caption("No invoices found."));
        }
        let more = rows.first().is_some_and(|row| row.more);
        for row in rows {
            let label = format!(
                "{} · {} · {} · {} · ₹{} · Due ₹{}",
                row.number,
                row.date,
                row.buyer,
                row.first,
                decimal(row.total),
                decimal(row.due)
            );
            el = el.child(button(
                p,
                &format!("open-{}", row.key),
                &label,
                move |s, tx| {
                    if let Some(h) = &mut s.shell.bill.history {
                        h.key = Some(row.key.clone());
                        tx.scroll_to("workspace", 0., 0.);
                        tx.focus_when_shown("back-history", true);
                    }
                },
            ));
        }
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
        h.key = None;
        h.confirm = false;
        h.page = 0;
        self.shell.invoices = session.invoice_count(id).ok();
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown("history-search", true);
        self.feedback("Invoice deleted. Stock and accounts updated.", tx);
    }
}
