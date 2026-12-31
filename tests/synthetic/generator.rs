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
        // Multiple pages of customers for repeated UI frames. Keep the full
        // typical directory lookup in the separate storage timing below.
        "imports" => (240, 24, 125, 15, 250, 0, 90),
        "directory" => (240, 24, 125, 15, 250, 75, 90),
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
        inventory::accounts::REFERENCES,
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
        let family = match groups[g].as_str() {
            "Televisions" => "LED TV",
            "Refrigeration" => "FrostFree Fridge",
            "Washing Machines" => "Washer",
            "Air Conditioners" => "Inverter AC",
            "Kitchen Appliances" => "Mixer",
            "Fans & Air" => "Fan",
            "Small Appliances" => "Water Heater",
            "Power & Electrical" => "Stabilizer",
            "Mobile & Computing" => "USB Cable",
            "Audio & Video" => "Soundbar",
            _ => TYPES[g % 12],
        };
        let model = format!("{}-{:05}-{}", &brand[..2], i, 100 + rng.pick(900));
        let mut name = format!("{brand} {family}");
        if i % 6 == 0 {
            name.push_str(" Pro Plus");
        }
        if i % 311 == 0 {
            name.push_str(" Extended Edition • Installation Kit and Accessories • वारंटी");
        }
        let price = 100
            * match family {
                "USB Cable" | "Remote" => 99 + rng.pick(900),
                "LED TV" | "Inverter AC" | "Washer" | "FrostFree Fridge" => 10000 + rng.pick(80000),
                _ => 1000 + rng.pick(9000),
            } as i64;
        let mut item = Item {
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
        if p.items == 1200 && i >= 1198 {
            let television = i == 1198;
            item.name = if television {
                "Review television"
            } else {
                "Review fan"
            }
            .into();
            item.model = if television {
                "TV-REVIEW"
            } else {
                "FAN-REVIEW"
            }
            .into();
            item.code = if television { "8528" } else { "8414" }.into();
            item.price = if television { 3000000 } else { 500000 };
            item.gst = if television { 1800 } else { 500 };
        }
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
        notes: String::new(),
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
        "INSERT INTO adjustments(company,item,delta,reason,actor,created) VALUES(?,?,1,?,'owner',?)",
        (c, &item.id, &number, date),
    )?;
    // Supplier payments are read-only reference entries in the desktop Daybook.
    // A delivery alone never implies a payment in the purchase ledger.
    if n % 5 != 0 {
        let method = if n % 3 == 0 { "Cash" } else { "UPI" };
        db.execute(
            "INSERT INTO reference_vouchers VALUES(?,?,?,'Payment',?,?,?,?,?,0)",
            params![
                c,
                key(5, n),
                date,
                format!("PAY/{}", n + 1),
                party,
                number,
                method,
                item.cost
            ],
        )?;
    }
    Ok(())
}

fn populate(db: &Connection, c: &str, p: &Profile, as_of: &str) -> Result<()> {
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
            let day = db.query_row("SELECT date(?,?||' days')", (as_of, -(d as i64)), |r| {
                r.get::<_, String>(0)
            })?;
            // Quiet days, normal trading and weekend-size bursts.
            dates.extend(std::iter::repeat_n(day, 1 + rng.pick(5)));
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
        // The directory's final six sales are the only April entries.
        let april = "2026-04-01".to_owned();
        let date = if p.items == 240 && n >= p.invoices - 6 {
            &april
        } else {
            date
        };
        // Interleave first visits and returning customers across the full year.
        let current = n * p.buyers / p.invoices;
        let first = n == 0 || (n - 1) * p.buyers / p.invoices != current;
        let walk = !first && rng.pick(10) < 3;
        let b = if first {
            current
        } else {
            rng.pick(1 + current / 9)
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
        if p.items == 5000 && n == 0 {
            for j in [98, 99] {
                draft.lines[j].product.name = "Later billed item".into();
            }
        }
        if p.items == 5000 && (1..=51).contains(&n) {
            draft.lines[0].product.name = "Page boundary item".into();
        }
        let t = quote(&draft.lines, "18", &draft.fields[7], "", walk)?;
        if !walk && (n % 25 == 0 || (first && b <= 100 && b % 25 == 0)) {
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
    db.execute("UPDATE adjustments SET created=(SELECT business_date FROM posted_invoices WHERE company=adjustments.company AND invoice=sale_invoice) WHERE sale_line IS NOT NULL",[])?;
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
        "SELECT json_array(item,lead,safety) FROM item_details ORDER BY item",
        "SELECT json_array(h.number,l.position,a.item,a.delta) FROM adjustments a JOIN billed_lines l ON a.sale_line=l.line JOIN posted_invoices h ON a.sale_invoice=h.invoice ORDER BY h.number,l.position",
        "SELECT snapshot FROM purchase_versions ORDER BY number,revision",
        "SELECT json_array(number,day,amount) FROM deliveries ORDER BY number",
        "SELECT json_array(number,business_date,party,particulars,method,debit) FROM reference_vouchers ORDER BY number",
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
    if db.table_exists(None, "item_lead_overrides")? {
        for row in db
            .prepare("SELECT json_array(item,days) FROM item_lead_overrides ORDER BY item")?
            .query_map([], |r| r.get::<_, String>(0))?
        {
            hash.update(row?.as_bytes());
        }
    }
    if db.table_exists(None, "purchase_suppliers")? {
        for row in db.prepare("SELECT json_array(voucher,ledger,supplier) FROM purchase_suppliers ORDER BY voucher")?.query_map([],|r|r.get::<_,String>(0))? {
            hash.update(row?.as_bytes());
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
        // Extra typical copy for reports based on SQLite's real 'now'. Its
        // date is pinned to the commit so every runner uses the same window.
        let (p, as_of) = if name == "recent" {
            (profile("typical"), env::var("SHOPPI_COMMIT_DAY")?)
        } else {
            (profile(name), "2026-03-31".to_owned())
        };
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
            if name == "imports" {
                let mut profile = s.settings(id)?;
                profile.gstin = "18ABCDE1234F1Z5".into();
                profile.phone = "0000000000".into();
                profile.address = "12 Example Road".into();
                profile.city = "Guwahati".into();
                profile.pincode = "781001".into();
                profile.email = "sales@example.test".into();
                profile.holder = SHOP.into();
                profile.bank = "Synthetic Bank".into();
                profile.account = "000000000000".into();
                profile.branch_ifsc = "TEST0000000".into();
                s.save_settings(id, &profile)?;
                use crate::store::credentials::{Role, StaffChange};
                s.manage(
                    id,
                    StaffChange::Create(("fixture-user", "synthetic-pass"), Role::Inventor),
                )?;
            }
            let a = s.authorize(id, Operation::Inventory)?;
            let tx = a.books.unchecked_transaction()?;
            populate(&tx, &a.slots.company, &p, &as_of)?;
            if name == "recent" {
                // Dedicated SKU, outside the generated sales and delivery ranges.
                let item = key(3, 1199);
                tx.execute_batch(
                    super::super::super::backup::known_table("item_lead_overrides").unwrap(),
                )?;
                tx.execute(
                    "INSERT INTO item_lead_overrides VALUES(?,?,4)",
                    (&a.slots.company, &item),
                )?;
                tx.execute("UPDATE item_details SET safety=2.0 WHERE item=?", [&item])?;
                tx.execute("UPDATE balances SET units=units-90 WHERE item=?", [&item])?;
                for age in 0..45 {
                    tx.execute(
                        "INSERT INTO adjustments(company,item,delta,reason,actor,created)
                        VALUES(?,?,-2,'Controlled demand','owner',date(?,?))",
                        (&a.slots.company, &item, &as_of, format!("-{age} days")),
                    )?;
                }
            }
            if name == "imports" {
                tx.execute_batch("UPDATE stock_items SET preset_key=CASE category
                    WHEN 'Televisions' THEN 'television' WHEN 'Refrigeration' THEN 'refrigerator'
                    WHEN 'Washing Machines' THEN 'washing_machine' WHEN 'Air Conditioners' THEN 'air_conditioner'
                    WHEN 'Fans & Air' THEN 'fan' WHEN 'Power & Electrical' THEN 'stabilizer' END")?;
                tx.execute_batch(
                    super::super::super::backup::known_table("purchase_suppliers").unwrap(),
                )?;
                for n in 0..30 {
                    tx.execute(
                        "INSERT INTO reference_vouchers VALUES(?,?,date(?,?), 'Purchase',?,?,?,'',?,0)",
                        params![&a.slots.company, key(6, n), &as_of, format!("-{n} days"),
                            format!("IMP/{}", 300 - n), supplier(n % p.vendors),
                            format!("{} (1 pcs)", TYPES[n % TYPES.len()]), 254099 + n * 18730],
                    )?;
                    if n != 29 {
                        tx.execute(
                            "INSERT INTO purchase_suppliers VALUES(?,?,?,?)",
                            (
                                &a.slots.company,
                                key(6, n),
                                key(7, n % p.vendors),
                                key(1, n % p.vendors),
                            ),
                        )?;
                    }
                }
            }
            tx.commit()?;
            if name == "imports" {
                s.alert(id, planning::Action::Preferences(15))?;
            }
            for i in [0, 25, 50, 75, 100] {
                let plan = s.preview_payment(id, &key(2, i), if i == 0 { 6000 } else { 1000 })?;
                s.collect_payment(
                    id,
                    &receipts::Payment {
                        submission: (900000 + i as u128).to_be_bytes(),
                        date: as_of.clone(),
                        method: if i % 2 == 0 { "UPI" } else { "Cash" }.into(),
                        note: "Fixture settlement".into(),
                        plan,
                    },
                )?;
            }
        }
        drop(s);
        let generated = started.elapsed().as_millis();
        let reopen = Instant::now();
        let reopened = store.unlock(OWNER)?;
        let unlock_ms = reopen.elapsed().as_millis();
        assert_eq!(reopened.invoice_count(id)?, p.invoices as u64);
        assert!(reopened.invoice_count(id ^ 1).is_err());
        let db = &reopened.authorize(id, Operation::Inventory)?.books;
        let mut timings = serde_json::json!({"unlock_ms":unlock_ms});
        let digest = if p.items == 0 {
            assert!(reopened.setup_state(id)?.is_some());
            format!("{:x}", Sha256::digest(b"empty-onboarding-v1"))
        } else {
            let start = Instant::now();
            let board = reopened.dashboard(id)?;
            timings["dashboard_ms"] = (start.elapsed().as_millis() as u64).into();
            assert_eq!(board.stock.len(), p.items);
            assert!(board.counts().iter().all(|count| *count > 0));
            assert!(!board.activity.is_empty());
            timings["stock_counts"] = serde_json::json!(board.counts());
            let (_, product_name, reason, delta) = &board.activity[0];
            let kind = if reason.starts_with("Sale ") {
                "Sale"
            } else {
                reason.as_str()
            };
            timings["latest"] = format!("{product_name} · {kind} · {delta:+}").into();
            let start = Instant::now();
            let first = reopened.catalog(id, "", "Active", false, 0)?;
            let second = reopened.catalog(id, "", "Active", false, 10)?;
            assert_eq!(first[10].id, second[0].id);
            assert_ne!(first[0].id, second[0].id);
            let term = format!("AV-{:05}", p.items - 1);
            let found = reopened.catalog(id, &term, "Active", false, 0)?;
            assert_eq!(found[0].sku, term);
            timings["catalog_pages_and_search_ms"] = (start.elapsed().as_millis() as u64).into();
            let start = Instant::now();
            let vendor = reopened.supplier_history(id, &key(1, 0))?;
            if name == "imports" {
                assert!(
                    vendor.deliveries.is_empty()
                        && vendor.imports.len() == 2
                        && vendor.unassigned == 1
                );
                assert!(reopened.orders(id)?.is_empty());
            } else {
                assert!(!vendor.deliveries.is_empty() && vendor.total > 0);
            }
            let ledger = reopened.ledger(id, &key(2, 0))?;
            assert!(
                ledger
                    .iter()
                    .any(|entry| entry.kind == "Receipt" && entry.parts.len() >= 2)
            );
            assert!(ledger.iter().any(|entry| entry.kind == "Sales"));
            timings["supplier_and_ledger_ms"] = (start.elapsed().as_millis() as u64).into();
            // Compare independently queried sales and receipts, including split allocations.
            if name == "typical" {
                let start = Instant::now();
                let customers = reopened.customers(id, "Zelora Test House")?;
                timings["customer_search_ms"] = (start.elapsed().as_millis() as u64).into();
                let buyer = &customers[0];
                assert_eq!(buyer.id, key(2, 0));
                assert_eq!((buyer.opening, buyer.opening_due), (5000, 0));
                let bills = ledger.iter().filter(|entry| entry.kind == "Sales");
                let receipts = ledger.iter().filter(|entry| entry.kind == "Receipt");
                assert_eq!(buyer.receipt_count, receipts.clone().count() as i64);
                assert_eq!(
                    buyer.receipts,
                    receipts.map(|entry| entry.credit).sum::<i64>()
                );
                assert_eq!(buyer.count, bills.clone().count() as i64);
                assert_eq!(
                    buyer.total,
                    bills.clone().map(|entry| entry.debit).sum::<i64>()
                );
                assert_eq!(buyer.due, bills.map(|entry| entry.due).sum::<i64>());
            }
            let start = Instant::now();
            for (n, len) in [100, 40, 15, 6, 3, 1].into_iter().enumerate() {
                let invoice = reopened.invoice(id, &text_id((n as u128 + 1).to_be_bytes()))?;
                assert_eq!(invoice.lines.len(), len);
            }
            timings["six_invoice_reads_ms"] = (start.elapsed().as_millis() as u64).into();
            verify(db, &p)?
        };
        if name == "typical" {
            let saved = base.join("typical.shoppi");
            reopened.backup(id, OWNER, &saved)?;
            let staging = base.join("recovery-source");
            Store::restore(&staging, id, OWNER, &saved)?;
            let source = Store::new(&staging, id)?.unlock(OWNER)?;
            let mut draft = Draft {
                submission: crate::store::uuid()?,
                payment: "Paid".into(),
                ..Default::default()
            };
            draft.fields[1] = "2026-03-31".into();
            draft.fields[4] = "1".into();
            draft.fields[7] = "18".into();
            draft.lines.push(DraftLine {
                product: source.catalog_item(id, &key(3, 1199))?,
                units: 1,
                discount: None,
                note: String::new(),
                serials: vec![],
            });
            source.autosave(id, &draft)?;
            for (profile, posted) in [("owner-draft", false), ("owner-confirmation", true)] {
                if posted {
                    source.checkout(id, &draft)?;
                }
                let copy = base.join(format!("{profile}.shoppi"));
                source.backup(id, OWNER, &copy)?;
                Store::restore(&base.join(profile), id, OWNER, &copy)?;
            }
            let supplier = source.save_supplier(id, "", "Review deliveries", "")?;
            let item = key(3, 1199);
            for (token, ordered, received, price) in
                [("review-part", 3, 2, 120), ("review-all", 1, 1, 135)]
            {
                let po = source.submit_order(
                    id,
                    None,
                    &supplier,
                    "",
                    &[orders::Line::new(&item, ordered, price)],
                )?;
                source.receive(
                    id,
                    &po,
                    1,
                    token,
                    &[orders::Line::new(&item, received, price)],
                )?;
                if received < ordered {
                    source.cancel_order(id, &po, 2)?;
                }
            }
            source.acknowledge(id, &text_id(draft.submission))?;
        }
        let manifest = serde_json::json!({"profile":name,"version":if name == "directory" { 3 } else if name=="empty" {1} else { 2 },"seed":42001,"as_of":as_of,
            "items":p.items,"invoices":p.invoices,"sha256":digest,"generation_ms":generated,"timings":timings,
            "reopen_and_check_ms":started.elapsed().as_millis()-generated});
        fs::write(
            base.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
    }
    Ok(())
}
