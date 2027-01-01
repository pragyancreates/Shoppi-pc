use super::{decimal, paper::Document};
mod a4;
use crate::store::inventory::{
    Customer,
    accounts::{Book, Entry},
    history::Invoice,
};
pub use a4::render as a4;

fn words(n: u64) -> String {
    const SMALL: [&str; 20] = [
        "Zero",
        "One",
        "Two",
        "Three",
        "Four",
        "Five",
        "Six",
        "Seven",
        "Eight",
        "Nine",
        "Ten",
        "Eleven",
        "Twelve",
        "Thirteen",
        "Fourteen",
        "Fifteen",
        "Sixteen",
        "Seventeen",
        "Eighteen",
        "Nineteen",
    ];
    if n < 20 {
        return SMALL[n as usize].into();
    }
    let (prefix, rest) = if n < 100 {
        (
            [
                "", "", "Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty",
                "Ninety",
            ][(n / 10) as usize]
                .into(),
            n % 10,
        )
    } else {
        let (unit, name) = if n >= 10000000 {
            (10000000, "Crore")
        } else if n >= 100000 {
            (100000, "Lakh")
        } else if n >= 1000 {
            (1000, "Thousand")
        } else {
            (100, "Hundred")
        };
        (format!("{} {name}", words(n / unit)), n % unit)
    };
    if rest == 0 {
        prefix
    } else {
        format!("{prefix} {}", words(rest))
    }
}

fn amount_words(value: i64) -> String {
    let n = value.unsigned_abs();
    let mut result = format!("{} Rupees", words(n / 100));
    if n % 100 != 0 {
        result += &format!(" and {} Paise", words(n % 100));
    }
    result + " Only"
}

#[test]
fn historical_heads_must_prove_a_unique_rate() {
    assert_eq!(
        amount_words(123456789),
        "Twelve Lakh Thirty Four Thousand Five Hundred Sixty Seven Rupees and Eighty Nine Paise Only"
    );
    assert_eq!(rate(0, [10000, 250, 250, 0, 10500]), "5.00%");
    assert_eq!(rate(0, [10000, 0, 0, 1201, 11201]), "12.00%");
    assert_eq!(rate(0, [10000, 0, 0, 1202, 11202]), "Historical");
    assert_eq!(rate(0, [1, 0, 0, 1, 2]), "Historical");
    assert_eq!(rate(1800, [10000, 900, 900, 0, 11800]), "18.00%");
}

fn rate(stored: i64, [base, c, s, i, _]: [i64; 5]) -> String {
    proven_rate(stored, [base, c, s, i])
        .map(|pct| format!("{}%", decimal(pct)))
        .unwrap_or_else(|| "Historical".into())
}

fn proven_rate(stored: i64, [base, c, s, i]: [i64; 4]) -> Option<i64> {
    if stored > 0 || (stored == 0 && c == 0 && s == 0 && i == 0) {
        return Some(stored);
    }
    let mut found = None;
    if base > 0 && ((c == 0 && s == 0) || i == 0) {
        for pct in [5, 12, 18, 28] {
            let tax = (i128::from(base) * pct + 50) / 100;
            if (tax - i128::from(c) - i128::from(s) - i128::from(i)).abs() <= 1
                && c.abs_diff(s) <= 1
            {
                if found.is_some() {
                    return None;
                }
                found = Some(pct as i64 * 100);
            }
        }
    }
    found
}

#[test]
fn virtual_output_uses_real_print_layout() -> Result<(), Box<dyn std::error::Error>> {
    use super::paper::{self, Paper};
    use crate::store::inventory::{Item, checkout::DraftLine, history::Summary};
    let Some(root) = std::env::var_os("SHOPPI_PROOF") else {
        return Ok(());
    };
    let _dialog = super::reserve_test_display();
    let root = std::path::PathBuf::from(root);
    std::fs::create_dir_all(&root)?;
    #[cfg(feature = "encrypted")]
    {
        for kind in ["local", "interstate", "mixed"] {
            let (sale, bank) = crate::store::inventory::checkout::document_fixture(kind)?;
            for (paper, size) in Paper::ALL.into_iter().zip(["A4", "A5", "55", "80"]) {
                let html = if paper == Paper::A4 {
                    a4(&sale, &bank)
                } else {
                    invoice(&sale, paper.roll()).html(paper)
                };
                std::fs::write(root.join(format!("{kind}-{size}.pdf")), paper::pdf(&html)?)?;
            }
        }
        let (historical, purchase, payment) = crate::store::inventory::tally::imported_fixture()?;
        std::fs::write(
            root.join("tally-sale.pdf"),
            paper::pdf(&a4(&historical, &Default::default()))?,
        )?;
        for (name, doc) in [
            ("tally-purchase", receipt(&purchase)),
            ("tally-receipt", receipt(&payment)),
        ] {
            std::fs::write(
                root.join(format!("{name}.pdf")),
                paper::pdf(&doc.html(Paper::A4))?,
            )?;
        }
    }
    let mut book = Book::default();
    for n in 0..80 {
        book.rows.push(Entry {
            reference: false,
            key: n.to_string(),
            date: "2026-12-09".into(),
            kind: "Sales".into(),
            number: format!("V{n:03}"),
            party: "Mira · Café".into(),
            detail: "Lamp & <cable>".into(),
            method: "Partial".into(),
            debit: 23600,
            credit: 0,
            due: 20000,
            parts: vec![],
        });
        book.debit += 23600;
    }
    let report = daybook(&book);
    std::fs::write(
        root.join("daybook.pdf"),
        paper::pdf(&report.html(Paper::A4))?,
    )?;
    std::fs::write(root.join("daybook.csv"), book.csv()?)?;
    let mut sale = Invoice {
        header: Summary {
            more: false,
            matches: 1,
            phone: String::new(),
            tax_parts: [1800, 1800, 0],
            key: "test".into(),
            number: "INV-61".into(),
            date: "2024-01-05".into(),
            buyer: "Mira".into(),
            total: 23600,
            due: 5000,
            first: "Lamp".into(),
            model: String::new(),
            taxable: 20000,
            gst: 3600,
            lines: 80,
        },
        lines: vec![],
        amounts: vec![],
        tax: [20000, 1800, 1800, 0],
        supply: "18".into(),
        cashier: "Admin".into(),
        received: 3600,
        previous: Some(10000),
        seller: "North".into(),
        payment: "Partial".into(),
    };
    for n in 0..80 {
        sale.lines.push(DraftLine {
            product: Item {
                name: format!("SKU{n:03}"),
                unit: "Nos.".into(),
                price: 295,
                gst: 1800,
                code: "0099".into(),
                ..Default::default()
            },
            units: 1,
            discount: None,
            note: if n == 5 {
                "Long description ".repeat(24)
            } else {
                String::new()
            },
            serials: if n == 0 {
                vec!["SN<01>&A".into()]
            } else {
                vec![]
            },
        });
        sale.amounts.push([250, 23, 22, 0, 295]);
    }
    for (paper, name) in Paper::ALL.into_iter().zip(["A4", "A5", "55", "80"]) {
        let doc = invoice(&sale, paper.roll());
        use crate::store::inventory::{
            orders::{Line, Order},
            receipts::Allocation,
        };
        let customer = Customer {
            id: "001".into(),
            name: "Mira".into(),
            phone: "001".into(),
            village: "Hill".into(),
            count: 80,
            total: 1888000,
            due: 1600000,
            opening: 10000,
            opening_due: 0,
            ..Customer::default()
        };
        let mut paid = Entry {
            reference: false,
            key: "copy".into(),
            date: "2026-12-10".into(),
            kind: "Receipt".into(),
            number: "RCPT/70".into(),
            party: "Mira".into(),
            detail: "Deposit".into(),
            method: "Cash".into(),
            debit: 0,
            credit: 8000,
            due: 0,
            parts: vec![],
        };
        let mut po = Order {
            number: "PO/73".into(),
            supplier: "supplier".into(),
            party: "Mill".into(),
            due: "2026-12-31".into(),
            notes: String::new(),
            revision: 1,
            status: "Submitted".into(),
            deliveries: 0,
            lines: vec![],
        };
        for v in &book.rows {
            paid.parts.push(Allocation {
                invoice: Some(v.key.clone()),
                label: v.number.clone(),
                amount: 100,
                left: 20000,
            });
            let mut line = Line::new(&v.key, 5, 8000);
            line.name = v.number.clone();
            po.lines.push(line);
        }
        for (prefix, copy) in [
            ("receipt", receipt(&paid)),
            ("statement", statement(&customer, &book.rows)),
            ("order", order(&po)),
        ] {
            std::fs::write(
                root.join(format!("{prefix}-{name}.pdf")),
                paper::pdf(&copy.html(paper))?,
            )?;
        }
        let path = root.join(format!("{name}.pdf"));
        if paper.roll() {
            // The hosted queue captures the exact PDF handed off for direct printing.
            let preferences = root.join("virtual-queue");
            super::thermal::configure(&preferences, "Virtual Roll", paper)?;
            super::thermal::send_pdf(
                &preferences,
                "Virtual Roll",
                paper,
                &paper::pdf(&doc.html(paper))?,
                |queue, file, width| {
                    assert_eq!(queue, "Virtual Roll");
                    assert_eq!(width, paper);
                    std::fs::copy(file, &path)?;
                    Ok(super::thermal::Status::Accepted)
                },
            )?;
        } else if paper == Paper::A4 {
            std::fs::write(path, paper::pdf(&a4(&sale, &Default::default()))?)?;
        } else {
            std::fs::write(path, paper::pdf(&doc.html(paper))?)?;
        }
    }
    Ok(())
}

fn columns(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

pub fn invoice(v: &Invoice, roll: bool) -> Document {
    let h = &v.header;
    let mut doc = Document {
        title: format!("Tax Invoice · {}", h.number),
        header: vec![
            v.seller.clone(),
            format!("{} · Bill to {}", h.date, h.buyer),
            if v.supply.is_empty() {
                format!("Cashier {}", v.cashier)
            } else {
                format!("Supply {} · Cashier {}", v.supply, v.cashier)
            },
        ],
        columns: columns(&[
            "Description",
            "HSN/SAC",
            "Qty",
            "Rate incl.",
            "Disc.",
            "GST",
            "Taxable",
            "Amount",
        ]),
        ..Document::default()
    };
    let mut groups = std::collections::BTreeMap::<String, [i128; 4]>::new();
    for (n, line) in v.lines.iter().enumerate() {
        let p = &line.product;
        let mut name = format!("{}. {}", n + 1, p.name);
        for text in [&p.model, &line.note, &line.serials.join(", ")] {
            if !text.is_empty() {
                name += &format!(" · {text}");
            }
        }
        let mut row = vec![
            name,
            p.code.clone(),
            line.units.to_string(),
            decimal(p.price),
            line.discount
                .map(|d| format!("{}%", decimal(d)))
                .unwrap_or_default(),
        ];
        if let Some(&amounts) = v.amounts.get(n) {
            let label = rate(p.gst, amounts);
            let totals = groups.entry(label.clone()).or_default();
            for (sum, value) in totals.iter_mut().zip(amounts) {
                *sum += i128::from(value);
            }
            row.extend([label, decimal(amounts[0]), decimal(amounts[4])]);
        } else {
            row.extend(["Historical".into(), String::new(), String::new()]);
        }
        doc.rows.push(row);
    }
    let [base, c, s, i] = v.tax.map(decimal);
    let totals = groups.values().fold([0i128; 4], |mut acc, row| {
        for n in 0..4 {
            acc[n] += row[n];
        }
        acc
    });
    if totals == v.tax.map(i128::from) && v.lines.len() == v.amounts.len() {
        for (label, heads) in groups {
            let [b, cg, sg, ig] = heads.map(|n| format!("{}.{:02}", n / 100, n % 100));
            doc.footer.push(format!(
                "GST {label} · Taxable {b} · CGST {cg} · SGST {sg} · IGST {ig}"
            ));
        }
    } else {
        doc.footer.push("Historical tax · stored totals".into());
    }
    doc.footer.push(format!(
        "Taxable ₹{base} · CGST ₹{c} · SGST ₹{s} · IGST ₹{i}"
    ));
    let delta = i128::from(h.total) - v.tax.map(i128::from).iter().sum::<i128>();
    if delta != 0 {
        doc.footer.push(format!(
            "Adjustments / round off {}₹{}.{:02}",
            if delta < 0 { "−" } else { "+" },
            delta.abs() / 100,
            delta.abs() % 100
        ));
    }
    doc.footer
        .push(format!("Grand total ₹{} · {}", decimal(h.total), v.payment));
    doc.footer
        .push(format!("Amount in words · {}", amount_words(h.total)));
    let due = h.total - v.received;
    doc.footer.push(format!(
        "Received ₹{} · Invoice due ₹{}",
        decimal(v.received),
        decimal(due)
    ));
    if roll
        && let Some(previous) = v.previous
        && let Some(current) = previous.checked_add(due)
    {
        doc.footer.push(format!(
            "Previous balance ₹{} · Current balance ₹{}",
            decimal(previous),
            decimal(current)
        ));
    }
    doc
}

pub fn daybook(book: &Book) -> Document {
    Document {
        title: "Daybook".into(),
        header: vec![format!("Vouchers · {} · INR", book.rows.len())],
        columns: columns(&[
            "Party / Account",
            "Date",
            "Type",
            "Number",
            "Particulars",
            "Method",
            "Debit",
            "Credit",
        ]),
        rows: book
            .rows
            .iter()
            .map(|v| {
                vec![
                    v.party.clone(),
                    v.date.clone(),
                    v.kind.clone(),
                    v.number.clone(),
                    v.detail.clone(),
                    v.method.clone(),
                    decimal(v.debit),
                    decimal(v.credit),
                ]
            })
            .collect(),
        footer: vec![format!(
            "Debit ₹{} · Credit ₹{}",
            decimal(book.debit),
            decimal(book.credit)
        )],
    }
}

pub fn receipt(v: &Entry) -> Document {
    if v.reference && v.kind != "Receipt" {
        return Document {
            title: format!("{} · {} · Imported reference only", v.kind, v.number),
            header: vec![v.party.clone(), v.date.clone()],
            columns: columns(&["Particulars", "Debit", "Credit"]),
            rows: vec![vec![v.detail.clone(), decimal(v.debit), decimal(v.credit)]],
            footer: vec!["Historical copy · Tally".into()],
        };
    }
    Document {
        title: if v.reference {
            format!("Receipt · {} · Imported reference only", v.number)
        } else {
            format!("Receipt · {}", v.number)
        },
        header: vec![
            v.party.clone(),
            [v.date.as_str(), v.method.as_str(), v.detail.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        ],
        columns: columns(&["Applied to", "Amount", "Left after receipt"]),
        rows: v
            .parts
            .iter()
            .map(|a| vec![a.label.clone(), decimal(a.amount), decimal(a.left)])
            .collect(),
        footer: vec![format!("Received ₹{}", decimal(v.credit))],
    }
}

pub fn statement(c: &Customer, rows: &[Entry]) -> Document {
    let mut doc = Document {
        title: "Outstanding statement".into(),
        header: vec![format!("{} · {} · {}", c.name, c.phone, c.village)],
        columns: columns(&["Date", "Invoice No", "Total", "Paid", "Balance Due"]),
        footer: vec![format!("Total due {}", super::balance(c.due))],
        ..Document::default()
    };
    if c.opening_due > 0 {
        doc.rows.push(vec![
            c.as_of.clone(),
            "Opening debt".into(),
            decimal(c.opening),
            decimal(c.opening - c.opening_due),
            decimal(c.opening_due),
        ]);
    }
    for v in rows.iter().filter(|v| v.due > 0) {
        doc.rows.push(vec![
            v.date.clone(),
            v.number.clone(),
            decimal(v.debit),
            decimal(v.debit - v.due),
            decimal(v.due),
        ]);
    }
    doc.footer
        .push(format!("Amount in words: {}", amount_words(c.due)));
    doc
}

pub fn order(o: &crate::store::inventory::orders::Order) -> Document {
    let total = o.lines.iter().map(|l| l.qty * l.cost).sum();
    Document {
        title: format!("Purchase order · {}", o.number),
        header: vec![
            o.party.clone(),
            o.status.clone(),
            if o.due.is_empty() {
                String::new()
            } else {
                format!("Expected {}", o.due)
            },
        ],
        columns: columns(&["Item", "Qty", "Unit cost", "Amount"]),
        rows: o
            .lines
            .iter()
            .map(|l| {
                vec![
                    l.name.clone(),
                    format!("{} {}", l.qty, l.unit),
                    decimal(l.cost),
                    decimal(l.qty * l.cost),
                ]
            })
            .collect(),
        footer: vec![format!("Total ₹{}", decimal(total))],
    }
}
