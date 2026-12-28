//! Compiled only into the encrypted test harness. Never open an existing root.
use super::{Buyer, Draft, DraftLine, Item, prepare_invoices, quote, save_line, text_id};
use crate::store::credentials::inventory::{self, billing, orders, planning, receipts};
use crate::store::{Action, Result, Store};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, time::Instant};

const SHOP: &str = "Avenora Electronics & Appliances";
const OWNER: (&str, &str) = ("owner", "synthetic-pass");

struct Profile {
    items: usize,
    groups: usize,
    buyers: usize,
    vendors: usize,
    invoices: usize,
    purchases: usize,
    days: usize,
}

fn profile(name: &str) -> Profile {
    let (items, groups, buyers, vendors, invoices, purchases, days) = match name {
        "empty" => (0, 0, 0, 0, 0, 0, 0),
        "typical" => (1200, 24, 1000, 45, 2000, 300, 365),
        "established" => (5000, 75, 5000, 150, 15000, 2000, 1096),
        "stress" => (50000, 300, 50000, 1000, 150000, 20000, 1826),
        _ => panic!("Unknown synthetic profile"),
    };
    Profile {
        items,
        groups,
        buyers,
        vendors,
        invoices,
        purchases,
        days,
    }
}

// SplitMix64 for fixture choices only. Storage keys and salts still use OS entropy.
struct Choices(u64);
impl Choices {
    fn pick(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

fn key(kind: u8, i: usize) -> String {
    text_id((((kind as u128) << 96) | (i + 1) as u128).to_be_bytes())
}

const TYPES: [&str; 12] = [
    "LED TV",
    "FrostFree Fridge",
    "Inverter AC",
    "Washer",
    "Mixer",
    "Induction Hob",
    "Water Heater",
    "Soundbar",
    "Fan",
    "USB Cable",
    "Remote",
    "Air Cooler",
];
const BRANDS: [&str; 8] = [
    "Avenora", "Veltrix", "Nexora", "Lumetra", "Orvanta", "Veslin", "Pevora", "Solvyn",
];

fn customer(i: usize) -> String {
    if i == 0 {
        return "Zelora Test House".into();
    }
    let first = ["Nira", "Aro", "Tavi", "Mira", "Ravi", "Kavi", "Isha", "Pia"][i % 8];
    let last = ["Venn", "Lorin", "Ray", "Nivan", "Sen", "Vela", "Puri"][(i / 8) % 7];
    format!("{first} {last} {i:05}")
}

fn supplier(i: usize) -> String {
    let suffix = if i % 19 == 0 {
        "Regional Appliance Distribution and Service Cooperative"
    } else {
        "Supply"
    };
    format!("{} {suffix} {i:04}", BRANDS[i % 8])
}

fn catalog(
    db: &Connection,
    c: &str,
    p: &Profile,
    rng: &mut Choices,
    opening: &[i64],
) -> Result<Vec<Item>> {
    inventory::ensure_suppliers(db)?;
    for schema in [
        inventory::SCHEMA,
        inventory::MOVEMENTS,
        planning::PLANS,
        super::super::super::backup::known_table("item_details").unwrap(),
        billing::PROFILES,
        orders::ORDERS,
    ] {
        db.execute_batch(schema)?;
    }
    prepare_invoices(db)?;
    for i in 0..p.vendors {
        db.execute(
            "INSERT INTO suppliers VALUES(?,?,?,'',1)",
            (key(1, i), c, supplier(i)),
        )?;
    }
    for i in 0..p.buyers {
        db.prepare_cached("INSERT INTO buyer_profiles VALUES(?,?,?,'',?)")?
            .execute((c, key(2, i), customer(i), format!("Sector {}", i % 87)))?;
    }
    // The built-in Uncategorized group is included in the target.
    let mut groups = Vec::new();
    let mut stmt = db.prepare("SELECT name FROM categories ORDER BY slug")?;
    for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
        groups.push(row?);
    }
    for i in groups.len()..p.groups {
        let name = format!("{} Series {}", TYPES[i % 12], i / 12 + 1);
        db.execute(
            "INSERT INTO categories VALUES(?,?)",
            (format!("series-{i}"), &name),
        )?;
        groups.push(name);
    }
    let mut items = Vec::new();
    for (i, &units) in opening.iter().enumerate() {
        let g = if i < groups.len() {
            i
        } else if rng.pick(4) == 0 {
            rng.pick(5)
        } else {
            rng.pick(groups.len())
        };
        let brand = BRANDS[rng.pick(8)];
        let family = TYPES[g % 12];
        let model = format!("{}-{:05}-{}", &brand[..2], i, 100 + rng.pick(900));
        let mut name = format!("{brand} {family}");
        if i % 6 == 0 {
            name.push_str(" Pro Plus");
        }
        if i % 311 == 0 {
            name.push_str(" Extended Edition • Installation Kit and Accessories • वारंटी");
        }
        let price = 100
            * match rng.pick(6) {
                0 => 99 + rng.pick(900),
                1..=3 => 1000 + rng.pick(9000),
                _ => 10000 + rng.pick(80000),
            } as i64;
        let item = Item {
            id: key(3, i),
            description: format!("{name} {model}"),
            name,
            model,
            brand: brand.into(),
            sku: format!("AV-{i:05}"),
            barcode: format!("990{i:010}"),
            supplier: key(1, i % p.vendors),
            category: groups[g].clone(),
            price,
            cost: price * 3 / 4,
            gst: match i % 40 {
                0 => 500,
                1 => 1200,
                2 => 0,
                _ => 1800,
            },
            code: "85".into(),
            kind: "Tracked".into(),
            opening: units,
            unit: "pcs".into(),
            ..Default::default()
        };
        db.prepare_cached(
            "INSERT INTO stock_items VALUES(?,?,?,'',?,?,?,?,?,NULL,'',?,?,?,?,?, ?,?,0,?)",
        )?
        .execute(params![
            c,
            item.id,
            item.name,
            item.brand,
            item.model,
            item.sku,
            item.barcode,
            item.supplier,
            item.price,
            item.cost,
            item.gst,
            item.code,
            item.kind,
            units,
            i % 5 == 0,
            item.category
        ])?;
        db.prepare_cached("INSERT INTO item_details(company,item,unit,description,lead,safety) VALUES(?,?,?,?,7,1.5)")?
          .execute((c,&item.id,&item.unit,&item.description))?;
        db.prepare_cached("INSERT INTO plans(company,item,point,qty) VALUES(?,?,?,10)")?
            .execute((c, &item.id, i % 6))?;
        db.prepare_cached("INSERT INTO balances VALUES(?,?,?)")?
            .execute((c, &item.id, units))?;
        if units > 0 {
            db.prepare_cached("INSERT INTO opening_movements VALUES(?,?,?)")?
                .execute((c, &item.id, units))?;
        }
        items.push(item);
    }
    Ok(items)
}

fn purchase(
    db: &Connection,
    c: &str,
    n: usize,
    item: &Item,
    vendor: usize,
    date: &str,
) -> Result<()> {
    let number = format!("PO/{}", n + 1);
    let party = supplier(vendor);
    let qty = if n == 0 { 2 } else { 1 };
    let line = orders::Line {
        item: item.id.clone(),
        name: item.name.clone(),
        unit: item.unit.clone(),
        qty,
        cost: item.cost,
        received: 0,
    };
    let mut order = orders::Order {
        number: number.clone(),
        revision: 1,
        supplier: item.supplier.clone(),
        party: party.clone(),
        due: date.into(),
        status: "Submitted".into(),
        lines: vec![line.clone()],
        deliveries: 0,
    };
    db.execute("INSERT INTO order_dates VALUES(?,?,?)", (c, &number, date))?;
    let version = |o: &orders::Order| -> Result<()> {
        db.execute(
            "INSERT INTO purchase_versions VALUES(?,?,?,?)",
            (c, &number, o.revision, serde_json::to_string(o)?),
        )?;
        Ok(())
    };
    version(&order)?;
    if n == 1 {
        return Ok(());
    }
    order.revision = 2;
    if n == 2 {
        order.status = "Cancelled".into();
        return version(&order);
    }
    order.deliveries = 1;
    order.lines[0].received = 1;
    if qty == 1 {
        order.status = "Received".into();
    }
    version(&order)?;
    let request = serde_json::to_string(&(&number, 1, [orders::Line { qty: 1, ..line }]))?;
    db.execute(
        "INSERT INTO deliveries VALUES(?,?,?,?,?,?,?,?,'owner')",
        params![
            c,
            key(4, n),
            number,
            number,
            party,
            date,
            item.cost,
            request
        ],
    )?;
    db.execute(
        "UPDATE balances SET units=units+1 WHERE company=? AND item=?",
        (c, &item.id),
    )?;
    db.execute(
        "INSERT INTO adjustments VALUES(?,?,1,?,'owner',?)",
        (c, &item.id, format!("Purchase {number}"), date),
    )?;
    Ok(())
}

fn populate(db: &Connection, c: &str, p: &Profile) -> Result<()> {
    let mut rng = Choices(42001);
    let mut opening = vec![0i64; p.items];
    // Plan demand first, then derive opening stock so sparse and negative balances
    // emerge from real deductions, never from a rewrite of closing balances.
    let mut sales = Vec::new();
    for n in 0..p.invoices {
        let len = match n {
            0 => 100,
            1 => 40,
            2 => 15,
            3 => 6,
            4 => 3,
            5 => 1,
            _ => match rng.pick(100) {
                0..=68 => 1,
                69..=83 => 2,
                84..=97 => 3 + rng.pick(2),
                _ => 5 + rng.pick(3),
            },
        };
        let mut basket = Vec::new();
        for _ in 0..len {
            let i = rng.pick(p.items / 2);
            let units = if rng.pick(100) < 92 {
                1
            } else {
                2 + rng.pick(5) as i64
            };
            opening[i] += units;
            basket.push((i, units));
        }
        sales.push(basket);
    }
    for (i, q) in opening.iter_mut().enumerate() {
        if i < p.purchases && i != 1 && i != 2 {
            *q -= 1;
        }
        *q = (*q
            + match rng.pick(100) {
                0..=23 if i < p.items / 2 => -1,
                0..=42 => 0,
                43..=65 => 1,
                66..=89 => 2 + rng.pick(4) as i64,
                _ => 6 + rng.pick(30) as i64,
            })
        .max(0);
    }
    let items = catalog(db, c, p, &mut rng, &opening)?;
    let mut dates = Vec::new();
    for d in (0..p.days).rev() {
        if d == 0 || rng.pick(4) != 0 {
            dates.push(db.query_row(
                "SELECT date('2026-03-31',?||' days')",
                [-(d as i64)],
                |r| r.get::<_, String>(0),
            )?);
        }
    }
    let mut past = vec![0i64; p.buyers];
    past[0] = 5000;
    db.execute("INSERT INTO opening_debts VALUES(?,?,5000)", (c, key(2, 0)))?;
    db.execute(
        "INSERT INTO opening_details VALUES(?,?,?,'Opening debt')",
        (c, key(2, 0), &dates[0]),
    )?;
    let mut next = 0;
    for (n, basket) in sales.into_iter().enumerate() {
        let date = &dates[n * dates.len() / p.invoices];
        while next < p.purchases && next * p.invoices <= n * p.purchases {
            purchase(db, c, next, &items[next], next % p.vendors, date)?;
            next += 1;
        }
        let walk = n >= p.buyers && rng.pick(10) < 3;
        let b = if n < p.buyers {
            n
        } else {
            rng.pick(p.buyers / 9)
        };
        let buyer = if walk { String::new() } else { key(2, b) };
        let remote = !walk && n % 31 == 0;
        let submission = (n as u128 + 1).to_be_bytes();
        let invoice = text_id(submission);
        let number = format!("AV/{:06}", n + 1);
        let mut draft = Draft {
            submission,
            counter: walk,
            payment: "Paid".into(),
            ..Default::default()
        };
        if !walk {
            draft.buyer = Some(Buyer::Existing {
                id: buyer.clone(),
                label: customer(b),
            });
        }
        draft.fields[1] = date.clone();
        draft.fields[2] = number.clone();
        draft.fields[7] = if remote { "07" } else { "18" }.into();
        for (j, (i, units)) in basket.into_iter().enumerate() {
            draft.lines.push(DraftLine {
                product: items[i].clone(),
                units,
                discount: if n % 47 == 0 && j == 0 {
                    Some(375)
                } else {
                    None
                },
                note: String::new(),
                serials: if n % 13 == 0 && j == 0 {
                    vec![format!("TEST-{n:06}")]
                } else {
                    vec![]
                },
            });
        }
        let t = quote(&draft.lines, "18", &draft.fields[7], "", walk)?;
        if !walk && n % 25 == 0 {
            draft.payment = "Partial".into();
            draft.fields[9] = (t.grand / 200).to_string();
        } else if !walk && n % 37 == 0 {
            draft.payment = "Unpaid".into();
        }
        let paid = super::collect(&draft, t.grand)?;
        db.execute("INSERT INTO invoices VALUES(?,?,?)", (c, &invoice, t.grand))?;
        db.execute(
            "INSERT INTO sales VALUES(?,?,?,?,?,?)",
            (
                c,
                &invoice,
                n + 1,
                &buyer,
                paid,
                serde_json::to_vec(&draft)?,
            ),
        )?;
        db.execute(
            "INSERT INTO posted_invoices VALUES(?,?,?,?,'owner','18',?,?,?,?,?,0)",
            params![
                c,
                invoice,
                number,
                date,
                draft.fields[7],
                t.taxable,
                t.cgst,
                t.sgst,
                t.igst
            ],
        )?;
        db.execute(
            "INSERT INTO sales_vouchers VALUES(?,?,?)",
            (c, &invoice, t.grand),
        )?;
        db.execute(
            "INSERT INTO invoice_context VALUES(?,?,?,?)",
            (c, &invoice, (!walk).then_some(past[b]), SHOP),
        )?;
        past[b] += t.grand - paid;
        let mut negative = false;
        for (j, line) in draft.lines.iter().enumerate() {
            negative |= save_line(db, c, &invoice, "owner", j, line, remote)?;
        }
        if negative {
            db.execute(
                "UPDATE posted_invoices SET negative=1 WHERE company=? AND invoice=?",
                (c, &invoice),
            )?;
        }
        db.execute("INSERT INTO invoice_seals VALUES(?,?)", (c, &invoice))?;
    }
    db.execute("UPDATE adjustments SET created=(SELECT business_date FROM posted_invoices WHERE company=adjustments.company AND invoice=substr(reason,6)) WHERE reason LIKE 'Sale %'",[])?;
    Ok(())
}

fn verify(db: &Connection, p: &Profile) -> Result<String> {
    assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
    for (table, count) in [
        ("stock_items", p.items),
        ("categories", p.groups),
        ("buyer_profiles", p.buyers),
        ("suppliers", p.vendors),
        ("posted_invoices", p.invoices),
        ("purchase_versions WHERE revision=1", p.purchases),
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, usize>(0))?,
            count,
            "{table}"
        );
    }
    for check in [
        "WITH movement AS (SELECT item,sum(delta) delta FROM adjustments GROUP BY item)
         SELECT 1 FROM stock_items i LEFT JOIN movement m ON i.id=m.item LEFT JOIN balances b ON i.id=b.item
         WHERE b.units IS NOT i.opening+coalesce(m.delta,0)",
        "WITH lines AS (SELECT invoice,sum(total) gross,sum(taxable+cgst+sgst+igst) components FROM billed_lines GROUP BY invoice)
         SELECT 1 FROM invoices i LEFT JOIN lines l ON i.id=l.invoice LEFT JOIN sales_vouchers v ON i.id=v.invoice
         WHERE i.grand_total IS NOT (l.gross+50)/100*100 OR l.components<>l.gross OR v.amount IS NOT i.grand_total",
        "SELECT 1 FROM receipt_vouchers v LEFT JOIN receipt_allocations a USING(company,receipt)
         GROUP BY v.receipt HAVING sum(a.amount) IS NOT v.amount",
        "WITH paid AS (SELECT invoice,sum(amount) amount FROM receipt_allocations GROUP BY invoice)
         SELECT 1 FROM invoices i JOIN sales s ON i.id=s.invoice_id LEFT JOIN paid ON paid.invoice=i.id
         WHERE s.collected+coalesce(paid.amount,0)>i.grand_total"] {
        assert!(!db.prepare(check)?.exists([])?,"{check}");
    }
    // Hash ordered logical rows, excluding randomized company and line IDs, clocks and key material.
    let mut hash = Sha256::new();
    for query in [
        "SELECT json_array(slug,name) FROM categories ORDER BY slug",
        "SELECT json_array(id,name) FROM suppliers ORDER BY id",
        "SELECT json_array(id,name,village) FROM buyer_profiles ORDER BY id",
        "SELECT json_array(id,name,model,price,cost,gst,category,supplier,opening,units) FROM stock_items JOIN balances ON id=item ORDER BY id",
        "SELECT snapshot FROM purchase_versions ORDER BY number,revision",
        "SELECT json_array(number,day,amount) FROM deliveries ORDER BY number",
        "SELECT json_array(number,collected,cast(request AS text)) FROM sales ORDER BY number",
        "SELECT json_array(number,business_date,taxable,cgst,sgst,igst,negative) FROM posted_invoices ORDER BY number",
        "SELECT json_array(receipt,position,invoice,amount) FROM receipt_allocations ORDER BY receipt,position",
    ] {
        let mut stmt = db.prepare(query)?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            hash.update(row?.as_bytes());
            hash.update(b"\n");
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[test]
#[ignore = "Hosted fixture generation requires a fresh output directory"]
fn generate_synthetic_books() -> Result<()> {
    use crate::store::credentials::Operation;
    let base = PathBuf::from(env::var_os("SHOPPI_FIXTURES").ok_or("missing fixture directory")?);
    assert!(base.is_absolute());
    fs::create_dir(&base)?;
    for name in env::var("SHOPPI_PROFILES")?.split(',') {
        let p = profile(name);
        let started = Instant::now();
        let root = base.join(name);
        fs::create_dir(&root)?;
        let mut pending = Store::prepare(&root, SHOP, OWNER)?;
        pending.confirm()?;
        let id = pending.id();
        drop(pending);
        let store = Store::new(&root, id)?;
        let s = store.unlock(OWNER)?;
        if p.items > 0 {
            for action in [
                Action::Start,
                Action::Details(SHOP, "", "18"),
                Action::Pick("electronics"),
                Action::Finish,
            ] {
                s.advance(id, action)?;
            }
            let a = s.authorize(id, Operation::Inventory)?;
            let tx = a.books.unchecked_transaction()?;
            populate(&tx, &a.slots.company, &p)?;
            tx.commit()?;
            for i in [0, 25, 50, 75, 100] {
                let plan = s.preview_payment(id, &key(2, i), if i == 0 { 6000 } else { 1000 })?;
                s.collect_payment(
                    id,
                    &receipts::Payment {
                        submission: (900000 + i as u128).to_be_bytes(),
                        date: "2026-03-31".into(),
                        method: "UPI".into(),
                        note: "Fixture settlement".into(),
                        plan,
                    },
                )?;
            }
        }
        drop(s);
        let generated = started.elapsed().as_millis();
        let reopened = store.unlock(OWNER)?;
        assert_eq!(reopened.invoice_count(id)?, p.invoices as u64);
        assert!(reopened.invoice_count(id ^ 1).is_err());
        let db = &reopened.authorize(id, Operation::Inventory)?.books;
        let digest = if p.items == 0 {
            "empty".to_owned()
        } else {
            verify(db, &p)?
        };
        let manifest = serde_json::json!({"profile":name,"version":1,"seed":42001,"as_of":"2026-03-31",
            "items":p.items,"invoices":p.invoices,"sha256":digest,"generation_ms":generated,
            "reopen_and_check_ms":started.elapsed().as_millis()-generated});
        fs::write(
            base.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
    }
    Ok(())
}
