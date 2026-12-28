use super::*;
use crate::store::{
    Operation,
    inventory::{
        Customer,
        accounts::{Book, TYPES},
    },
};
use rune::{col, row};

#[derive(Default)]
pub(super) struct Directory {
    pub page: usize,
    pub outstanding: bool,
    expanded: String,
    history: usize,
    confirm: String,
}

impl Directory {
    pub fn reset(&mut self) {
        *self = Self {
            outstanding: self.outstanding,
            ..Self::default()
        };
    }

    pub fn controls(&self, el: El, p: &theme::Palette, page: usize, len: usize) -> El {
        let el = el.child(button(
            p,
            "filter-debt",
            if self.outstanding {
                "Show all customers"
            } else {
                "Outstanding only"
            },
            |s, tx| {
                let d = &mut s.shell.bill.directory;
                d.outstanding = !d.outstanding;
                d.reset();
                tx.focus("bill-0", true);
            },
        ));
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

pub(super) fn ledger(
    p: &theme::Palette,
    session: &Session,
    id: u64,
    c: &Customer,
    d: &Directory,
) -> El {
    let key = c.id.clone();
    let open = d.expanded == key;
    let label = if open {
        "Collapse ledger"
    } else {
        "Expand ledger"
    };
    let mut el = col().gap(8.).w_full().child(button(
        p,
        &format!("ledger-{key}"),
        &format!("{label} · {} {}", c.name, c.phone),
        move |s, tx| {
            let d = &mut s.shell.bill.directory;
            d.expanded = if open { String::new() } else { key.clone() };
            d.confirm.clear();
            d.history = 0;
            tx.focus_when_shown(format!("ledger-{key}"), true);
        },
    ));
    if !open {
        return el;
    }
    if c.opening != 0 || !c.as_of.is_empty() {
        el = el.child(caption(format!("Opening debt · ₹{} · {} · {}",
            decimal(c.opening), c.as_of, c.note)).wrap());
    }
    el = el.child(caption(format!("Balance {}", balance(c.due))));
    let Ok(rows) = session.ledger(id, &c.id) else {
        return el.child(caption("Ledger unavailable."));
    };
    let page = d.history.min(rows.len().saturating_sub(1) / 25);
    let admin = session.shortcut(id, Operation::ReverseReceipt).is_ok();
    for v in rows.iter().skip(page * 25).take(25) {
        el = el.child(
            caption(format!(
                "{} · {} {} · {} · {} · ₹{}",
                v.date,
                v.kind,
                v.number,
                v.detail,
                v.method,
                decimal(v.debit.max(v.credit))
            ))
            .wrap(),
        );
        if v.kind == "Sales" {
            el = el.child(caption(format!("Invoice due ₹{}", decimal(v.due))));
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
            el = el.child(button(
                p,
                &format!("reverse-{receipt}"),
                &format!("Reverse {}", v.number),
                move |s, tx| {
                    s.shell.bill.directory.confirm = receipt.clone();
                    tx.focus_when_shown("cancel-reverse", true);
                    tx.scroll_center("cancel-reverse");
                },
            ));
        }
        el = el.child(preview::open(
            p,
            preview::Source::Receipt(c.id.clone(), v.key.clone()),
            &format!("Preview {}", v.number),
        ));
    }
    el = el.child(preview::open(
        p,
        preview::Source::Statement(c.id.clone()),
        "Preview customer statement",
    ));
    let focus = format!("ledger-{}", c.id);
    pages(el, p, page, rows.len(), "Ledger", move |s, tx, n| {
        s.shell.bill.directory.history = n;
        s.shell.bill.directory.confirm.clear();
        tx.focus_when_shown(focus.clone(), true);
        tx.scroll_center(focus.clone());
    })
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

impl Day {
    fn range(&self, session: &Session, id: u64) -> Option<(String, String)> {
        let today = if std::env::args_os().any(|arg| arg == "--snap") &&
            std::env::var("SHOPPI_DAYBOOK_AS_OF").as_deref() == Ok("2026-04-01") {
            "2026-04-01".to_owned()
        } else { session.draft_defaults(id).ok()?.0 };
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
        let read = if export {
            Session::export_daybook
        } else {
            Session::daybook
        };
        read(session, id, (&from, &to), self.kind, &self.fields[0].text).ok()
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
        inventory_field(p, &d.fields[n], label.into()).border(1., p.input).radius(18.)
            .key(key)
            .w_full()
            .on_edit(move |s: &mut Startup| {
                s.shell.day.page = 0;
                &mut s.shell.day.fields[n]
            })
    };
    let wide = width >= 1050. && d.period != "Custom";
    let search = field(0, "Search Daybook", "day-search").radius(10.)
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
                strip = strip.w((tab_width + 6.) * group.len() as f32 + 4.).padding(4.).fill(p.muted.alpha(0.4)).border(1., p.border).radius(24.);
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
                let choice = super::super::super::control(p, &format!("day-{value}"), &label, move |s, tx| {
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
                    })
                    .radius(if dates { 20. } else { 10. }).w(tab_width).min_h(36.).center()
                    .child(caption(if dates { value.to_owned() } else if value == "All types" { "ALL".into() } else { value.to_uppercase() }).font(rune::TextStyle::new(12., 500.))
                        .color(if selected { p.primary_foreground } else { p.foreground }).wrap());
                strip = strip.child(if selected {
                    super::super::super::glass::primary(choice.fill(p.primary), p).radius(if dates { 20. } else { 10. })
                } else {
                    choice.border(1., p.border).fill(p.card).hover(p.muted)
                        .shadow(1., 2., rune::Color::default().alpha(0.06))
                });
            }
            toolbar = toolbar.child(if !wide { strip } else if dates {
                strip.absolute(width - 612., 0.)
            } else { strip.absolute(0., 66.) });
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
        .label("Preview & export all matches · CSV or A4 PDF").w(width.min(186.)).radius(12.);
    toolbar = toolbar.child(if wide { export.absolute(width - 186., 5.) } else { export });
    el = el.gap(16.).child(toolbar).child(col().h(1.).w_full().fill(p.border));
    let parent = el;
    let mut el = super::super::super::glass::card(col().w(width).py(20.).gap(12.), p).radius(20.);
    let width = width - 2.;
    let page = d.page.min(book.rows.len().saturating_sub(1) / 25);
    let total = book.rows.len();
    let first = (page * 25 + 1).min(total);
    let last = (page * 25 + 25).min(total);
    el = el.child(col().gap(4.).px(20.)
        .child(caption("Daily Transactions").font(rune::TextStyle::new(16., 600.).lh(24.).tracking(-0.4)))
        .child(caption(format!("Showing {first} to {last} of {total} vouchers in the loaded range · {range}"))
            .font(rune::TextStyle::new(12., 400.)).color(p.muted_foreground).wrap()));
    if book.rows.is_empty() {
        el = el.child(caption("No matching transactions. Try another type, search or date range.").wrap());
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
        .font(rune::TextStyle::new(14., 600.).mono()).px(16.).wrap(),
    );
    let mut table = col().w_full();
    let labels = ["Date", "Voucher type", "Voucher no", "Party / Account", "Particulars", "Debit (₹)", "Credit (₹)"];
    let line = |values, header| super::super::super::table_row(
        p, width, labels, values, [0.12, 0.12, 0.13, 0.16, 0.17, 0.15, 0.15], 5, header);
    if width >= 840. {
        table = table.child(line(labels.map(String::from), true));
    }
    for v in book.rows.iter().skip(page * 25).take(25) {
        table = table.child(col().w_full().h(1.).fill(p.border));
        if v.reference {
            table = table.child(preview::open(
                p,
                preview::Source::Reference(v.key.clone()),
                &format!("Reference copy · {}", v.number),
            ));
        }
        let amount = |n: i64, other: i64, expected: bool| if n == 0 && (other != 0 || !expected) {
            "—".to_owned()
        } else { format!("₹{}", money(n)) };
        let debit = matches!(v.kind.as_str(), "Sales" | "Payment");
        table = table.child(line([
            v.date.clone(), v.kind.clone(), v.number.clone(), v.party.clone(),
            format!("{} {}", v.detail, v.method), amount(v.debit, v.credit, debit),
            amount(v.credit, v.debit, !debit),
        ], false));
    }
    pages(parent.child(el.child(table)), p, page, book.rows.len(), "Daybook", |s, tx, n| {
        s.shell.day.page = n;
        tx.scroll_to("workspace", 0., 0.);
        tx.focus("day-search", true);
    })
}

fn money(paise: i64) -> String {
    let magnitude = paise.unsigned_abs();
    let mut digits = (magnitude / 100).to_string();
    let mut pos = digits.len().saturating_sub(3);
    while pos > 0 {
        digits.insert(pos, ',');
        pos = pos.saturating_sub(2);
    }
    format!("{}{digits}.{:02}", if paise < 0 { "-" } else { "" }, magnitude % 100)
}
