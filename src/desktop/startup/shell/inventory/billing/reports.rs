use super::*;
use crate::store::{
    Operation,
    inventory::{
        Customer,
        accounts::{Book, TYPES},
    },
};
use rune::{TextStyle as Font, col, row};

#[derive(Default)]
pub(super) struct Directory {
    pub page: usize,
    pub outstanding: bool,
    activity: usize,
    pub drawer: String,
    expanded: String,
    history: usize,
    confirm: String,
}

impl Directory {
    pub fn reset(&mut self) {
        *self = Self {
            outstanding: self.outstanding,
            activity: self.activity,
            ..Self::default()
        };
    }

    pub fn controls(&self, el: El, p: &theme::Palette, page: usize, len: usize) -> El {
        pages(el, p, page, len, "Customers", |s, tx, n| {
            let d = &mut s.shell.bill.directory;
            d.reset();
            d.page = n;
            tx.focus("bill-0", true);
            tx.scroll_to("workspace", 0., 0.);
        })
    }
}

fn pages(
    mut el: El,
    p: &theme::Palette,
    page: usize,
    len: usize,
    name: &'static str,
    change: impl Fn(&mut Startup, &mut Tx, usize) + Clone + 'static,
) -> El {
    el = el.child(caption(format!(
        "{name} · {len} {} · Page {} of {}",
        if len == 1 { "result" } else { "results" },
        page + 1,
        len.div_ceil(25).max(1)
    )));
    for (show, n, label) in [
        (page > 0, page.saturating_sub(1), "Previous"),
        ((page + 1) * 25 < len, page + 1, "Next"),
    ] {
        if show {
            let go = change.clone();
            let label = format!("{label} {name} page");
            el = el.child(button(p, &label, &label, move |s, tx| go(s, tx, n)));
        }
    }
    el
}

use super::super::super::{glass, table_row};

pub(super) fn identity(c: &Customer) -> String {
    let suffix =
        c.id.chars()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>();
    [&c.name, &c.phone, &c.village, &c.contact.gstin, &suffix]
        .into_iter()
        .map(String::as_str)
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn receive(p: &theme::Palette, c: &Customer, compact: bool) -> El {
    payment::customer(p, c, compact, false)
}

const TAB_WIDTH: [f32; 4] = [52., 104., 122., 68.];

fn category_pose(s: &Startup) -> (f32, f32) {
    let n = s.shell.bill.directory.activity;
    let x = TAB_WIDTH[..n].iter().sum::<f32>() + n as f32 * 6.;
    let (left, width) = s.shell.category_from;
    let t = s.progress("category").unwrap_or(1.);
    let k = t * t * (3. - 2. * t);
    (left + (x - left) * k, width + (TAB_WIDTH[n] - width) * k)
}

pub(super) fn directory(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let b = &s.shell.bill;
    let d = &b.directory;
    let ledgers = s.shell.current.slug == "ledgers";
    let Ok(result) = session.customer_page(id, &b.fields[0].text,
        Some((d.page, ledgers)), if ledgers { d.activity } else { 0 }, d.outstanding) else {
        return el.child(caption("Cannot load customers."));
    };
    let wide = width >= 1120.;
    let mut tabs_bar = row().gap(6.).center_y();
    let mut tools = if wide || (!ledgers && width >= 720.) {
        row().center_y()
    } else {
        col()
    };
    if ledgers {
        let tabs = ["All", "Sales only", "Receipt only", "Both"];
        for (n, label) in tabs.into_iter().enumerate() {
            let tab = button(
                p,
                if d.activity == n { "save" } else { "activity" },
                label,
                move |s, tx| {
                    if wide && s.shell.bill.directory.activity != n {
                        s.shell.category_from = category_pose(s);
                        s.effect("category", tx);
                    }
                    let dir = &mut s.shell.bill.directory;
                    dir.activity = n;
                    dir.reset();
                    tx.focus("bill-0", true);
                },
            )
            .key(format!("activity-filter-{n}"))
            .w(TAB_WIDTH[n])
            .px(8.)
            .py(5.)
            .min_h(32.);
            if wide {
                tabs_bar = tabs_bar.child(tab);
            } else {
                tools = tools.child(tab);
            }
        }
    }
    if wide && ledgers {
        if s.progress("category").is_some() {
            let (x, w) = category_pose(s);
            tabs_bar = tabs_bar.child(col().size(w, 2.).fill(p.primary).absolute(x, 34.).inert());
        }
        tools = tools.child(tabs_bar.absolute(width - 552., 18.));
    }
    let original_len = result.matches;
    if wide && !ledgers {
        tools=tools.child(col().w(width-590.).gap(3.)
         .child(caption(format!("Customers ({original_len})")).font(Font::new(16.,600.)))
         .child(caption("Click any purchase history button to view the complete transaction history and invoices.").font(Font::new(12.,400.)).color(p.muted_foreground).wrap()));
    }
    tools = tools.gap(12.).child(
        inventory_field(p, &b.fields[0], "Find customer".into())
            .key("bill-0")
            .w((width - 32.).min(if ledgers { 288. } else { 384. }))
            .h(if ledgers { 44. } else { 36. })
            .py(if ledgers { 12. } else { 8. })
            .border(1., p.input)
            .radius(10.)
            .placeholder(
                if ledgers {
                    "Search name or phone…"
                } else {
                    "Search customer name, phone, village…"
                },
                p.muted_foreground,
            )
            .on_edit(|s: &mut Startup| {
                s.shell.bill.directory.reset();
                &mut s.shell.bill.fields[0]
            }),
    );
    if ledgers {
        let count = result.debt_count;
        let Ok(total) = i64::try_from(result.debt) else {
            return el.child(caption("Outstanding total too large."));
        };
        let summary = if wide { row() } else { col() };
        el = el.child(summary.gap(12.)
            .child(caption("Imported history is shown for reference. Only new credit sales, receipts, and opening debt affect the debt total.")
                .w(if wide { width-198. } else { width }).wrap().color(p.muted_foreground))
            .child(col().px(12.).py(6.).gap(1.).w(width.min(186.)).radius(12.).fill(p.card.alpha(0.66))
                .child(caption("TOTAL OUTSTANDING").font(rune::TextStyle::new(11., 500.)).color(p.muted_foreground))
                .child(caption(format!("₹{}", money(total))).font(rune::TextStyle::new(18., 600.).mono()).wrap())
                .child(caption(format!("{count} {} with debt", if count == 1 { "customer" } else { "customers" })))));
        let debt_filter = button(
            p,
            "filter-debt",
            if d.outstanding {
                "With debt only ✓"
            } else {
                "With debt only"
            },
            |s, tx| {
                let d = &mut s.shell.bill.directory;
                d.outstanding = !d.outstanding;
                d.reset();
                tx.focus("bill-0", true);
            },
        )
        .w(148.)
        .px(4.)
        .py(4.)
        .min_h(32.);
        tools = tools.child(if wide {
            debt_filter.absolute(width - 162., 18.)
        } else {
            debt_filter
        });

    } else {
        tools =
            tools.child(button(p, "new-customer", "New customer", Startup::new_customer).w(162.));
    }
    let len = result.matches;
    let page = d.page.min(len.saturating_sub(1) / 25);
    let tools = tools.w(width).padding(if ledgers { 12. } else { 16. });
    let mut table = glass::card(col().w(width), p).radius(12.);
    if ledgers {
        el = el.gap(20.).child(glass::card(tools, p).radius(14.)).child(
            caption(format!(
                "Showing {}–{} of {len}",
                (page * 25 + 1).min(len),
                ((page + 1) * 25).min(len)
            ))
            .font(Font::new(12., 400.))
            .color(p.muted_foreground),
        );
    } else {
        table = table.child(tools.label(format!("{len} customers")));
    }
    let data = if wide {
        width - if ledgers { 54. } else { 278. }
    } else {
        (width - 2.).min(790.)
    };
    let labels = [
        "Customer name",
        "Phone / Contact",
        "Location / Address",
        "Invoices count",
        "Total purchases (₹)",
        "Ledger balance",
    ];
    let shares = [0.20, 0.15, 0.20, 0.13, 0.17, 0.15];
    let accounts = ["Name / Phone", "Sales", "Receipts", "Debt"];
    let columns = [0.42, 0.24, 0.20, 0.14];
    if wide {
        let header = if ledgers {
            table_row(
                p,
                data,
                accounts,
                accounts.map(String::from),
                columns,
                1,
                true,
            )
        } else {
            table_row(p, data, labels, labels.map(String::from), shares, 3, true)
        };
        table = table.child(
            row()
                .center_y()
                .w_full()
                .fill(p.muted.alpha(0.5))
                .child(header)
                .child(caption(if ledgers { "" } else { "Actions" })),
        );
    }
    if len == 0 {
        table = table.child(caption("No customers found.").padding(20.));
    }
    for c in result.rows {
        let key = c.id.clone();
        let open = d.expanded == key;
        let cells = if ledgers {
            table_row(
                p,
                data,
                accounts,
                [
                    format!(
                        "{}\n{}",
                        c.name,
                        if c.phone.is_empty() {
                            "No phone"
                        } else {
                            &c.phone
                        }
                    ),
                    format!("{} · ₹{}", c.count, money(c.total)),
                    format!("{} · ₹{}", c.receipt_count, money(c.receipts)),
                    format!("₹{}", money(c.due)),
                ],
                columns,
                1,
                false,
            )
        } else {
            table_row(
                p,
                data,
                labels,
                [
                    c.name.clone(),
                    match (c.phone.is_empty(), c.contact.email.is_empty()) {
                        (true, true) => "—".to_owned(),
                        _ => format!("{}\n{}", c.phone, c.contact.email)
                            .trim()
                            .to_owned(),
                    },
                    format!("{}\n{}", c.village, c.contact.address)
                        .trim()
                        .to_owned(),
                    format!("{} Orders", c.count),
                    format!("₹{}", money(c.total)),
                    if c.opening_due > 0 {
                        format!("{}\nOpening due ₹{}", balance(c.due), money(c.opening_due))
                    } else {
                        balance(c.due)
                    },
                ],
                shares,
                3,
                false,
            )
        };
        let line = if wide { row().center_y() } else { col() };
        let detail = open.then(|| ledger(p, session, id, &c, d, ledgers, width - 36.));
        let name = c.name.clone();
        let mut actions = row().gap(4.).center_y();
        if !ledgers {
            let info = identity(&c);
            let payment = receive(p, &c, true);
            let edit = super::super::action(
                p,
                &format!("edit-{key}"),
                &format!("Edit {info}"),
                move |s, tx| {
                    let b = &mut s.shell.bill;
                    b.profile = Some(c.id.clone());
                    let a = &c.contact;
                    b.details = [&a.email, &a.address, &a.state, &a.postal, &a.gstin]
                        .map(|v| TextEdit::new(v));
                    b.contact = [&c.name, &c.phone, &c.village].map(|v| TextEdit::new(v));
                    tx.focus_when_shown("contact-0", true);
                },
            );
            actions = actions.child(edit).child(payment);
        }
        let toggle = key.clone();
        let control = super::super::super::control(
            p,
            &format!("ledger-{key}"),
            if open { "Collapse" } else { "Ledger" },
            move |s, tx| {
                let d = &mut s.shell.bill.directory;
                d.expanded = if open { String::new() } else { toggle.clone() };
                d.confirm.clear();
                d.history = 0;
                tx.focus_when_shown(format!("ledger-{toggle}"), true);
            },
        )
        .size(if ledgers { 30. } else { 64. }, 30.)
        .center()
        .radius(15.)
        .border(1., p.border)
        .fill(p.card)
        .hover(p.muted);
        let control = if ledgers && !open {
            control.child(rune::icon(&super::super::super::icons::DOWN, 16.).color(p.foreground))
        } else {
            control.child(
                caption(if ledgers {
                    "⌃"
                } else if open {
                    "Collapse"
                } else {
                    "Ledger"
                })
                .font(Font::new(12., 500.)),
            )
        };
        let control = control.label(format!(
            "{} ledger · {}",
            if open { "Collapse" } else { "Expand" },
            name
        ));
        actions = actions.child(control);
        if !ledgers && !open {
            let buyer = key.clone();
            actions = actions.child(
                super::super::super::control(
                    p,
                    &format!("history-{key}"),
                    &format!("Purchase History · {name}"),
                    move |s, tx| {
                        s.shell.bill.directory.drawer = buyer.clone();
                        tx.focus_when_shown("close-dialog", true);
                    },
                )
                .w(88.)
                .min_h(36.)
                .radius(10.)
                .center()
                .hover(p.muted)
                .child(
                    caption("Purchases")
                        .font(Font::new(12., 500.))
                        .color(p.muted_foreground),
                ),
            );
        }
        let mut line = line
            .min_h(if ledgers { 52. } else { 68. })
            .child(cells)
            .hover(p.muted.alpha(0.4));
        if open {
            line = line.fill(p.muted.alpha(0.25));
        }
        table = table
            .child(col().w_full().h(1.).fill(p.border))
            .child(line.child(actions));
        if let Some(detail) = detail {
            table = table.child(detail);
        }
        if !ledgers && open {
            table = table.child(
                button(
                    p,
                    &format!("history-{key}"),
                    "Purchase History",
                    move |s, tx| {
                        s.shell.bill.directory.drawer = key.clone();
                        tx.focus_when_shown("close-dialog", true);
                    },
                )
                .w(166.)
                .label(format!("Purchase History · {}", name)),
            );
        }
    }
    d.controls(el.child(table), p, page, len)
}

pub(super) fn purchases(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let b = &s.shell.bill;
    let key = &b.directory.drawer;
    let Some(c) = session
        .customers(id, &b.fields[0].text)
        .ok()
        .and_then(|rows| rows.into_iter().find(|r| r.id == *key))
    else {
        return el.child(caption("Customer unavailable."));
    };
    el = el
        .gap(12.)
        .child(
            col()
                .w(width - 24.)
                .gap(4.)
                .child(caption(c.name.clone()).font(Font::new(20., 700.)).wrap())
                .child(
                    caption("Customer Profile & Purchase Transaction History")
                        .font(Font::new(12., 400.))
                        .color(p.muted_foreground)
                        .wrap(),
                ),
        )
        .child(col().h(1.).w_full().fill(p.border))
        .child(col().h(2.));
    let pair = || if width >= 520. { row() } else { col() }.gap(12.);
    let card = |label: &'static str, value: String| {
        col()
            .gap(5.)
            .padding(12.)
            .radius(12.)
            .border(1., p.border)
            .w(if width >= 520. {
                (width - 12.) / 2.
            } else {
                width
            })
            .child(
                caption(label)
                    .color(p.muted_foreground)
                    .font(rune::TextStyle::new(12., 400.)),
            )
            .child(
                caption(if value.trim().is_empty() {
                    "—".to_string()
                } else {
                    value
                })
                .wrap(),
            )
    };
    el = el
        .child(
            pair()
                .child(card(
                    "Contact Phone:",
                    format!("{}  {}", c.phone, c.contact.email),
                ))
                .child(card(
                    "GSTIN / Status:",
                    if c.contact.gstin.is_empty() {
                        "Unregistered consumer".into()
                    } else {
                        c.contact.gstin.clone()
                    },
                )),
        )
        .child(
            pair()
                .child(card(
                    "Address",
                    format!(
                        "{} {} {} {}",
                        c.village, c.contact.address, c.contact.state, c.contact.postal
                    ),
                ))
                .child(card("Current Outstanding Balance", balance(c.due))),
        );
    let mut actions = (if width >= 610. { row() } else { col() })
        .gap(8.)
        .child(payment::receive_button(p, &c))
        .child(preview::open(p, preview::Source::Statement(c.id.clone()), "Statement").w(116.));
    if session.shortcut(id, Operation::EditOpeningDebt).is_ok() {
        actions = actions.child(payment::customer(p, &c, false, true).w(168.));
    }
    el = el
        .child(
            actions.child(
                button(p, "show-ledger", "View ledger", move |s, tx| {
                    let d = &mut s.shell.bill.directory;
                    d.expanded = std::mem::take(&mut d.drawer);
                    d.history = 0;
                    d.confirm.clear();
                    tx.focus_when_shown(format!("ledger-{}", d.expanded), true);
                })
                .w(126.),
            ),
        )
        .child(
            caption(format!(
                "Purchase History  ({} invoices)                Total Lifetime Spend ₹{}",
                c.count,
                money(c.total)
            ))
            .wrap(),
        );
    let Ok(rows) = session.ledger(id, key) else {
        return el.child(caption("History unavailable."));
    };
    if c.count == 0 {
        el = el.child(caption("No purchases yet."));
    }
    for v in rows {
        let amounts = if v.kind == "Sales" {
            format!("Total ₹{}   ·   Due ₹{}", money(v.debit), money(v.due))
        } else {
            format!("Received ₹{}", money(v.credit))
        };
        el = el.child(
            col()
                .w_full()
                .gap(8.)
                .padding(16.)
                .radius(12.)
                .border(1., p.border)
                .child(
                    (if width >= 510. { row() } else { col() })
                        .child(
                            caption(format!("{}   {}   ·   {}", v.kind, v.number, v.date))
                                .w(if width >= 510. {
                                    width - 240.
                                } else {
                                    width - 32.
                                })
                                .font(Font::new(12., 600.).mono())
                                .color(p.primary)
                                .wrap(),
                        )
                        .child(
                            caption(amounts)
                                .font(Font::new(13., 600.).mono())
                                .w((width - 32.).min(204.))
                                .align(rune::Align::End)
                                .wrap(),
                        ),
                )
                .child(
                    caption(v.detail)
                        .wrap()
                        .padding(8.)
                        .fill(p.muted)
                        .radius(8.),
                ),
        );
    }
    el
}

pub(super) fn ledger(
    p: &theme::Palette,
    session: &Session,
    id: u64,
    c: &Customer,
    d: &Directory,
    dedicated: bool,
    width: f32,
) -> El {
    let mut el = col()
        .gap(8.)
        .padding(16.)
        .w_full()
        .fill(p.muted.alpha(0.30));
    let Ok(history) = session.ledger_page(id, &c.id, d.history, dedicated && c.due > 0) else {
        return el.child(caption("Ledger unavailable."));
    };
    if dedicated {
        let mut actions = if width >= 540. {
            row().center_y()
        } else {
            col()
        }
        .gap(8.);
        let receive = payment::receive_button(p, c);
        actions = actions.child(if c.due > 0 {
            glass::primary(receive, p)
        } else {
            receive
        });
        if session.shortcut(id, Operation::EditOpeningDebt).is_ok() {
            actions = actions.child(payment::customer(p, c, false, true).w(162.).radius(10.));
        }
        actions = actions.child(
            preview::open(p, preview::Source::Statement(c.id.clone()), "Statement")
                .w(122.)
                .radius(10.)
                .label("Preview customer statement"),
        );
        if c.due > 0 {
            let mut debt = glass::card(col().padding(16.).gap(12.).w_full(), p)
                .radius(12.)
                .child(
                    caption("Outstanding debt")
                        .label("Outstanding bills")
                        .font(Font::new(14., 600.)),
                );
            if c.opening_due > 0 {
                debt = debt.child(
                    col()
                        .w_full()
                        .padding(12.)
                        .radius(10.)
                        .border(1., p.border)
                        .fill(p.muted.alpha(0.40))
                        .child(
                            caption(format!("Opening debt   ·   ₹{}", money(c.opening_due)))
                                .font(Font::new(12., 600.).mono()),
                        )
                        .child(
                            caption(format!("{}   {}", c.as_of, c.note))
                                .wrap()
                                .font(Font::new(11., 400.))
                                .color(p.muted_foreground),
                        ),
                );
            }
            for v in &history.outstanding {
                let entry = if width >= 720. {
                    row().center_y()
                } else {
                    col()
                };
                debt = debt
                    .child(
                        entry
                            .gap(8.)
                            .child(
                                caption(format!("{}\n{}", v.number, v.date))
                                    .font(Font::new(12., 500.).mono())
                                    .w(if width >= 720. {
                                        width - 440.
                                    } else {
                                        width - 40.
                                    })
                                    .wrap(),
                            )
                            .child(
                                caption(format!(
                                    "Total ₹{}    Paid ₹{}    Due ₹{}",
                                    money(v.debit),
                                    money(v.debit - v.due),
                                    money(v.due)
                                ))
                                .w((width - 40.).min(396.))
                                .align(rune::Align::End)
                                .font(Font::new(12., 600.).mono())
                                .wrap(),
                            ),
                    )
                    .child(col().w_full().h(1.).fill(p.border));
            }
            el=el.child(debt.child(actions).child(col().w_full().h(1.).fill(p.border))
                .child(caption(format!("TOTAL DEBT     ₹{}",money(c.due))).w_full().align(rune::Align::End).font(Font::new(14.,600.).mono()))
                .child(caption("Imported history is shown for reference. Only new credit sales, receipts, and opening debt affect the debt total.").font(Font::new(11.,400.)).wrap().color(p.muted_foreground)));
        } else {
            let line = if width >= 740. {
                row().center_y()
            } else {
                col()
            };
            el = el.child(
                line.gap(12.)
                    .child(caption("No outstanding debt.").color(p.muted_foreground))
                    .child(actions),
            );
        }
    } else {
        if c.opening != 0 || !c.as_of.is_empty() {
            el = el.child(
                caption(format!(
                    "Opening debt · ₹{} · {} · {}",
                    decimal(c.opening),
                    c.as_of,
                    c.note
                ))
                .wrap(),
            );
        }
        el = el.child(caption(format!("Balance {}", balance(c.due))));
    }
    let outer = el;
    let width = width - 34.;
    let mut el = glass::card(col().padding(16.).w_full().gap(6.), p)
        .radius(12.)
        .child(
            caption(format!("History ({})", history.matches))
                .font(Font::new(14., 600.))
                .label("Transaction history"),
        );
    let page = d.history.min(history.matches.saturating_sub(1) / 25);
    let admin = session.shortcut(id, Operation::ReverseReceipt).is_ok();
    let labels = [
        "Date",
        "Type",
        "Voucher No",
        "Particulars",
        "Amount",
        "Status / Due",
    ];
    let fractions = [0.13, 0.10, 0.16, 0.29, 0.16, 0.16];
    if width >= 794. {
        el = el.child(table_row(
            p,
            width,
            labels,
            labels.map(String::from),
            fractions,
            4,
            true,
        ));
    }
    for v in &history.rows {
        let sale = v.kind == "Sales";
        let status = if !sale {
            "Received".to_owned()
        } else if v.due == 0 {
            "Paid".to_owned()
        } else {
            format!("Due ₹{}", money(v.due))
        };
        el = el.child(table_row(
            p,
            width,
            labels,
            [
                v.date.clone(),
                v.kind.clone(),
                v.number.clone(),
                format!("{} {}", v.detail, v.method),
                format!("₹{}", money(v.debit.max(v.credit))),
                status,
            ],
            fractions,
            4,
            false,
        ));
        if sale {
            continue;
        }
        for a in &v.parts {
            el = el.child(
                caption(format!(
                    "{} · ₹{} · Left ₹{}",
                    a.label,
                    decimal(a.amount),
                    decimal(a.left)
                ))
                .wrap(),
            );
        }
        let mut receipt_actions = if width >= 520. {
            row().gap(8.)
        } else {
            col().gap(6.)
        };
        let receipt = v.key.clone();
        let focus = format!("ledger-{}", c.id);
        if admin && d.confirm == receipt {
            let back = focus.clone();
            el = el
                .child(caption(format!("Restore dues for {}?", v.number)))
                .child(button(
                    p,
                    "cancel-reverse",
                    "Cancel reversal",
                    move |s, tx| {
                        s.shell.bill.directory.confirm.clear();
                        tx.focus_when_shown(back.clone(), true);
                    },
                ))
                .child(button(p, "reverse", "Confirm reversal", move |s, tx| {
                    let Page::Open(session, i, ..) = &s.page else {
                        return;
                    };
                    if session
                        .reverse_payment(s.companies[*i].id, &receipt)
                        .is_err()
                    {
                        return s.feedback(
                            "Cannot reverse this receipt. Check permissions and allocations.",
                            tx,
                        );
                    }
                    s.shell.bill.directory.confirm.clear();
                    tx.focus_when_shown(focus.clone(), true);
                    s.feedback("Receipt reversed. Dues restored.", tx);
                }));
        } else if admin {
            receipt_actions = receipt_actions.child(
                button(
                    p,
                    &format!("reverse-{receipt}"),
                    &format!("Reverse {}", v.number),
                    move |s, tx| {
                        s.shell.bill.directory.confirm = receipt.clone();
                        tx.focus_when_shown("cancel-reverse", true);
                        tx.scroll_center("cancel-reverse");
                    },
                )
                .w(232.),
            );
        }
        el = el.child(
            receipt_actions.child(
                preview::open(
                    p,
                    preview::Source::Receipt(c.id.clone(), v.key.clone()),
                    "Print receipt",
                )
                .w(164.)
                .label(format!("Preview {}", v.number)),
            ),
        );
    }
    if !dedicated {
        el = el.child(preview::open(
            p,
            preview::Source::Statement(c.id.clone()),
            "Preview customer statement",
        ));
    }
    let focus = format!("ledger-{}", c.id);
    pages(
        outer.child(el),
        p,
        page,
        history.matches,
        "Ledger",
        move |s, tx, n| {
            s.shell.bill.directory.history = n;
            s.shell.bill.directory.confirm.clear();
            tx.focus_when_shown(focus.clone(), true);
            tx.scroll_center(focus.clone());
        },
    )
}

pub(in crate::desktop::startup::shell) struct Day {
    fields: [TextEdit; 3],
    period: &'static str,
    kind: &'static str,
    page: usize,
}

impl Default for Day {
    fn default() -> Self {
        Self {
            fields: [""; 3].map(TextEdit::new),
            period: "Today",
            kind: "",
            page: 0,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct DaySelection {
    period: &'static str,
    kind: &'static str,
    fields: [String; 3],
}

impl Day {
    pub(super) fn selection(&self) -> DaySelection {
        DaySelection {
            period: self.period,
            kind: self.kind,
            fields: self.fields.each_ref().map(|field| field.text.to_string()),
        }
    }

    fn range(&self, session: &Session, id: u64) -> Option<(String, String)> {
        let today = if std::env::args_os().any(|arg| arg == "--snap")
            && std::env::var("SHOPPI_DAYBOOK_AS_OF").as_deref() == Ok("2026-04-01")
        {
            "2026-04-01".to_owned()
        } else {
            session.draft_defaults(id).ok()?.0
        };
        let month = &today[..7];
        let (from, to) = match self.period {
            "Today" => (today.clone(), today),
            "This month" => {
                let start = format!("{month}-01");
                let end = (28..=31)
                    .rev()
                    .map(|n| format!("{month}-{n}"))
                    .find(|d| session.validate_date(id, d).is_ok())?;
                (start, end)
            }
            "Custom" => {
                if self.fields[1..].iter().any(|f| f.text.trim().is_empty()) {
                    return None;
                }
                (
                    self.fields[1].text.to_string(),
                    self.fields[2].text.to_string(),
                )
            }
            _ => (String::new(), String::new()),
        };
        Some((from, to))
    }

    pub(super) fn load(&self, session: &Session, id: u64, export: bool) -> Option<Book> {
        let (from, to) = self.range(session, id)?;
        if export {
            session.export_daybook(id, (&from, &to), self.kind, &self.fields[0].text)
        } else {
            session.daybook_page(id, (&from, &to), self.kind, &self.fields[0].text, self.page)
        }.ok()
    }
}

pub(in crate::desktop::startup::shell) fn view(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    if let Some(preview) = &s.shell.bill.preview {
        return preview.view(el, s, p, width);
    }
    let d = &s.shell.day;
    let field = |n: usize, label: &'static str, key: &'static str| {
        inventory_field(p, &d.fields[n], label.into())
            .border(1., p.input)
            .radius(18.)
            .key(key)
            .w_full()
            .on_edit(move |s: &mut Startup| {
                s.shell.day.page = 0;
                &mut s.shell.day.fields[n]
            })
    };
    let wide = width >= 1050. && d.period != "Custom";
    let search = field(0, "Search Daybook", "day-search")
        .radius(10.)
        .placeholder("Search party, voucher no, item…", p.muted_foreground)
        .w(width.min(288.));
    let mut toolbar = col().w(width).gap(10.);
    toolbar = if wide {
        toolbar.h(108.).child(search.absolute(width - 288., 66.))
    } else {
        toolbar.child(search)
    };
    for options in [
        &["Today", "This month", "Custom", "All dates"][..],
        &[
            "All types",
            TYPES[0],
            TYPES[1],
            TYPES[2],
            TYPES[3],
            TYPES[4],
            TYPES[5],
        ][..],
    ] {
        let dates = options.len() == 4;
        let count = ((width / 125.) as usize).clamp(1, options.len());
        for group in options.chunks(count) {
            let mut strip = row().gap(6.);
            let tab_width = ((width - 6.) / count as f32 - 6.).min(if dates { 96. } else { 94. });
            if dates {
                strip = strip
                    .w((tab_width + 6.) * group.len() as f32 + 4.)
                    .padding(4.)
                    .fill(p.muted.alpha(0.4))
                    .border(1., p.border)
                    .radius(24.);
            }
            for &value in group {
                let selected = value == d.period
                    || value == d.kind
                    || (value == "All types" && d.kind.is_empty());
                let label = if selected {
                    format!("{value} ✓")
                } else {
                    value.into()
                };
                let choice = super::super::super::control(
                    p,
                    &format!("day-{value}"),
                    &label,
                    move |s, tx| {
                        let day = &mut s.shell.day;
                        day.page = 0;
                        if dates {
                            day.period = value;
                        } else {
                            day.kind = if value == "All types" { "" } else { value };
                        }
                        tx.focus_when_shown(
                            if value == "Custom" {
                                "from"
                            } else {
                                "day-search"
                            },
                            true,
                        );
                    },
                )
                .radius(if dates { 20. } else { 10. })
                .w(tab_width)
                .min_h(36.)
                .center()
                .child(
                    caption(if dates {
                        value.to_owned()
                    } else if value == "All types" {
                        "ALL".into()
                    } else {
                        value.to_uppercase()
                    })
                    .font(rune::TextStyle::new(12., 500.))
                    .color(if selected {
                        p.primary_foreground
                    } else {
                        p.foreground
                    })
                    .wrap(),
                );
                strip = strip.child(if selected {
                    super::super::super::glass::primary(choice.fill(p.primary), p)
                        .radius(if dates { 20. } else { 10. })
                } else {
                    choice
                        .border(1., p.border)
                        .fill(p.card)
                        .hover(p.muted)
                        .shadow(1., 2., rune::Color::default().alpha(0.06))
                });
            }
            toolbar = toolbar.child(if !wide {
                strip
            } else if dates {
                strip.absolute(width - 612., 0.)
            } else {
                strip.absolute(0., 66.)
            });
        }
        if dates && d.period == "Custom" {
            toolbar = toolbar
                .child(caption("From and through (YYYY-MM-DD)"))
                .child(field(1, "From date", "from"))
                .child(field(2, "Through date", "through"));
        }
    }
    let Some(book) = d.load(session, id, false) else {
        return el.child(toolbar).child(caption(
            "Cannot load Daybook. Check both dates and their order.",
        ));
    };
    let range = match d.range(session, id) {
        Some((a, b)) if !a.is_empty() => format!("{a} – {b}"),
        _ => "All dates".into(),
    };
    let export = preview::open(p, preview::Source::Daybook, "Export CSV or PDF")
        .label("Preview & export all matches · CSV or A4 PDF")
        .w(width.min(186.))
        .radius(12.);
    toolbar = toolbar.child(if wide {
        export.absolute(width - 186., 5.)
    } else {
        export
    });
    el = el
        .gap(16.)
        .child(toolbar)
        .child(col().h(1.).w_full().fill(p.border));
    let parent = el;
    let mut el = super::super::super::glass::card(col().w(width).py(20.).gap(12.), p).radius(20.);
    let width = width - 2.;
    let page = d.page.min(book.matches.saturating_sub(1) / 25);
    let total = book.matches;
    let first = (page * 25 + 1).min(total);
    let last = (page * 25 + 25).min(total);
    el = el.child(
        col()
            .gap(4.)
            .px(20.)
            .child(
                caption("Daily Transactions")
                    .font(rune::TextStyle::new(16., 600.).lh(24.).tracking(-0.4)),
            )
            .child(
                caption(format!(
                    "Showing {first} to {last} of {total} vouchers in the loaded range · {range}"
                ))
                .font(rune::TextStyle::new(12., 400.))
                .color(p.muted_foreground)
                .wrap(),
            ),
    );
    if book.rows.is_empty() {
        el = el.child(
            caption("No matching transactions. Try another type, search or date range.").wrap(),
        );
        if d.period != "All dates" {
            el = el.child(button(p, "all-dates", "View All Dates", |s, tx| {
                s.shell.day.period = "All dates";
                s.shell.day.page = 0;
                tx.focus_when_shown("day-search", true);
            }));
        }
    }
    el = el.child(col().w_full().h(1.).fill(p.border.alpha(0.6)));
    el = el.child(
        caption(format!(
            "Debit ₹{} · Credit ₹{}",
            money(book.debit),
            money(book.credit)
        ))
        .font(rune::TextStyle::new(14., 600.).mono())
        .px(16.)
        .wrap(),
    );
    let mut table = col().w_full();
    let labels = [
        "Date",
        "Voucher type",
        "Voucher no",
        "Party / Account",
        "Particulars",
        "Debit (₹)",
        "Credit (₹)",
    ];
    let line = |values, header| {
        super::super::super::table_row(
            p,
            width,
            labels,
            values,
            [0.12, 0.12, 0.13, 0.16, 0.17, 0.15, 0.15],
            5,
            header,
        )
    };
    if width >= 840. {
        table = table.child(line(labels.map(String::from), true));
    }
    for v in &book.rows {
        table = table.child(col().w_full().h(1.).fill(p.border));
        if v.reference {
            table = table.child(preview::open(
                p,
                preview::Source::Reference(v.key.clone()),
                &format!("Reference copy · {}", v.number),
            ));
        }
        let amount = |n: i64, other: i64, expected: bool| {
            if n == 0 && (other != 0 || !expected) {
                "—".to_owned()
            } else {
                format!("₹{}", money(n))
            }
        };
        let debit = matches!(v.kind.as_str(), "Sales" | "Payment");
        table = table.child(line(
            [
                v.date.clone(),
                v.kind.clone(),
                v.number.clone(),
                v.party.clone(),
                format!("{} {}", v.detail, v.method),
                amount(v.debit, v.credit, debit),
                amount(v.credit, v.debit, !debit),
            ],
            false,
        ));
    }
    pages(
        parent.child(el.child(table)),
        p,
        page,
        book.matches,
        "Daybook",
        |s, tx, n| {
            s.shell.day.page = n;
            tx.scroll_to("workspace", 0., 0.);
            tx.focus("day-search", true);
        },
    )
}

pub(in crate::desktop::startup::shell) fn money(paise: i64) -> String {
    let magnitude = paise.unsigned_abs();
    let mut digits = (magnitude / 100).to_string();
    let mut pos = digits.len().saturating_sub(3);
    while pos > 0 {
        digits.insert(pos, ',');
        pos = pos.saturating_sub(2);
    }
    format!(
        "{}{digits}.{:02}",
        if paise < 0 { "-" } else { "" },
        magnitude % 100
    )
}
