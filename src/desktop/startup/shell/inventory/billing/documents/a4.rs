use super::super::paper::escaped;
use super::{Invoice, amount_words, decimal, proven_rate};
use std::collections::BTreeMap;

pub fn render(v: &Invoice, bank: &[String; 4]) -> String {
    let mut html = String::from(include_str!("a4.html"));
    let h = &v.header;
    let buyer = escaped(&h.buyer).replace(" · ", "<br>");
    html += &format!(
        "<header><table><tr class=seller><td><b>{}</b></td></tr>
        <tr class=consignee><td><small>Consignee (Ship to)</small><b>{buyer}</b></td></tr>
        <tr><td><small>Buyer (Bill to)</small><b>{buyer}</b></td></tr></table><table>",
        escaped(&v.seller)
    );
    for (left, value, right, other) in [
        ("Invoice No.", h.number.as_str(), "Dated", h.date.as_str()),
        ("Delivery Note", "", "Mode/Terms of Payment", &v.payment),
        ("Reference No. &amp; Date", "", "Other References", ""),
        ("Buyer's Order No.", "", "Dated", ""),
        ("Dispatch Doc No.", "", "Delivery Note Date", ""),
        ("Dispatched through", "", "Destination", &v.supply),
    ] {
        html += &format!(
            "<tr><td><small>{left}</small><b>{}</b></td><td><small>{right}</small><b>{}</b></td></tr>",
            escaped(value),
            escaped(other)
        );
    }
    html += "<tr><td colspan=2><small>Terms of Delivery</small></td></tr></table></header>
        <table class=goods><colgroup><col style='width:4.5%'><col style='width:46%'>
        <col style='width:8%'><col style='width:10%'><col style='width:9%'>
        <col style='width:5.5%'><col style='width:6%'><col style='width:11%'></colgroup>
        <thead><tr><th>Sl.<br>No.</th><th>Description of Goods</th><th>Quantity</th>
        <th>Rate<br>(Incl. of Tax)</th><th>Rate</th><th>per</th><th>Disc.<br>%</th>
        <th>Amount</th></tr></thead>";
    let earlier_rows = v.lines.len().saturating_sub(1);
    if earlier_rows < 7 {
        let height = 138 - 20 * earlier_rows;
        html += &format!("<tbody class=items style='--last-row:{height}pt'>");
    } else {
        html += "<tbody class=items>";
    }

    let mut groups = BTreeMap::<Option<i64>, [i128; 4]>::new();
    for (n, line) in v.lines.iter().enumerate() {
        let product = &line.product;
        let mut description = format!("<b>{}</b>", escaped(&product.name));
        for detail in [&line.serials.join(", "), &product.model, &line.note] {
            if !detail.is_empty() {
                description += &format!("<br>{}", escaped(detail));
            }
        }
        if !product.code.is_empty() {
            description += &format!("<small>HSN/SAC {}</small>", escaped(&product.code));
        }
        let mut rate = String::new();
        let mut amount = String::new();
        if let Some(&[base, c, s, i, _]) = v.amounts.get(n) {
            let heads = [base, c, s, i];
            let pct = proven_rate(product.gst, heads);
            let group = groups.entry(pct).or_default();
            for (sum, value) in group.iter_mut().zip(heads) {
                *sum += i128::from(value);
            }
            // Unit price before discount. The line amount is the posted discounted base.
            if let Some(pct) = pct {
                let divisor = 10000 + i128::from(pct);
                rate = money((i128::from(product.price) * 10000 + divisor / 2) / divisor);
            }
            amount = decimal(base);
        }
        let discount = line.discount.map(|d| decimal(d)).unwrap_or_default();
        html += &format!(
            "<tr><td>{}</td><td>{description}</td><td><b>{}</b></td><td>{}</td>
             <td>{rate}</td><td>{}</td><td>{discount}</td><td><b>{amount}</b></td></tr>",
            n + 1,
            line.units,
            decimal(product.price),
            escaped(&product.unit)
        );
    }
    html += "</tbody><tbody class=totals>";
    let [base, c, s, i] = v.tax.map(i128::from);
    let delta = i128::from(h.total) - base - c - s - i;
    for (label, value) in [
        ("Taxable", base),
        ("CGST", c),
        ("SGST", s),
        ("IGST", i),
        ("Round off", delta),
        ("Grand total", i128::from(h.total)),
    ] {
        if value == 0 && matches!(label, "CGST" | "SGST" | "IGST") {
            continue;
        }
        let (class, symbol) = if label == "Grand total" {
            ("total", "₹")
        } else {
            ("", "")
        };
        html += &format!(
            "<tr class='{class}'><td></td><td colspan=6>{label}</td><td>{symbol}{}</td></tr>",
            money(value)
        );
    }
    html += &format!(
        "</tbody></table><div class=box><aside><i>E. &amp; O.E.</i></aside>
        <small>Amount Chargeable (in words)</small><b>{}</b></div>",
        amount_words(h.total)
    );
    let mut totals = [0i128; 4];
    for heads in groups.values() {
        for (sum, value) in totals.iter_mut().zip(heads) {
            *sum += value;
        }
    }
    if totals != [base, c, s, i] || v.lines.len() != v.amounts.len() {
        groups.clear();
        groups.insert(None, [base, c, s, i]);
    }
    let mixed = groups.len() > 1;
    for (pct, heads) in groups {
        html += &gst(pct, heads);
    }
    if mixed {
        html += &format!("<div class=box><b>Total GST {}</b></div>", decimal(h.gst));
    }
    let [holder, name, account, branch] = bank.each_ref().map(|s| escaped(s));
    html += &format!(
        "<div class=box>Tax Amount (in words) · <b>{}</b></div>
        <section><table class=bank><tr><td rowspan=2><u>Declaration</u><br>
        We declare that this invoice shows the actual price of the goods described and
        that all particulars are true and correct.</td>
        <td>Company's Bank Details<br>Account Holder · <b>{holder}</b><br>
        Bank Name · <b>{name}</b><br>A/c No. · <b>{account}</b><br>
        Branch &amp; IFSC · <b>{branch}</b></td></tr>
        <tr><td>Authorised Signatory</td></tr></table>
        <footer>This is a Computer Generated Invoice</footer></section>",
        amount_words(h.gst)
    );
    html
}

fn money(n: i128) -> String {
    let sign = if n < 0 { "−" } else { "" };
    format!("{sign}{}.{:02}", n.abs() / 100, n.abs() % 100)
}

fn gst(pct: Option<i64>, [base, c, s, i]: [i128; 4]) -> String {
    let rate = pct
        .map(|p| format!("{}%", decimal(p)))
        .unwrap_or_else(|| "Historical".into());
    let mut labels = format!("<th>Taxable Value ({rate})</th>");
    let mut amounts = format!("<td>{}</td>", money(base));
    for (head, value) in [("CGST", c), ("SGST", s), ("IGST", i)] {
        if value == 0 {
            continue;
        }
        let label = match pct {
            Some(p) if head != "IGST" => format!("{}%", p as f64 / 200.),
            _ => rate.clone(),
        };
        labels += &format!("<th>{head} ({label})</th>");
        amounts += &format!("<td>{}</td>", money(value));
    }
    format!(
        "<table class=gst><tr>{labels}<th>Total GST</th></tr>
        <tr>{amounts}<td><b>{}</b></td></tr></table>",
        money(c + s + i)
    )
}
